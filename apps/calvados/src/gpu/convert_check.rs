//! A guard on D3DMetal's converter to Metal (`libmetalirconverter`, its
//! metal-shaderconverter). D3DMetal converts a pipeline's DXIL when it makes the
//! pipeline, and the converter aborts the process on DXIL it does not take (DXIL's
//! two-output multiply did, for GTA VI) instead of failing that pipeline.
//!
//! Every shader a pipeline is made from is converted first by a helper process (this
//! executable, `--convert-check`), as D3DMetal would convert it. When the helper dies
//! on it, the pipeline is refused with `E_INVALIDARG`, as D3DMetal refuses a pipeline
//! it cannot make, and the shader is kept in `~/Games/calvados/cache/convert-check`
//! with the converter's message. Answers are kept there too, by the converter's build,
//! so a shader is converted once (`CALVADOS_CONVERT_CHECK_DIR` names another folder).
//! `CALVADOS_CONVERT_CHECK=0` turns the guard off.
//!
//! The device's pipeline methods (`CreateGraphicsPipelineState`,
//! `CreateComputePipelineState`, `ID3D12Device2::CreatePipelineState`) are wrapped in
//! a copy of its method table given to that device alone; D3DMetal is not changed. The
//! copy takes the words around the table too ([`BEFORE`], [`AFTER`]): D3DMetal's devices
//! use C++ virtual inheritance, whose thunks read offsets stored before the table.

use std::collections::HashMap;
use std::ffi::{CString, c_void};
use std::io::{Read, Write};
use std::os::fd::AsRawFd;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::{Mutex, OnceLock};

use calvados_windows::Win32::Graphics::Direct3D12::*;
use calvados_windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT, DXGI_SAMPLE_DESC};

/// The helper's answers: converted, or refused by the converter as an error (which
/// D3DMetal reports and handles itself).
const CONVERTED: u8 = 1;
const REFUSED: u8 = 2;
const E_INVALIDARG: i32 = 0x8007_0057_u32 as i32;
/// How long one conversion may take before the helper is taken as stuck (and the
/// shader passed, unchecked).
const TIMEOUT_MS: i32 = 120_000;

// ---- the helper process ----

type IrCreate = unsafe extern "C" fn() -> *mut c_void;
type IrFromDxil = unsafe extern "C" fn(*const u8, usize, i32) -> *mut c_void;
type IrCompile = unsafe extern "C" fn(*mut c_void, *const i8, *const c_void, *mut *mut c_void) -> *mut c_void;
type IrDestroy = unsafe extern "C" fn(*mut c_void);

/// `calvados --convert-check <libmetalirconverter.dylib>`: converts each shader read
/// from stdin (a u32 length, then the DXIL container) and answers one byte on stdout. A
/// shader the converter aborts on ends this process, which is the answer. The
/// converter prints its fatal message on stdout, so the answers keep stdout's pipe for
/// themselves and stdout becomes stderr (the helper's log).
pub fn serve(lib: &str) -> ! {
    use std::os::fd::FromRawFd;
    // SAFETY: duplicating this process's own standard descriptors.
    let answers = unsafe {
        let fd = libc::dup(1);
        libc::dup2(2, 1);
        std::fs::File::from_raw_fd(fd)
    };
    let symbols = (|| {
        let c = CString::new(lib).ok()?;
        // SAFETY: loading Apple's converter library.
        let h = unsafe { libc::dlopen(c.as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL) };
        if h.is_null() {
            return None;
        }
        let sym = |n: &str| {
            let n = CString::new(n).ok()?;
            // SAFETY: a lookup in the handle just opened.
            let p = unsafe { libc::dlsym(h, n.as_ptr()) };
            (!p.is_null()).then_some(p)
        };
        // SAFETY: the converter's C API (metal_irconverter.h) has these signatures.
        unsafe {
            Some((
                std::mem::transmute::<*mut c_void, IrCreate>(sym("IRCompilerCreate")?),
                std::mem::transmute::<*mut c_void, IrFromDxil>(sym("IRObjectCreateFromDXIL")?),
                std::mem::transmute::<*mut c_void, IrCompile>(sym("IRCompilerAllocCompileAndLink")?),
                std::mem::transmute::<*mut c_void, IrDestroy>(sym("IRObjectDestroy")?),
                std::mem::transmute::<*mut c_void, IrDestroy>(sym("IRErrorDestroy")?),
            ))
        }
    })();
    let Some((create, from_dxil, compile, destroy, destroy_error)) = symbols else {
        eprintln!("calvados: convert check: {lib} has no converter API");
        std::process::exit(3);
    };
    // SAFETY: a new compiler, used by this thread alone.
    let compiler = unsafe { create() };
    let (mut input, mut output) = (std::io::stdin().lock(), answers);
    loop {
        let mut len = [0u8; 4];
        if input.read_exact(&mut len).is_err() {
            std::process::exit(0);
        }
        let mut dxil = vec![0u8; u32::from_le_bytes(len) as usize];
        if input.read_exact(&mut dxil).is_err() {
            std::process::exit(0);
        }
        // SAFETY: the container read above outlives the object (not owned: 0).
        let answer = unsafe {
            let object = from_dxil(dxil.as_ptr(), dxil.len(), 0);
            if object.is_null() {
                REFUSED
            } else {
                let mut error = std::ptr::null_mut();
                let out = compile(compiler, std::ptr::null(), object, &mut error);
                if !error.is_null() {
                    destroy_error(error);
                }
                if !out.is_null() {
                    destroy(out);
                }
                destroy(object);
                if out.is_null() { REFUSED } else { CONVERTED }
            }
        };
        if output.write_all(&[answer]).and_then(|()| output.flush()).is_err() {
            std::process::exit(0);
        }
    }
}

// ---- the pool of helpers ----

struct Helper {
    child: Child,
    stdin: ChildStdin,
    stdout: ChildStdout,
    log: PathBuf,
}

struct Guard {
    lib: PathBuf,
    /// The converter build's folder: `ok/<hash>` and `aborts/<hash>.dxil` (and `.txt`).
    dir: PathBuf,
    idle: Mutex<Vec<Helper>>,
    known: Mutex<HashMap<[u8; 32], bool>>,
    spawned: std::sync::atomic::AtomicU32,
}

static GUARD: OnceLock<Option<Guard>> = OnceLock::new();

fn guard() -> Option<&'static Guard> {
    GUARD.get().and_then(Option::as_ref)
}

/// The guard for D3DMetal at `d3dmetal` (its `D3DMetal` binary), unless turned off.
fn start(d3dmetal: &Path) -> Option<Guard> {
    if std::env::var("CALVADOS_CONVERT_CHECK").is_ok_and(|v| v.trim() == "0") {
        eprintln!("calvados: convert check off (CALVADOS_CONVERT_CHECK=0)");
        return None;
    }
    let framework = d3dmetal.ancestors().find(|p| p.extension().is_some_and(|e| e == "framework"))?;
    let lib = ["Versions/A/Resources/libmetalirconverter.dylib", "Resources/libmetalirconverter.dylib"]
        .iter()
        .map(|at| framework.join(at))
        .find(|p| p.exists())?;
    // The converter's build: its path, size and time.
    let meta = std::fs::metadata(&lib).ok()?;
    let mut h = blake3::Hasher::new();
    h.update(lib.as_os_str().as_encoded_bytes());
    h.update(&meta.len().to_le_bytes());
    let mtime = meta.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs());
    h.update(&mtime.to_le_bytes());
    let build = h.finalize().to_hex();
    let root = match std::env::var_os("CALVADOS_CONVERT_CHECK_DIR") {
        Some(d) => PathBuf::from(d),
        None => PathBuf::from(std::env::var_os("HOME")?).join("Games/calvados/cache/convert-check"),
    };
    let dir = root.join(&build.as_str()[..16]);
    std::fs::create_dir_all(dir.join("ok")).ok()?;
    std::fs::create_dir_all(dir.join("aborts")).ok()?;
    Some(Guard {
        lib,
        dir,
        idle: Mutex::new(Vec::new()),
        known: Mutex::new(HashMap::new()),
        spawned: std::sync::atomic::AtomicU32::new(0),
    })
}

impl Guard {
    fn spawn(&self) -> Option<Helper> {
        let n = self.spawned.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let log = self.dir.join(format!("helper-{}.log", n % 64));
        let err = std::fs::File::create(&log).ok()?;
        let mut child = Command::new(std::env::current_exe().ok()?)
            .arg("--convert-check")
            .arg(&self.lib)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(err)
            .spawn()
            .ok()?;
        Some(Helper { stdin: child.stdin.take()?, stdout: child.stdout.take()?, child, log })
    }

    /// Whether D3DMetal's converter takes `dxil` without aborting.
    fn converts(&self, dxil: &[u8]) -> bool {
        let hash = *blake3::hash(dxil).as_bytes();
        if let Some(&ok) = self.known.lock().unwrap_or_else(|e| e.into_inner()).get(&hash) {
            return ok;
        }
        let hex = blake3::Hash::from(hash).to_hex();
        let (ok_mark, kept) = (self.dir.join("ok").join(hex.as_str()), self.dir.join("aborts").join(format!("{hex}.dxil")));
        let answer = if ok_mark.exists() {
            Some(true)
        } else if kept.exists() {
            Some(false)
        } else {
            self.ask(dxil, &hex, &ok_mark, &kept)
        };
        match answer {
            Some(ok) => {
                self.known.lock().unwrap_or_else(|e| e.into_inner()).insert(hash, ok);
                ok
            }
            None => true, // unchecked (no helper, or a stuck one): D3DMetal has it as before
        }
    }

    fn ask(&self, dxil: &[u8], hex: &str, ok_mark: &Path, kept: &Path) -> Option<bool> {
        let taken = self.idle.lock().unwrap_or_else(|e| e.into_inner()).pop();
        let mut h = taken.or_else(|| self.spawn())?;
        let sent = h
            .stdin
            .write_all(&(dxil.len() as u32).to_le_bytes())
            .and_then(|()| h.stdin.write_all(dxil))
            .and_then(|()| h.stdin.flush());
        let mut byte = [0u8; 1];
        let got = sent.is_ok()
            && ready(&h.stdout, TIMEOUT_MS) == Ready::Yes
            && h.stdout.read_exact(&mut byte).is_ok()
            && matches!(byte[0], CONVERTED | REFUSED);
        if got {
            self.idle.lock().unwrap_or_else(|e| e.into_inner()).push(h);
            let _ = std::fs::File::create(ok_mark);
            return Some(true); // converted, or refused as an error D3DMetal reports
        }
        if sent.is_ok() && ready(&h.stdout, 0) == Ready::No {
            // Still converting after the timeout: stuck, not aborted.
            let _ = h.child.kill();
            let _ = h.child.wait();
            eprintln!("calvados: convert check: a shader took over {} s to convert; passed unchecked", TIMEOUT_MS / 1000);
            return None;
        }
        // The helper ended on this shader: the converter aborts on it.
        let status = h.child.wait().map(|s| format!("{s}")).unwrap_or_default();
        let message = std::fs::read_to_string(&h.log).unwrap_or_default();
        let message = message.lines().filter(|l| !l.trim().is_empty()).last().unwrap_or("").trim().to_owned();
        let _ = std::fs::write(kept, dxil);
        let _ = std::fs::write(kept.with_extension("txt"), format!("{status}\n{message}\n"));
        eprintln!(
            "calvados: D3DMetal's converter aborts on a shader ({message}); its pipeline is refused instead of the process \
             ending. Kept: {}",
            kept.display()
        );
        let _ = hex;
        Some(false)
    }
}

#[derive(PartialEq, Eq)]
enum Ready {
    Yes,
    No,
    Closed,
}

/// Whether the helper's answer (or its end) can be read within `ms`.
fn ready(out: &ChildStdout, ms: i32) -> Ready {
    let mut p = libc::pollfd { fd: out.as_raw_fd(), events: libc::POLLIN, revents: 0 };
    // SAFETY: one pollfd for a descriptor we own.
    let n = unsafe { libc::poll(&mut p, 1, ms) };
    if n <= 0 {
        Ready::No
    } else if p.revents & libc::POLLIN != 0 {
        Ready::Yes
    } else {
        Ready::Closed
    }
}

// ---- the device's pipeline methods ----

const SLOT_GRAPHICS: usize = 10;
const SLOT_COMPUTE: usize = 11;
const SLOT_STREAM: usize = 47; // ID3D12Device2::CreatePipelineState
/// The words copied into a device's own table, around D3DMetal's: before it the C++
/// offset, type and the offsets its virtual-inheritance thunks read (down to -56 bytes
/// in D3DMetal), after it every method: ID3D12Device14's 82 and any of D3DMetal's own
/// after them. As many as can be read, down to the COM ones.
const BEFORE: usize = 32;
const AFTER: usize = 1024;
const AFTER_LEAST: usize = 96;

/// `words` words from `at`, if all of them can be read.
fn read_words(at: usize, words: usize) -> Option<Vec<usize>> {
    unsafe extern "C" {
        fn mach_task_self() -> u32;
        fn mach_vm_read_overwrite(task: u32, address: u64, size: u64, data: u64, out: *mut u64) -> i32;
    }
    let mut v = vec![0usize; words];
    let mut got = 0u64;
    // SAFETY: the kernel copies into our buffer, or fails for memory not mapped.
    let r = unsafe { mach_vm_read_overwrite(mach_task_self(), at as u64, (words * 8) as u64, v.as_mut_ptr() as u64, &mut got) };
    (r == 0 && got == (words * 8) as u64).then_some(v)
}

/// Each wrapped object's table (ours, as the object holds it), and the table it had.
static TABLES: Mutex<Vec<(usize, usize)>> = Mutex::new(Vec::new());

fn original(this: *mut c_void, slot: usize) -> usize {
    // SAFETY: a COM object: its first word is its method table.
    let table = unsafe { *(this as *const usize) };
    let tables = TABLES.lock().unwrap_or_else(|e| e.into_inner());
    let was = tables.iter().find(|t| t.0 == table).map_or(table, |t| t.1);
    // SAFETY: a method of the object's original table.
    unsafe { *((was as *const usize).add(slot)) }
}

/// Wraps the pipeline methods of `device` (from D3DMetal's `D3D12CreateDevice`),
/// and of its `ID3D12Device2` when D3DMetal gives that apart.
pub fn hook(device: usize) {
    let g = GUARD.get_or_init(|| super::d3dmetal::get().ok().and_then(|d| start(&d.path)));
    if g.is_none() || device == 0 {
        return;
    }
    let Ok(d) = super::d3dmetal::get() else { return };
    let mut objects = vec![device];
    // SAFETY: QueryInterface and Release (slots 0 and 2) of the device D3DMetal made.
    unsafe {
        let qi: extern "win64" fn(usize, usize, *mut usize) -> i32 = std::mem::transmute(super::d3dmetal::method(device, 0));
        let mut two = 0usize;
        if qi(device, d.iid("IID_ID3D12Device2"), &mut two) >= 0 && two != 0 {
            if two != device {
                objects.push(two);
            }
            let release: extern "win64" fn(usize) -> u32 = std::mem::transmute(super::d3dmetal::method(two, 2));
            release(two);
        }
    }
    let mut tables = TABLES.lock().unwrap_or_else(|e| e.into_inner());
    for object in objects {
        // SAFETY: the object's first word is its method table.
        let table = unsafe { *(object as *const usize) };
        if tables.iter().any(|t| t.0 == table) {
            continue; // already ours
        }
        let mut after = AFTER;
        let words = loop {
            if let Some(w) = read_words(table - BEFORE * 8, BEFORE + after) {
                break Some(w);
            }
            if after == AFTER_LEAST {
                break None;
            }
            after = (after / 2).max(AFTER_LEAST);
        };
        let Some(mut words) = words else {
            eprintln!("calvados: convert check: the device's method table could not be read; off");
            continue;
        };
        words[BEFORE + SLOT_GRAPHICS] = graphics as *const () as usize;
        words[BEFORE + SLOT_COMPUTE] = compute as *const () as usize;
        words[BEFORE + SLOT_STREAM] = stream as *const () as usize;
        let copy: &'static mut [usize] = Box::leak(words.into_boxed_slice());
        let ours = copy.as_ptr() as usize + BEFORE * 8;
        tables.push((ours, table));
        // SAFETY: the object's table word, now pointing into a copy kept for good.
        unsafe { (object as *mut usize).write(ours) };
    }
    if let Some(g) = guard() {
        eprintln!("calvados: convert check on: shaders are converted by a helper before D3DMetal makes a pipeline ({})", g.dir.display());
    }
}

fn shader_ok(code: &D3D12_SHADER_BYTECODE) -> bool {
    if code.pShaderBytecode.is_null() || code.BytecodeLength == 0 {
        return true;
    }
    // SAFETY: the caller's bytecode, for the length it gives.
    let bytes = unsafe { std::slice::from_raw_parts(code.pShaderBytecode.cast::<u8>(), code.BytecodeLength) };
    guard().is_none_or(|g| g.converts(bytes))
}

type Create<D> = extern "win64" fn(*mut c_void, *const D, *const c_void, *mut *mut c_void) -> i32;

extern "win64" fn graphics(
    this: *mut c_void,
    desc: *const D3D12_GRAPHICS_PIPELINE_STATE_DESC,
    iid: *const c_void,
    out: *mut *mut c_void,
) -> i32 {
    // SAFETY: the caller's description.
    if let Some(d) = unsafe { desc.as_ref() }
        && ![&d.VS, &d.PS, &d.DS, &d.HS, &d.GS].into_iter().all(shader_ok)
    {
        return E_INVALIDARG;
    }
    // SAFETY: D3DMetal's method of this slot.
    let f: Create<D3D12_GRAPHICS_PIPELINE_STATE_DESC> = unsafe { std::mem::transmute(original(this, SLOT_GRAPHICS)) };
    f(this, desc, iid, out)
}

extern "win64" fn compute(
    this: *mut c_void,
    desc: *const D3D12_COMPUTE_PIPELINE_STATE_DESC,
    iid: *const c_void,
    out: *mut *mut c_void,
) -> i32 {
    // SAFETY: the caller's description.
    if let Some(d) = unsafe { desc.as_ref() }
        && !shader_ok(&d.CS)
    {
        return E_INVALIDARG;
    }
    // SAFETY: D3DMetal's method of this slot.
    let f: Create<D3D12_COMPUTE_PIPELINE_STATE_DESC> = unsafe { std::mem::transmute(original(this, SLOT_COMPUTE)) };
    f(this, desc, iid, out)
}

extern "win64" fn stream(
    this: *mut c_void,
    desc: *const D3D12_PIPELINE_STATE_STREAM_DESC,
    iid: *const c_void,
    out: *mut *mut c_void,
) -> i32 {
    // SAFETY: the caller's description and its stream.
    if let Some(d) = unsafe { desc.as_ref() }
        && !stream_shaders(d).iter().all(shader_ok)
    {
        return E_INVALIDARG;
    }
    // SAFETY: D3DMetal's method of this slot.
    let f: Create<D3D12_PIPELINE_STATE_STREAM_DESC> = unsafe { std::mem::transmute(original(this, SLOT_STREAM)) };
    f(this, desc, iid, out)
}

/// The size and alignment of a stream subobject's description, by its type.
fn inner(t: i32) -> Option<(usize, usize)> {
    use std::mem::{align_of as a, size_of as s};
    macro_rules! of {
        ($t:ty) => {
            Some((s::<$t>(), a::<$t>()))
        };
    }
    let t = D3D12_PIPELINE_STATE_SUBOBJECT_TYPE(t);
    match t {
        D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_ROOT_SIGNATURE => of!(*mut c_void),
        D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_VS
        | D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_PS
        | D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_DS
        | D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_HS
        | D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_GS
        | D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_CS
        | D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_AS
        | D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_MS => of!(D3D12_SHADER_BYTECODE),
        D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_STREAM_OUTPUT => of!(D3D12_STREAM_OUTPUT_DESC),
        D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_BLEND => of!(D3D12_BLEND_DESC),
        D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_SAMPLE_MASK | D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_NODE_MASK => of!(u32),
        D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_RASTERIZER => of!(D3D12_RASTERIZER_DESC),
        D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_RASTERIZER1 => of!(D3D12_RASTERIZER_DESC1),
        D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_RASTERIZER2 => of!(D3D12_RASTERIZER_DESC2),
        D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_DEPTH_STENCIL => of!(D3D12_DEPTH_STENCIL_DESC),
        D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_DEPTH_STENCIL1 => of!(D3D12_DEPTH_STENCIL_DESC1),
        D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_DEPTH_STENCIL2 => of!(D3D12_DEPTH_STENCIL_DESC2),
        D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_INPUT_LAYOUT => of!(D3D12_INPUT_LAYOUT_DESC),
        D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_IB_STRIP_CUT_VALUE => of!(D3D12_INDEX_BUFFER_STRIP_CUT_VALUE),
        D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_PRIMITIVE_TOPOLOGY => of!(D3D12_PRIMITIVE_TOPOLOGY_TYPE),
        D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_RENDER_TARGET_FORMATS => of!(D3D12_RT_FORMAT_ARRAY),
        D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_DEPTH_STENCIL_FORMAT => of!(DXGI_FORMAT),
        D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_SAMPLE_DESC => of!(DXGI_SAMPLE_DESC),
        D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_CACHED_PSO => of!(D3D12_CACHED_PIPELINE_STATE),
        D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_FLAGS => of!(D3D12_PIPELINE_STATE_FLAGS),
        D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_VIEW_INSTANCING => of!(D3D12_VIEW_INSTANCING_DESC),
        _ => None,
    }
}

/// The shaders of a pipeline stream: subobjects pointer-aligned, each a type and its
/// description at the description's alignment. A type not known here ends the walk
/// (the shaders after it pass unchecked).
fn stream_shaders(d: &D3D12_PIPELINE_STATE_STREAM_DESC) -> Vec<D3D12_SHADER_BYTECODE> {
    let base = d.pPipelineStateSubobjectStream as *const u8;
    let mut shaders = Vec::new();
    if base.is_null() {
        return shaders;
    }
    let mut at = 0usize;
    while at + 4 <= d.SizeInBytes {
        // SAFETY: within the stream the caller sized.
        let t = unsafe { base.add(at).cast::<i32>().read_unaligned() };
        let Some((size, align)) = inner(t) else { break };
        let offset = 4usize.next_multiple_of(align);
        if at + offset + size > d.SizeInBytes {
            break;
        }
        if size == std::mem::size_of::<D3D12_SHADER_BYTECODE>()
            && matches!(
                D3D12_PIPELINE_STATE_SUBOBJECT_TYPE(t),
                D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_VS
                    | D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_PS
                    | D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_DS
                    | D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_HS
                    | D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_GS
                    | D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_CS
                    | D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_AS
                    | D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_MS
            )
        {
            // SAFETY: a shader subobject's description, within the stream.
            shaders.push(unsafe { base.add(at + offset).cast::<D3D12_SHADER_BYTECODE>().read_unaligned() });
        }
        at += (offset + size).next_multiple_of(8);
    }
    shaders
}

/// `calvados --convert-check-test <shader.dxil>...`: makes each shader into a compute
/// pipeline, from a description and from a stream, on a device from Calvados'
/// `D3D12CreateDevice` (which wraps its methods; `CALVADOS_CONVERT_CHECK=0`: unwrapped),
/// and prints what creation returned. Reaching the end is the test: the
/// process was not ended by D3DMetal's converter.
pub fn self_test(files: &[String]) -> i32 {
    let d = match super::d3dmetal::get() {
        Ok(d) => d,
        Err(e) => {
            eprintln!("calvados: {e}");
            return 2;
        }
    };
    let mut device = 0usize;
    // SAFETY: D3DMetal's export (win64) with an out pointer, then the device's
    // CreateComputePipelineState (slot 11) on descriptions pointing at live bytes.
    unsafe {
        // The export larp-gpu's own D3D12CreateDevice binds to, which wraps the device.
        let hr = super::platform::D3D12CreateDevice(0, 0xc000, d.iid("IID_ID3D12Device"), &raw mut device as usize);
        if (hr as i32) < 0 || device == 0 {
            eprintln!("calvados: no D3DMetal device");
            return 2;
        }
        for f in files {
            let Ok(bytes) = std::fs::read(f) else {
                eprintln!("calvados: cannot read {f}");
                return 2;
            };
            let mut desc: D3D12_COMPUTE_PIPELINE_STATE_DESC = std::mem::zeroed();
            desc.CS = D3D12_SHADER_BYTECODE { pShaderBytecode: bytes.as_ptr().cast(), BytecodeLength: bytes.len() };
            let make: Create<D3D12_COMPUTE_PIPELINE_STATE_DESC> = std::mem::transmute(super::d3dmetal::method(device, SLOT_COMPUTE));
            let mut pso = std::ptr::null_mut();
            let hr = make(device as *mut c_void, &desc, d.iid("IID_ID3D12PipelineState") as *const c_void, &mut pso);
            std::mem::forget(desc);
            println!("{f}: CreateComputePipelineState hr={:#010x}{}", hr as u32, if hr == E_INVALIDARG { " (refused)" } else { "" });
            // The same as a pipeline stream (ID3D12Device2::CreatePipelineState), laid out
            // as larp-gpu lays its streams out: a root signature, then the shader.
            #[repr(C, align(8))]
            struct Sub<T>(D3D12_PIPELINE_STATE_SUBOBJECT_TYPE, T);
            #[repr(C)]
            struct Stream(Sub<usize>, Sub<D3D12_SHADER_BYTECODE>);
            let mut st = Stream(
                Sub(D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_ROOT_SIGNATURE, 0),
                Sub(D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_CS, D3D12_SHADER_BYTECODE {
                    pShaderBytecode: bytes.as_ptr().cast(),
                    BytecodeLength: bytes.len(),
                }),
            );
            let sd = D3D12_PIPELINE_STATE_STREAM_DESC {
                SizeInBytes: std::mem::size_of::<Stream>(),
                pPipelineStateSubobjectStream: std::ptr::from_mut(&mut st).cast(),
            };
            let qi: extern "win64" fn(usize, usize, *mut usize) -> i32 = std::mem::transmute(super::d3dmetal::method(device, 0));
            let mut two = 0usize;
            if qi(device, d.iid("IID_ID3D12Device2"), &mut two) >= 0 && two != 0 {
                let make: Create<D3D12_PIPELINE_STATE_STREAM_DESC> = std::mem::transmute(super::d3dmetal::method(two, SLOT_STREAM));
                let mut pso = std::ptr::null_mut();
                let hr = make(two as *mut c_void, &sd, d.iid("IID_ID3D12PipelineState") as *const c_void, &mut pso);
                println!("{f}: CreatePipelineState (stream) hr={:#010x}{}", hr as u32, if hr == E_INVALIDARG { " (refused)" } else { "" });
                let release: extern "win64" fn(usize) -> u32 = std::mem::transmute(super::d3dmetal::method(two, 2));
                release(two);
            }
        }
    }
    // The device's other methods, through its copied table: a command queue (slot 8).
    // SAFETY: CreateCommandQueue with a DIRECT queue description and an out pointer.
    unsafe {
        let make: extern "win64" fn(usize, *const u32, usize, *mut usize) -> i32 = std::mem::transmute(super::d3dmetal::method(device, 8));
        let (desc, mut queue) = ([0u32; 4], 0usize);
        let hr = make(device, desc.as_ptr(), d.iid("IID_ID3D12CommandQueue"), &mut queue);
        println!("CreateCommandQueue through the copied table: hr={:#010x}", hr as u32);
    }
    println!("CONVERT CHECK TEST: the process survived");
    0
}
