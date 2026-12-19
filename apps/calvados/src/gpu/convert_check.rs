//! A guard on D3DMetal's converter to Metal (`libmetalirconverter`, its
//! metal-shaderconverter). D3DMetal converts a pipeline's DXIL when it makes the
//! pipeline, and the converter aborts the process on DXIL it does not take (DXIL's
//! two-output multiply did, for GTA VI) instead of failing that pipeline.
//!
//! Every pipeline is first made by a helper process (this executable,
//! `--convert-check`) on a D3DMetal device of its own, from a copy of the same
//! description: its shaders, input layout, stream output and states, and its root
//! signature (recreated from the bytes it was made from, which the device's
//! `CreateRootSignature` keeps). D3DMetal sets converter options per pipeline (geometry
//! emulation, vertex input, topology), so only D3DMetal itself shows whether it aborts.
//! When the helper dies on a pipeline, the title's is refused with `E_INVALIDARG`, as
//! D3DMetal refuses a pipeline it cannot make, and its shaders are kept, with the
//! converter's message, in `~/Games/calvados/cache/convert-check/<converter build>/aborts`.
//! Answers are kept there too, so a pipeline is checked once
//! (`CALVADOS_CONVERT_CHECK_DIR` names another folder). `CALVADOS_CONVERT_CHECK=0` turns
//! the guard off.
//!
//! Recovering inside the title's process does not work: the converter holds a lock
//! when it aborts, and the next pipeline waits on it for good.
//!
//! The device's methods are wrapped in a copy of its method table given to that device
//! alone; D3DMetal is not changed. The copy takes the words around the table too
//! ([`BEFORE`], [`AFTER`]): D3DMetal's devices use C++ virtual inheritance, whose thunks
//! read offsets stored before the table.

use std::collections::HashMap;
use std::ffi::{CStr, c_void};
use std::io::{Read, Write};
use std::mem::offset_of;
use std::os::fd::AsRawFd;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::{Arc, Mutex, OnceLock};

use calvados_windows::Win32::Graphics::Direct3D12::*;
use calvados_windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT, DXGI_SAMPLE_DESC};

/// The helper's answers: made, or refused as an error (which D3DMetal reports and the
/// title's call then gets itself).
const MADE: u8 = 1;
const REFUSED: u8 = 2;
const E_INVALIDARG: i32 = 0x8007_0057_u32 as i32;
/// How long one pipeline may take before the helper is taken as stuck (and the
/// pipeline passed, unchecked).
const TIMEOUT_MS: i32 = 180_000;

const KIND_GRAPHICS: u8 = 1;
const KIND_COMPUTE: u8 = 2;
const KIND_STREAM: u8 = 3;

const SLOT_GRAPHICS: usize = 10;
const SLOT_COMPUTE: usize = 11;
const SLOT_ROOT_SIGNATURE: usize = 16;
const SLOT_STREAM: usize = 47; // ID3D12Device2::CreatePipelineState

// ---- a pipeline, packed for the helper ----

/// A pipeline description and all it points to in one buffer: pointer fields hold an
/// offset into it plus one (0: null), listed in `ptrs`; root signature fields are
/// listed in `roots` with the bytes to make them from (the field itself 0).
#[derive(Default)]
struct Pack {
    data: Vec<u8>,
    ptrs: Vec<u64>,
    roots: Vec<(u64, u64, u64)>,
    /// The shaders, for keeping when the pipeline aborts.
    shaders: Vec<(u64, u64)>,
}

impl Pack {
    fn put(&mut self, bytes: &[u8]) -> usize {
        let at = self.data.len().next_multiple_of(16);
        self.data.resize(at, 0);
        self.data.extend_from_slice(bytes);
        at
    }

    fn word(&self, at: usize) -> u64 {
        u64::from_le_bytes(self.data[at..at + 8].try_into().expect("8 bytes"))
    }

    fn u32_at(&self, at: usize) -> u32 {
        u32::from_le_bytes(self.data[at..at + 4].try_into().expect("4 bytes"))
    }

    fn set_word(&mut self, at: usize, v: u64) {
        self.data[at..at + 8].copy_from_slice(&v.to_le_bytes());
    }

    /// Points the pointer field at `at` to `target` in the buffer (or null).
    fn point(&mut self, at: usize, target: Option<usize>) {
        match target {
            Some(t) => {
                self.set_word(at, t as u64 + 1);
                self.ptrs.push(at as u64);
            }
            None => self.set_word(at, 0),
        }
    }

    /// The `len` bytes the title's pointer field at `at` points to, copied in.
    fn follow(&mut self, at: usize, len: usize) {
        let p = self.word(at) as usize;
        if p == 0 || len == 0 {
            self.point(at, None);
            return;
        }
        // SAFETY: the title's description points at `len` live bytes there.
        let bytes = unsafe { std::slice::from_raw_parts(p as *const u8, len) }.to_vec();
        let t = self.put(&bytes);
        self.point(at, Some(t));
    }

    /// The NUL-terminated string the pointer field at `at` points to, copied in.
    fn string(&mut self, at: usize) {
        let p = self.word(at) as usize;
        if p == 0 {
            return;
        }
        // SAFETY: the title's NUL-terminated name.
        let s = unsafe { CStr::from_ptr(p as *const i8) }.to_bytes_with_nul().to_vec();
        let t = self.put(&s);
        self.point(at, Some(t));
    }

    fn bytecode(&mut self, at: usize) {
        let len = self.word(at + offset_of!(D3D12_SHADER_BYTECODE, BytecodeLength)) as usize;
        self.follow(at + offset_of!(D3D12_SHADER_BYTECODE, pShaderBytecode), len);
        let p = self.word(at + offset_of!(D3D12_SHADER_BYTECODE, pShaderBytecode));
        if p != 0 {
            self.shaders.push((p - 1, len as u64));
        }
    }

    /// The root signature field at `at`: false when its bytes are not known.
    fn root(&mut self, at: usize) -> bool {
        let p = self.word(at) as usize;
        if p == 0 {
            return true;
        }
        let Some(blob) = ROOTS.lock().unwrap_or_else(|e| e.into_inner()).get(&p).cloned() else {
            return false;
        };
        let t = self.put(&blob);
        self.roots.push((at as u64, t as u64, blob.len() as u64));
        self.set_word(at, 0);
        true
    }

    fn input_layout(&mut self, at: usize) {
        type E = D3D12_INPUT_ELEMENT_DESC;
        let n = self.u32_at(at + offset_of!(D3D12_INPUT_LAYOUT_DESC, NumElements)) as usize;
        let field = at + offset_of!(D3D12_INPUT_LAYOUT_DESC, pInputElementDescs);
        self.follow(field, n * size_of::<E>());
        let arr = self.word(field) as usize;
        if arr != 0 {
            for i in 0..n {
                self.string(arr - 1 + i * size_of::<E>() + offset_of!(E, SemanticName));
            }
        }
    }

    fn stream_output(&mut self, at: usize) {
        type S = D3D12_STREAM_OUTPUT_DESC;
        type E = D3D12_SO_DECLARATION_ENTRY;
        let n = self.u32_at(at + offset_of!(S, NumEntries)) as usize;
        let strides = self.u32_at(at + offset_of!(S, NumStrides)) as usize;
        let field = at + offset_of!(S, pSODeclaration);
        self.follow(field, n * size_of::<E>());
        let arr = self.word(field) as usize;
        if arr != 0 {
            for i in 0..n {
                self.string(arr - 1 + i * size_of::<E>() + offset_of!(E, SemanticName));
            }
        }
        self.follow(at + offset_of!(S, pBufferStrides), strides * 4);
    }

    fn view_instancing(&mut self, at: usize) {
        type V = D3D12_VIEW_INSTANCING_DESC;
        let n = self.u32_at(at + offset_of!(V, ViewInstanceCount)) as usize;
        self.follow(at + offset_of!(V, pViewInstanceLocations), n * size_of::<D3D12_VIEW_INSTANCE_LOCATION>());
    }

    /// A cached pipeline is the title's process's own: left out.
    fn uncached(&mut self, at: usize) {
        self.set_word(at + offset_of!(D3D12_CACHED_PIPELINE_STATE, pCachedBlob), 0);
        self.set_word(at + offset_of!(D3D12_CACHED_PIPELINE_STATE, CachedBlobSizeInBytes), 0);
    }

    /// The message for the helper: kind, the description's place, the lists, the buffer.
    fn message(&self, kind: u8, desc: usize) -> Vec<u8> {
        let mut m = vec![kind];
        for v in [desc as u32, self.ptrs.len() as u32, self.roots.len() as u32, self.data.len() as u32] {
            m.extend(v.to_le_bytes());
        }
        for p in &self.ptrs {
            m.extend(p.to_le_bytes());
        }
        for (a, b, c) in &self.roots {
            for v in [a, b, c] {
                m.extend(v.to_le_bytes());
            }
        }
        m.extend(&self.data);
        m
    }
}

fn as_bytes<T>(v: &T) -> &[u8] {
    // SAFETY: the plain bytes of a description the caller holds.
    unsafe { std::slice::from_raw_parts((v as *const T).cast::<u8>(), size_of::<T>()) }
}

fn pack_graphics(d: &D3D12_GRAPHICS_PIPELINE_STATE_DESC) -> Option<(Pack, usize)> {
    type G = D3D12_GRAPHICS_PIPELINE_STATE_DESC;
    let mut p = Pack::default();
    let b = p.put(as_bytes(d));
    if !p.root(b + offset_of!(G, pRootSignature)) {
        return None;
    }
    for f in [offset_of!(G, VS), offset_of!(G, PS), offset_of!(G, DS), offset_of!(G, HS), offset_of!(G, GS)] {
        p.bytecode(b + f);
    }
    p.stream_output(b + offset_of!(G, StreamOutput));
    p.input_layout(b + offset_of!(G, InputLayout));
    p.uncached(b + offset_of!(G, CachedPSO));
    Some((p, b))
}

fn pack_compute(d: &D3D12_COMPUTE_PIPELINE_STATE_DESC) -> Option<(Pack, usize)> {
    type C = D3D12_COMPUTE_PIPELINE_STATE_DESC;
    let mut p = Pack::default();
    let b = p.put(as_bytes(d));
    if !p.root(b + offset_of!(C, pRootSignature)) {
        return None;
    }
    p.bytecode(b + offset_of!(C, CS));
    p.uncached(b + offset_of!(C, CachedPSO));
    Some((p, b))
}

/// The size and alignment of a stream subobject's description, by its type.
fn inner(t: i32) -> Option<(usize, usize)> {
    use std::mem::{align_of as a, size_of as s};
    macro_rules! of {
        ($t:ty) => {
            Some((s::<$t>(), a::<$t>()))
        };
    }
    match D3D12_PIPELINE_STATE_SUBOBJECT_TYPE(t) {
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

/// A pipeline stream: subobjects pointer-aligned, each a type and its description at
/// the description's alignment. None for a type not known here (passed unchecked).
fn pack_stream(d: &D3D12_PIPELINE_STATE_STREAM_DESC) -> Option<(Pack, usize)> {
    let src = d.pPipelineStateSubobjectStream as *const u8;
    if src.is_null() || d.SizeInBytes == 0 {
        return None;
    }
    let mut p = Pack::default();
    // SAFETY: the stream the caller sized.
    let s = p.put(unsafe { std::slice::from_raw_parts(src, d.SizeInBytes) });
    let mut at = 0usize;
    while at + 4 <= d.SizeInBytes {
        let t = p.u32_at(s + at) as i32;
        let (size, align) = inner(t)?;
        let o = s + at + 4usize.next_multiple_of(align);
        if o + size > s + d.SizeInBytes {
            return None;
        }
        match D3D12_PIPELINE_STATE_SUBOBJECT_TYPE(t) {
            D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_ROOT_SIGNATURE => {
                if !p.root(o) {
                    return None;
                }
            }
            D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_VS
            | D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_PS
            | D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_DS
            | D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_HS
            | D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_GS
            | D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_CS
            | D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_AS
            | D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_MS => p.bytecode(o),
            D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_INPUT_LAYOUT => p.input_layout(o),
            D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_STREAM_OUTPUT => p.stream_output(o),
            D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_VIEW_INSTANCING => p.view_instancing(o),
            D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_CACHED_PSO => p.uncached(o),
            _ => {}
        }
        at += (o - s - at + size).next_multiple_of(8);
    }
    let desc = D3D12_PIPELINE_STATE_STREAM_DESC { SizeInBytes: d.SizeInBytes, pPipelineStateSubobjectStream: std::ptr::null_mut() };
    let b = p.put(as_bytes(&desc));
    p.point(b + offset_of!(D3D12_PIPELINE_STATE_STREAM_DESC, pPipelineStateSubobjectStream), Some(s));
    Some((p, b))
}

// ---- the helper process ----

/// `calvados --convert-check <D3DMetal>`: makes each pipeline read from stdin (a u32
/// length, then a [`Pack::message`]) on a D3DMetal device of its own and answers one
/// byte on stdout. A pipeline whose making aborts ends this process, which is the
/// answer. D3DMetal's converter prints its fatal message on stdout, so the answers keep
/// stdout's pipe for themselves and stdout becomes stderr (the helper's log).
pub fn serve(d3dmetal: &str) -> ! {
    use std::os::fd::FromRawFd;
    // SAFETY: duplicating this process's own standard descriptors.
    let mut answers = unsafe {
        let fd = libc::dup(1);
        libc::dup2(2, 1);
        std::fs::File::from_raw_fd(fd)
    };
    // SAFETY: set before any other thread of this process exists.
    unsafe { std::env::set_var("CALVADOS_D3DMETAL", d3dmetal) };
    let d = match super::d3dmetal::get() {
        Ok(d) => d,
        Err(e) => {
            eprintln!("calvados: convert check helper: {e}");
            std::process::exit(3);
        }
    };
    let (mut device, mut two) = (0usize, 0usize);
    // SAFETY: D3DMetal's export and the device's QueryInterface (win64), out pointers ours.
    unsafe {
        let Some(create) = d.sym("D3D12CreateDevice") else { std::process::exit(3) };
        let create: extern "win64" fn(usize, u32, usize, *mut usize) -> i32 = std::mem::transmute(create);
        if create(0, 0xc000, d.iid("IID_ID3D12Device"), &mut device) < 0 || device == 0 {
            eprintln!("calvados: convert check helper: no D3DMetal device");
            std::process::exit(3);
        }
        let qi: extern "win64" fn(usize, usize, *mut usize) -> i32 = std::mem::transmute(super::d3dmetal::method(device, 0));
        qi(device, d.iid("IID_ID3D12Device2"), &mut two);
    }
    let mut roots: HashMap<[u8; 32], usize> = HashMap::new();
    let mut input = std::io::stdin().lock();
    loop {
        let mut len = [0u8; 4];
        if input.read_exact(&mut len).is_err() {
            std::process::exit(0);
        }
        let mut m = vec![0u8; u32::from_le_bytes(len) as usize];
        if input.read_exact(&mut m).is_err() {
            std::process::exit(0);
        }
        let answer = make(d, device, two, &m, &mut roots);
        // D3DMetal's messages about this pipeline into the log before the answer: the
        // guard reads what each pipeline added (stdout is a file here, which C's stdio
        // holds in blocks).
        // SAFETY: flushing every C stream of this process.
        unsafe { libc::fflush(std::ptr::null_mut()) };
        if answers.write_all(&[answer]).and_then(|()| answers.flush()).is_err() {
            std::process::exit(0);
        }
    }
}

/// Makes the pipeline of message `m` on `device` (`two`: its ID3D12Device2).
fn make(d: &super::d3dmetal::D3dMetal, device: usize, two: usize, m: &[u8], roots: &mut HashMap<[u8; 32], usize>) -> u8 {
    let u32_at = |at: usize| u32::from_le_bytes(m[at..at + 4].try_into().expect("4 bytes")) as usize;
    let u64_at = |at: usize| u64::from_le_bytes(m[at..at + 8].try_into().expect("8 bytes")) as usize;
    let kind = m[0];
    let (desc, nptr, nroot, size) = (u32_at(1), u32_at(5), u32_at(9), u32_at(13));
    let lists = 17;
    let data = lists + nptr * 8 + nroot * 24;
    // The buffer, 16-aligned, its pointer fields made pointers again.
    let mut buf = vec![0u128; size.div_ceil(16)];
    let base = buf.as_mut_ptr() as usize;
    // SAFETY: `size` bytes into a buffer at least that long.
    unsafe { std::ptr::copy_nonoverlapping(m[data..].as_ptr(), base as *mut u8, size) };
    let write = |at: usize, v: usize| {
        // SAFETY: a pointer field inside the buffer.
        unsafe { ((base + at) as *mut usize).write_unaligned(v) }
    };
    for i in 0..nptr {
        let at = u64_at(lists + i * 8);
        // SAFETY: as above.
        let v = unsafe { ((base + at) as *const usize).read_unaligned() };
        if v != 0 {
            write(at, base + v - 1);
        }
    }
    for i in 0..nroot {
        let e = lists + nptr * 8 + i * 24;
        let (at, off, len) = (u64_at(e), u64_at(e + 8), u64_at(e + 16));
        // SAFETY: the root signature's bytes inside the buffer.
        let blob = unsafe { std::slice::from_raw_parts((base + off) as *const u8, len) };
        let key = *blake3::hash(blob).as_bytes();
        let rs = *roots.entry(key).or_insert_with(|| {
            let mut rs = 0usize;
            // SAFETY: CreateRootSignature (slot 16) with the bytes and an out pointer.
            unsafe {
                let f: extern "win64" fn(usize, u32, *const u8, usize, usize, *mut usize) -> i32 =
                    std::mem::transmute(super::d3dmetal::method(device, SLOT_ROOT_SIGNATURE));
                f(device, 0, blob.as_ptr(), blob.len(), d.iid("IID_ID3D12RootSignature"), &mut rs);
            }
            rs
        });
        if rs == 0 {
            return REFUSED;
        }
        write(at, rs);
    }
    let (object, slot) = match kind {
        KIND_GRAPHICS => (device, SLOT_GRAPHICS),
        KIND_COMPUTE => (device, SLOT_COMPUTE),
        KIND_STREAM if two != 0 => (two, SLOT_STREAM),
        _ => return REFUSED,
    };
    let mut pso = 0usize;
    let started = std::time::Instant::now();
    // SAFETY: D3DMetal's pipeline method on a description inside the buffer.
    let hr = unsafe {
        let f: extern "win64" fn(usize, usize, usize, *mut usize) -> i32 = std::mem::transmute(super::d3dmetal::method(object, slot));
        f(object, base + desc, d.iid("IID_ID3D12PipelineState"), &mut pso)
    };
    if std::env::var_os("CALVADOS_CONVERT_CHECK_DEBUG").is_some() {
        eprintln!(
            "calvados: convert check helper: kind {kind} slot {slot} object {object:#x}: hr {:#010x}, pso {pso:#x}, {} ms",
            hr as u32,
            started.elapsed().as_millis()
        );
    }
    if pso != 0 {
        // SAFETY: Release (slot 2) of the pipeline just made.
        unsafe {
            let release: extern "win64" fn(usize) -> u32 = std::mem::transmute(super::d3dmetal::method(pso, 2));
            release(pso);
        }
    }
    drop(buf);
    if hr >= 0 {
        MADE
    } else {
        eprintln!("calvados: convert check helper: D3DMetal refused a pipeline (kind {kind}): hr {:#010x}", hr as u32);
        REFUSED
    }
}

// ---- the pool of helpers ----

struct Helper {
    child: Child,
    stdin: ChildStdin,
    stdout: ChildStdout,
    log: PathBuf,
    /// Its slot: its executable is `helpers/calvados-convert-check-<slot>`.
    slot: usize,
}

/// Helpers at most, each with an executable name of its own. D3DMetal keeps its disk
/// shader cache in `<user cache dir>/d3dm/<executable name>/shaders.cache`, open for the
/// life of a process with a device; a second process of that name does not convert a
/// pipeline when it is made but later (it made GTA VI's 7c79 compute shader at once, while
/// the title, holding the `calvados` cache, aborted on it). So a helper runs as a hard
/// link of this executable under a name no other live process has, and converts when it
/// makes the pipeline, as the title does. Each name has a cache folder of its own.
const HELPERS: usize = 6;

struct Guard {
    d3dmetal: PathBuf,
    /// The converter build's folder: `ok/<hash>` and `aborts/<hash>-<n>.dxil` (and `.txt`).
    dir: PathBuf,
    /// Where the helpers' executables (hard links, or copies) are.
    links: PathBuf,
    idle: Mutex<Vec<Helper>>,
    /// Which slots a live helper has; a helper is awaited when all are taken.
    slots: Mutex<[bool; HELPERS]>,
    freed: std::sync::Condvar,
    known: Mutex<HashMap<[u8; 32], bool>>,
}

static GUARD: OnceLock<Option<Guard>> = OnceLock::new();

/// The bytes each root signature of the device was made from, by its pointer.
static ROOTS: std::sync::LazyLock<Mutex<HashMap<usize, Arc<[u8]>>>> = std::sync::LazyLock::new(|| Mutex::new(HashMap::new()));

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
    // The build of D3DMetal and its converter: their paths, sizes and times.
    let mut h = blake3::Hasher::new();
    for f in [d3dmetal, lib.as_path()] {
        let meta = std::fs::metadata(f).ok()?;
        h.update(f.as_os_str().as_encoded_bytes());
        h.update(&meta.len().to_le_bytes());
        let t = meta.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs());
        h.update(&t.to_le_bytes());
    }
    // And the check's own version: answers from helpers that shared the title's
    // executable name were made without converting (see [`HELPERS`]) and do not count.
    h.update(b"convert check 4: the pipelines D3DMetal makes no-ops kept");
    let build = h.finalize().to_hex();
    let root = match std::env::var_os("CALVADOS_CONVERT_CHECK_DIR") {
        Some(d) => PathBuf::from(d),
        None => PathBuf::from(std::env::var_os("HOME")?).join("Games/calvados/cache/convert-check"),
    };
    let dir = root.join(&build.as_str()[..16]);
    let links = root.join("helpers");
    std::fs::create_dir_all(&links).ok()?;
    std::fs::create_dir_all(dir.join("ok")).ok()?;
    std::fs::create_dir_all(dir.join("aborts")).ok()?;
    Some(Guard {
        d3dmetal: d3dmetal.to_owned(),
        dir,
        links,
        idle: Mutex::new(Vec::new()),
        slots: Mutex::new([false; HELPERS]),
        freed: std::sync::Condvar::new(),
        known: Mutex::new(HashMap::new()),
    })
}

impl Guard {
    /// The executable for helper slot `slot`: a hard link of this one (a copy where a
    /// link cannot be made), made again when this executable changed.
    fn executable(&self, slot: usize) -> Option<PathBuf> {
        use std::os::unix::fs::MetadataExt;
        let exe = std::env::current_exe().ok()?;
        let path = self.links.join(format!("calvados-convert-check-{slot}"));
        let (a, b) = (std::fs::metadata(&exe).ok()?, std::fs::metadata(&path).ok());
        let current = b.is_some_and(|b| {
            (b.dev(), b.ino()) == (a.dev(), a.ino()) || (b.len() == a.len() && b.mtime() >= a.mtime())
        });
        if !current {
            // Made beside it, then renamed over it: another process may be starting one.
            let tmp = self.links.join(format!(".calvados-convert-check-{slot}.{}", std::process::id()));
            let _ = std::fs::remove_file(&tmp);
            if std::fs::hard_link(&exe, &tmp).is_err() {
                std::fs::copy(&exe, &tmp).ok()?;
            }
            std::fs::rename(&tmp, &path).ok()?;
        }
        Some(path)
    }

    /// A helper: an idle one, a new one in a free slot, or, all slots taken, the next
    /// one to be given back.
    fn take(&self) -> Option<Helper> {
        loop {
            if let Some(h) = self.idle.lock().unwrap_or_else(|e| e.into_inner()).pop() {
                return Some(h);
            }
            let mut slots = self.slots.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(slot) = slots.iter().position(|&used| !used) {
                slots[slot] = true;
                drop(slots);
                let h = self.spawn(slot);
                if h.is_none() {
                    self.free(slot);
                }
                return h;
            }
            let _unused = self.freed.wait_timeout(slots, std::time::Duration::from_millis(50));
        }
    }

    fn give_back(&self, h: Helper) {
        self.idle.lock().unwrap_or_else(|e| e.into_inner()).push(h);
        self.freed.notify_one();
    }

    fn free(&self, slot: usize) {
        self.slots.lock().unwrap_or_else(|e| e.into_inner())[slot] = false;
        self.freed.notify_one();
    }

    fn spawn(&self, slot: usize) -> Option<Helper> {
        let log = self.dir.join(format!("helper-{slot}.log"));
        let err = std::fs::File::create(&log).ok()?;
        let mut child = Command::new(self.executable(slot)?)
            .arg("--convert-check")
            .arg(&self.d3dmetal)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(err)
            .spawn()
            .ok()?;
        Some(Helper { stdin: child.stdin.take()?, stdout: child.stdout.take()?, child, log, slot })
    }

    /// Whether D3DMetal makes the pipeline packed in `p` without aborting.
    fn makes(&self, kind: u8, p: &Pack, desc: usize) -> bool {
        let m = p.message(kind, desc);
        let hash = *blake3::hash(&m).as_bytes();
        if let Some(&ok) = self.known.lock().unwrap_or_else(|e| e.into_inner()).get(&hash) {
            return ok;
        }
        let hex = blake3::Hash::from(hash).to_hex();
        let ok_mark = self.dir.join("ok").join(hex.as_str());
        let bad_mark = self.dir.join("aborts").join(format!("{hex}.txt"));
        let answer = if ok_mark.exists() {
            Some(true)
        } else if bad_mark.exists() && !is_stale_sigkill_mark(&bad_mark) {
            Some(false)
        } else {
            if bad_mark.exists() {
                // Stale `SIGKILL` mark (OS jetsam / parent kill, never a D3DMetal abort):
                // remove it so the valid pipeline is checked cleanly instead of dropped forever.
                let _ = std::fs::remove_file(&bad_mark);
            }
            self.ask(&m, p, &ok_mark, &bad_mark, &hex)
        };
        match answer {
            Some(ok) => {
                self.known.lock().unwrap_or_else(|e| e.into_inner()).insert(hash, ok);
                ok
            }
            None => true, // unchecked (no helper, or a stuck one): D3DMetal has it as before
        }
    }

    fn ask(&self, m: &[u8], p: &Pack, ok_mark: &Path, bad_mark: &Path, hex: &str) -> Option<bool> {
        // Retry once if the helper died from external SIGKILL (OS jetsam / parent termination)
        // so transient kills never permanently poison valid pipelines in `aborts/`.
        for attempt in 0..2 {
            let mut h = self.take()?;
            let log_start = std::fs::metadata(&h.log).map_or(0, |m| m.len());
            let sent = h
                .stdin
                .write_all(&(m.len() as u32).to_le_bytes())
                .and_then(|()| h.stdin.write_all(m))
                .and_then(|()| h.stdin.flush());
            let mut byte = [0u8; 1];
            let got = sent.is_ok()
                && ready(&h.stdout, TIMEOUT_MS) == Ready::Yes
                && h.stdout.read_exact(&mut byte).is_ok()
                && matches!(byte[0], MADE | REFUSED);
            if got {
                let added = read_from(&h.log, log_start);
                self.give_back(h);
                let _ = std::fs::File::create(ok_mark);
                if let Some(why) = rejection(&added) {
                    self.keep_rejected(m, p, hex, why, &added);
                }
                return Some(true);
            }
            if sent.is_ok() && ready(&h.stdout, 0) == Ready::No {
                let _ = h.child.kill();
                let _ = h.child.wait();
                self.free(h.slot);
                eprintln!("calvados: convert check: a pipeline took over {} s to make; passed unchecked", TIMEOUT_MS / 1000);
                return None;
            }
            let exit = h.child.wait().ok();
            let sigkill = exit.as_ref().is_some_and(is_sigkill);
            let status = exit.map(|s| format!("{s}")).unwrap_or_default();
            let log = std::fs::read_to_string(&h.log).unwrap_or_default();
            let lines: Vec<&str> = log.lines().filter(|l| !l.trim().is_empty()).collect();
            let message = lines.iter().rev().find(|l| l.contains("Fatal")).or(lines.last()).map_or("", |l| l.trim()).to_owned();
            // Only now: a new helper in this slot starts its log afresh.
            self.free(h.slot);
            if sigkill {
                if attempt == 0 {
                    eprintln!("calvados: convert check: helper killed by SIGKILL; retrying pipeline in a fresh helper");
                    continue;
                }
                eprintln!("calvados: convert check: helper killed by SIGKILL twice; passing pipeline unchecked without blacklisting");
                return None;
            }
            // The helper crashed on this pipeline (SIGABRT/SIGSEGV/etc.): D3DMetal aborts making it.
            // The whole pipeline as the helper read it (`calvados --convert-check <D3DMetal>
            // < <hash>.msg` makes it again, root signature and all).
            save_pipeline(&self.dir.join("aborts"), hex, m, p);
            let _ = std::fs::write(bad_mark, format!("{status}\n{message}\n"));
            eprintln!(
                "calvados: D3DMetal aborts making a pipeline ({message}); it is refused instead of the process ending. \
                 Its shaders: {}/{hex}-*.dxil",
                self.dir.join("aborts").display()
            );
            return Some(false);
        }
        None
    }
}

fn is_sigkill(status: &std::process::ExitStatus) -> bool {
    use std::os::unix::process::ExitStatusExt;
    status.signal() == Some(libc::SIGKILL)
}

/// True when a cached `aborts/<hex>.txt` mark only recorded an external `SIGKILL`
/// (signal 9 from OS jetsam or parent shutdown) rather than a real D3DMetal crash.
fn is_stale_sigkill_mark(path: &Path) -> bool {
    std::fs::read_to_string(path).is_ok_and(|s| {
        let first = s.lines().next().unwrap_or("").trim();
        first.contains("signal: 9") || first.contains("SIGKILL")
    })
}

/// The pipeline of message `m` in folder `dir`: `<hex>.msg` (framed: `calvados
/// --convert-check <D3DMetal> < <hex>.msg` makes it again, root signature and all) and
/// each shader as `<hex>-<i>.dxil`.
fn save_pipeline(dir: &Path, hex: &str, m: &[u8], p: &Pack) {
    let _ = std::fs::create_dir_all(dir);
    let mut framed = (m.len() as u32).to_le_bytes().to_vec();
    framed.extend_from_slice(m);
    let _ = std::fs::write(dir.join(format!("{hex}.msg")), framed);
    for (i, &(off, len)) in p.shaders.iter().enumerate() {
        let (off, len) = (off as usize, len as usize);
        if let Some(bytes) = p.data.get(off..off + len) {
            let _ = std::fs::write(dir.join(format!("{hex}-{i}.dxil")), bytes);
        }
    }
}

/// What the helper's log gained from byte `start` on.
fn read_from(log: &Path, start: u64) -> String {
    use std::io::{Seek, SeekFrom};
    let mut text = String::new();
    if let Ok(mut f) = std::fs::File::open(log)
        && f.seek(SeekFrom::Start(start)).is_ok()
    {
        let _ = f.read_to_string(&mut text);
    }
    text
}

/// The kind of D3DMetal's refusal in a pipeline's log lines (it makes such a pipeline a
/// no-op and says so only in its log), if any.
fn rejection(log: &str) -> Option<&'static str> {
    const KINDS: [(&str, &str); 6] = [
        ("mismatching vertex shader output", "link"),
        ("exceeds the maximum mesh size", "mesh-size"),
        ("does not match expected stage", "stage"),
        ("XPC_ERROR_CONNECTION_INTERRUPTED", "xpc"),
        ("Failed to compile", "compile"),
        ("marking PSO", "other"),
    ];
    KINDS.iter().find(|(text, _)| log.contains(text)).map(|&(_, kind)| kind)
}

/// Pipelines kept in `rejected/` so far this run, and the most kept per kind.
static KEPT: Mutex<Vec<(&'static str, usize)>> = Mutex::new(Vec::new());
const KEEP_PER_KIND: usize = 2000;

impl Guard {
    /// Keeps a pipeline D3DMetal made a no-op in `rejected/<kind>/` (up to
    /// [`KEEP_PER_KIND`] of each kind a run), with its log lines as `<hex>.txt`.
    fn keep_rejected(&self, m: &[u8], p: &Pack, hex: &str, kind: &'static str, log: &str) {
        let mut kept = KEPT.lock().unwrap_or_else(|e| e.into_inner());
        let first = kept.is_empty();
        let n = match kept.iter_mut().find(|k| k.0 == kind) {
            Some(k) => {
                k.1 += 1;
                k.1
            }
            None => {
                kept.push((kind, 1));
                1
            }
        };
        drop(kept);
        let dir = self.dir.join("rejected").join(kind);
        if first {
            eprintln!(
                "calvados: convert check: D3DMetal makes some pipelines no-ops; up to {KEEP_PER_KIND} of each kind kept in {}",
                self.dir.join("rejected").display()
            );
        }
        if n <= KEEP_PER_KIND {
            save_pipeline(&dir, hex, m, p);
            let _ = std::fs::write(dir.join(format!("{hex}.txt")), log);
        }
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

// ---- the device's methods ----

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

/// Wraps the pipeline and root signature methods of `device` (from D3DMetal's
/// `D3D12CreateDevice`), and of its `ID3D12Device2` when D3DMetal gives that apart.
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
        words[BEFORE + SLOT_ROOT_SIGNATURE] = root_signature as *const () as usize;
        words[BEFORE + SLOT_STREAM] = stream as *const () as usize;
        let copy: &'static mut [usize] = Box::leak(words.into_boxed_slice());
        let ours = copy.as_ptr() as usize + BEFORE * 8;
        tables.push((ours, table));
        // SAFETY: the object's table word, now pointing into a copy kept for good.
        unsafe { (object as *mut usize).write(ours) };
    }
    if let Some(g) = guard() {
        eprintln!(
            "calvados: convert check on: each new pipeline is made by a helper on D3DMetal first ({})",
            g.dir.display()
        );
    }
}

type Create<D> = extern "win64" fn(*mut c_void, *const D, *const c_void, *mut *mut c_void) -> i32;

/// Whether the pipeline may go to D3DMetal: packed and made by a helper first.
/// Says a creation D3DMetal itself failed (the first 32): which method, its HRESULT, and the
/// caller's return address (whose module `trace::where_is` names), so a pipeline a runtime
/// asked for and did not get is seen, not found later as a null pipeline.
fn failed(what: &str, hr: i32, extra: String) -> i32 {
    static COUNT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    static ALL: std::sync::LazyLock<bool> = std::sync::LazyLock::new(|| std::env::var_os("CALVADOS_PIPELINE_LOG").is_some());
    if hr < 0 && COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed) < 32 {
        eprintln!("calvados: D3DMetal refused {what}: hr={:#010x}{extra}", hr as u32);
    } else if hr >= 0 && *ALL {
        eprintln!("calvados: D3DMetal made {what}{extra}");
    }
    hr
}

fn allowed(kind: u8, packed: Option<(Pack, usize)>) -> bool {
    let Some(g) = guard() else { return true };
    let Some((p, desc)) = packed else {
        static SAID: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
        if !SAID.swap(true, std::sync::atomic::Ordering::Relaxed) {
            eprintln!(
                "calvados: convert check: a pipeline could not be copied for the helper (its root signature or a \
                 stream part unknown); such pipelines pass unchecked"
            );
        }
        return true;
    };
    g.makes(kind, &p, desc)
}

extern "win64" fn root_signature(
    this: *mut c_void,
    node: u32,
    blob: *const u8,
    len: usize,
    iid: *const c_void,
    out: *mut *mut c_void,
) -> i32 {
    // SAFETY: D3DMetal's method of this slot.
    let f: extern "win64" fn(*mut c_void, u32, *const u8, usize, *const c_void, *mut *mut c_void) -> i32 =
        unsafe { std::mem::transmute(original(this, SLOT_ROOT_SIGNATURE)) };
    let hr = f(this, node, blob, len, iid, out);
    failed("a root signature", hr, format!(" ({len} bytes)"));
    if hr >= 0 && !out.is_null() && !blob.is_null() && len > 0 {
        // SAFETY: the root signature just made, and the bytes it was made from.
        let (rs, bytes) = unsafe { (*out as usize, std::slice::from_raw_parts(blob, len)) };
        ROOTS.lock().unwrap_or_else(|e| e.into_inner()).insert(rs, Arc::from(bytes));
    }
    hr
}

extern "win64" fn graphics(
    this: *mut c_void,
    desc: *const D3D12_GRAPHICS_PIPELINE_STATE_DESC,
    iid: *const c_void,
    out: *mut *mut c_void,
) -> i32 {
    // SAFETY: the caller's description.
    if let Some(d) = unsafe { desc.as_ref() }
        && !allowed(KIND_GRAPHICS, pack_graphics(d))
    {
        return failed("a pipeline (the helper's converter aborted on it)", E_INVALIDARG, String::new());
    }
    // SAFETY: D3DMetal's method of this slot.
    let f: Create<D3D12_GRAPHICS_PIPELINE_STATE_DESC> = unsafe { std::mem::transmute(original(this, SLOT_GRAPHICS)) };
    failed("a graphics pipeline", f(this, desc, iid, out), String::new())
}

extern "win64" fn compute(
    this: *mut c_void,
    desc: *const D3D12_COMPUTE_PIPELINE_STATE_DESC,
    iid: *const c_void,
    out: *mut *mut c_void,
) -> i32 {
    // SAFETY: the caller's description.
    if let Some(d) = unsafe { desc.as_ref() }
        && !allowed(KIND_COMPUTE, pack_compute(d))
    {
        return failed("a pipeline (the helper's converter aborted on it)", E_INVALIDARG, String::new());
    }
    // SAFETY: D3DMetal's method of this slot.
    let f: Create<D3D12_COMPUTE_PIPELINE_STATE_DESC> = unsafe { std::mem::transmute(original(this, SLOT_COMPUTE)) };
    // SAFETY: the caller's description, read for the shader's size.
    let size = unsafe { desc.as_ref() }.map_or(0, |d| d.CS.BytecodeLength);
    failed("a compute pipeline", f(this, desc, iid, out), format!(" (shader {size} bytes)"))
}

extern "win64" fn stream(
    this: *mut c_void,
    desc: *const D3D12_PIPELINE_STATE_STREAM_DESC,
    iid: *const c_void,
    out: *mut *mut c_void,
) -> i32 {
    // SAFETY: the caller's description and its stream.
    if let Some(d) = unsafe { desc.as_ref() }
        && !allowed(KIND_STREAM, pack_stream(d))
    {
        return failed("a pipeline (the helper's converter aborted on it)", E_INVALIDARG, String::new());
    }
    // SAFETY: D3DMetal's method of this slot.
    let f: Create<D3D12_PIPELINE_STATE_STREAM_DESC> = unsafe { std::mem::transmute(original(this, SLOT_STREAM)) };
    failed("a pipeline stream", f(this, desc, iid, out), String::new())
}

// ---- the test ----

/// `calvados --convert-check-test <shader.dxil>...`: makes each shader into a compute
/// pipeline, from a description and from a stream, with a root signature (or none), on a device
/// from Calvados' `D3D12CreateDevice` (which wraps its methods;
/// `CALVADOS_CONVERT_CHECK=0`: unwrapped), then from four threads at once, and prints
/// what creation returned. Reaching the end is the test: D3DMetal did not end the
/// process, and nothing waits for good.
pub fn self_test(files: &[String]) -> i32 {
    let d = match super::d3dmetal::get() {
        Ok(d) => d,
        Err(e) => {
            eprintln!("calvados: {e}");
            return 2;
        }
    };
    let mut device = 0usize;
    let hr = super::platform::D3D12CreateDevice(0, 0xc000, d.iid("IID_ID3D12Device"), &raw mut device as usize);
    if (hr as i32) < 0 || device == 0 {
        eprintln!("calvados: no D3DMetal device");
        return 2;
    }
    // An empty root signature (version 1.0), through the wrapped CreateRootSignature;
    // `CALVADOS_CONVERT_CHECK_TEST_ROOT=none`: none. D3DMetal converts a pipeline's shader
    // when it makes it, unless its root signature leaves the shader's resources out
    // (as the empty one does this test's): then it gives up before converting.
    let root = if std::env::var("CALVADOS_CONVERT_CHECK_TEST_ROOT").is_ok_and(|v| v == "none") {
        println!("root signature: none");
        0
    } else {
        let mut blob = 0usize;
        let mut rs = 0usize;
        // SAFETY: D3DMetal's serializer (win64) on an empty description, then the
        // device's CreateRootSignature (slot 16) on its bytes (ID3DBlob slots 3 and 4).
        unsafe {
            let desc = [0u64; 5]; // no parameters, no samplers, no flags
            if let Some(ser) = d.sym("D3D12SerializeRootSignature") {
                let ser: extern "win64" fn(*const u64, u32, *mut usize, *mut usize) -> i32 = std::mem::transmute(ser);
                let mut err = 0usize;
                if ser(desc.as_ptr(), 1, &mut blob, &mut err) >= 0 && blob != 0 {
                    let ptr: extern "win64" fn(usize) -> *const u8 = std::mem::transmute(super::d3dmetal::method(blob, 3));
                    let size: extern "win64" fn(usize) -> usize = std::mem::transmute(super::d3dmetal::method(blob, 4));
                    let f: extern "win64" fn(usize, u32, *const u8, usize, usize, *mut usize) -> i32 =
                        std::mem::transmute(super::d3dmetal::method(device, SLOT_ROOT_SIGNATURE));
                    f(device, 0, ptr(blob), size(blob), d.iid("IID_ID3D12RootSignature"), &mut rs);
                }
            }
        }
        println!("root signature: {}", if rs != 0 { "made" } else { "none" });
        rs
    };
    let compute_once = |bytes: &[u8]| -> i32 {
        // SAFETY: the device's CreateComputePipelineState (slot 11) on a description
        // pointing at live bytes; the root signature field is a borrowed pointer.
        unsafe {
            let mut desc: D3D12_COMPUTE_PIPELINE_STATE_DESC = std::mem::zeroed();
            (&raw mut desc.pRootSignature).cast::<usize>().write(root);
            desc.CS = D3D12_SHADER_BYTECODE { pShaderBytecode: bytes.as_ptr().cast(), BytecodeLength: bytes.len() };
            let make: Create<D3D12_COMPUTE_PIPELINE_STATE_DESC> = std::mem::transmute(super::d3dmetal::method(device, SLOT_COMPUTE));
            let mut pso = std::ptr::null_mut();
            let hr = make(device as *mut c_void, &desc, d.iid("IID_ID3D12PipelineState") as *const c_void, &mut pso);
            std::mem::forget(desc);
            hr
        }
    };
    let refused = |hr: i32| if hr == E_INVALIDARG { " (refused)" } else { "" };
    let mut blobs = Vec::new();
    for f in files {
        let Ok(bytes) = std::fs::read(f) else {
            eprintln!("calvados: cannot read {f}");
            return 2;
        };
        let hr = compute_once(&bytes);
        println!("{f}: CreateComputePipelineState hr={:#010x}{}", hr as u32, refused(hr));
        // The same as a pipeline stream (ID3D12Device2::CreatePipelineState), laid out as
        // larp-gpu lays its streams out: a root signature, then the shader.
        #[repr(C, align(8))]
        struct Sub<T>(D3D12_PIPELINE_STATE_SUBOBJECT_TYPE, T);
        #[repr(C)]
        struct Stream(Sub<usize>, Sub<D3D12_SHADER_BYTECODE>);
        let mut st = Stream(
            Sub(D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_ROOT_SIGNATURE, root),
            Sub(D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_CS, D3D12_SHADER_BYTECODE {
                pShaderBytecode: bytes.as_ptr().cast(),
                BytecodeLength: bytes.len(),
            }),
        );
        let sd = D3D12_PIPELINE_STATE_STREAM_DESC {
            SizeInBytes: size_of::<Stream>(),
            pPipelineStateSubobjectStream: std::ptr::from_mut(&mut st).cast(),
        };
        // SAFETY: QueryInterface, the stream method (slot 47) and Release on the device.
        unsafe {
            let qi: extern "win64" fn(usize, usize, *mut usize) -> i32 = std::mem::transmute(super::d3dmetal::method(device, 0));
            let mut two = 0usize;
            if qi(device, d.iid("IID_ID3D12Device2"), &mut two) >= 0 && two != 0 {
                let make: Create<D3D12_PIPELINE_STATE_STREAM_DESC> = std::mem::transmute(super::d3dmetal::method(two, SLOT_STREAM));
                let mut pso = std::ptr::null_mut();
                let hr = make(two as *mut c_void, &sd, d.iid("IID_ID3D12PipelineState") as *const c_void, &mut pso);
                println!("{f}: CreatePipelineState (stream) hr={:#010x}{}", hr as u32, refused(hr));
                let release: extern "win64" fn(usize) -> u32 = std::mem::transmute(super::d3dmetal::method(two, 2));
                release(two);
            }
        }
        blobs.push(bytes);
    }
    // Every device interface D3DMetal gives, asked for twice: each must come back wrapped.
    // SAFETY: QueryInterface and Release (slots 0 and 2) on the device.
    unsafe {
        let mut unwrapped = 0;
        for i in 0..=14 {
            let name = if i == 0 { "IID_ID3D12Device".to_owned() } else { format!("IID_ID3D12Device{i}") };
            for _ in 0..2 {
                let qi: extern "win64" fn(usize, usize, *mut usize) -> i32 = std::mem::transmute(super::d3dmetal::method(device, 0));
                let mut p = 0usize;
                if qi(device, d.iid(&name), &mut p) < 0 || p == 0 {
                    continue;
                }
                let table = *(p as *const usize);
                if !TABLES.lock().unwrap_or_else(|e| e.into_inner()).iter().any(|t| t.0 == table) {
                    unwrapped += 1;
                    println!("{name}: {p:#x}, NOT wrapped");
                }
                let release: extern "win64" fn(usize) -> u32 = std::mem::transmute(super::d3dmetal::method(p, 2));
                release(p);
            }
        }
        println!("device interfaces not wrapped: {unwrapped}");
    }
    // Pipelines from four threads at once, each file three times.
    let (made, no) = (std::sync::atomic::AtomicU32::new(0), std::sync::atomic::AtomicU32::new(0));
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                for _ in 0..3 {
                    for bytes in &blobs {
                        let n = if compute_once(bytes) == E_INVALIDARG { &no } else { &made };
                        n.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    }
                }
            });
        }
    });
    println!("concurrent (4 threads): {} made, {} refused", made.into_inner(), no.into_inner());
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stale_sigkill_mark_detection_ignores_real_aborts() {
        let dir = std::env::temp_dir().join(format!("calvados_cc_test_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let sigkill = dir.join("killed.txt");
        let sigabrt = dir.join("aborted.txt");
        std::fs::write(&sigkill, "signal: 9 (SIGKILL)\n\n").unwrap();
        std::fs::write(&sigabrt, "signal: 6 (SIGABRT)\nFatal error\n").unwrap();
        assert!(is_stale_sigkill_mark(&sigkill));
        assert!(!is_stale_sigkill_mark(&sigabrt));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
