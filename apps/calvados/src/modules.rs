//! The modules of the title's process: the title image and the DLLs it ships
//! beside it (the MSVC runtime, Bink, ...), loaded and bound the way the
//! Windows loader does. Imports resolve, in order, to a DLL found in the
//! title's folder, a host function of ours, or a reporting stub.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use anyhow::{Context, Result};
use larp_pe::ImportSymbol;

use crate::image::{self, Mapped};

pub struct Module {
    /// File name as found on disk (`vcruntime140.dll`).
    pub name: String,
    pub path: PathBuf,
    pub m: Mapped,
    exports: HashMap<String, usize>,
    ordinals: HashMap<u16, usize>,
    forwards: HashMap<String, String>,
    /// Index of the module's static TLS block, if it has one.
    pub tls_index: Option<usize>,
}

impl Module {
    pub fn entry(&self) -> Option<usize> {
        (self.m.info.entry_rva != 0).then(|| self.m.at(self.m.info.entry_rva))
    }

    pub fn is_dll(&self) -> bool {
        self.m.info.is_dll()
    }
}

struct Registry {
    modules: Vec<&'static Module>,
    /// DLLs in the order their `DllMain` must run (dependencies first).
    init_order: Vec<&'static Module>,
    dir: PathBuf,
}

static REG: Mutex<Registry> = Mutex::new(Registry { modules: Vec::new(), init_order: Vec::new(), dir: PathBuf::new() });

fn reg() -> std::sync::MutexGuard<'static, Registry> {
    REG.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn all() -> Vec<&'static Module> {
    reg().modules.clone()
}

pub fn init_order() -> Vec<&'static Module> {
    reg().init_order.clone()
}

/// `module+offset` for an address, or the bare address.
pub fn describe(addr: usize) -> String {
    match module_at(addr) {
        Some(m) if m.is_dll() => format!("{}+{:#x}", m.name, addr - m.m.base),
        Some(m) => format!("title+{:#x}", addr - m.m.base),
        None => format!("{addr:#x}"),
    }
}

pub fn module_at(addr: usize) -> Option<&'static Module> {
    reg().modules.iter().copied().find(|m| addr >= m.m.base && addr < m.m.base + m.m.size)
}

pub fn by_base(base: usize) -> Option<&'static Module> {
    reg().modules.iter().copied().find(|m| m.m.base == base)
}

fn key(name: &str) -> String {
    let n = name.rsplit(['\\', '/']).next().unwrap_or(name).to_ascii_lowercase();
    if n.contains('.') { n } else { format!("{n}.dll") }
}

pub fn by_name(name: &str) -> Option<&'static Module> {
    let k = key(name);
    reg().modules.iter().copied().find(|m| m.name.to_ascii_lowercase() == k)
}

/// The title's folder (where its DLLs live).
pub fn title_dir() -> PathBuf {
    reg().dir.clone()
}

/// Finds `name` in the title's folder, case-insensitively.
fn find_file(dir: &Path, name: &str) -> Option<PathBuf> {
    let want = key(name);
    std::fs::read_dir(dir).ok()?.flatten().map(|e| e.path()).find(|p| {
        p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.to_ascii_lowercase() == want)
    })
}

/// Loads the title image and, through its imports, every DLL it ships.
pub fn load_exe(path: &Path) -> Result<&'static Module> {
    reg().dir = path.parent().map(Path::to_path_buf).unwrap_or_default();
    let m = load(path)?;
    Ok(m)
}

/// The title's folder, for tools that load DLLs with no title (`--fg-test`).
pub fn set_title_dir(dir: &str) {
    reg().dir = PathBuf::from(dir);
}

/// Folders besides the title's searched for DLLs by name: those of DLLs loaded by a path
/// (AMD's FidelityFX loader loads its effect libraries from its own folder).
static EXTRA_DIRS: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

/// Loads a DLL (`LoadLibrary`): by name from the title's folder or a folder of a DLL loaded by
/// path before; or by a path (`\` or `/`, as larp-gpu's runtimes name theirs), whose folder is
/// then searched too.
pub fn load_library(name: &str) -> Option<&'static Module> {
    if name.contains('\\') || name.contains('/') {
        let path = PathBuf::from(name.replace('\\', "/"));
        let file = path.file_name()?.to_str()?.to_owned();
        if let Some(m) = by_name(&file) {
            return Some(m);
        }
        if !path.is_file() {
            return None;
        }
        if let Some(dir) = path.parent() {
            let mut dirs = EXTRA_DIRS.lock().unwrap_or_else(|e| e.into_inner());
            if !dirs.iter().any(|d| d == dir) {
                dirs.push(dir.to_path_buf());
            }
        }
        return match load(&path) {
            Ok(m) => Some(m),
            Err(e) => {
                eprintln!("calvados: {}: {e:#}", path.display());
                None
            }
        };
    }
    if let Some(m) = by_name(name) {
        return Some(m);
    }
    let dir = title_dir();
    let path = find_file(&dir, name).or_else(|| {
        let dirs = EXTRA_DIRS.lock().unwrap_or_else(|e| e.into_inner()).clone();
        dirs.iter().find_map(|d| find_file(d, name))
    })?;
    load(&path).ok()
}

/// `calvados --check-dll <dll> [title folder]`: loads a DLL as the title's `LoadLibrary`
/// would (its imports bound: the title folder's DLLs, then host functions), runs none of its
/// code, and prints what each import was bound to: the imports still stubs are what a
/// runtime would call into nothing.
pub fn check_dll(dll: &str, title: Option<&str>) -> i32 {
    if let Some(t) = title {
        reg().dir = PathBuf::from(t);
    }
    let Some(m) = load_library(dll) else {
        eprintln!("check-dll: {dll} did not load");
        return 2;
    };
    let mut stubs = Vec::new();
    let mut count = [0usize; 3];
    for (d, sym, b) in BINDINGS.lock().unwrap_or_else(|e| e.into_inner()).iter() {
        match b {
            Binding::Host => count[0] += 1,
            Binding::Shipped => count[1] += 1,
            Binding::Stub => {
                count[2] += 1;
                stubs.push(format!("{d}!{sym}"));
            }
        }
    }
    println!(
        "check-dll: {} at {:#x} (with every DLL it pulled in): {} imports bound to host functions, {} to shipped DLLs, {} stubs",
        m.name, m.m.base, count[0], count[1], count[2]
    );
    for s in &stubs {
        println!("  stub: {s}");
    }
    i32::from(!stubs.is_empty())
}

fn load(path: &Path) -> Result<&'static Module> {
    let data = std::fs::read(path).with_context(|| format!("reading {}", path.display()))?;
    let m = image::map(&data).with_context(|| format!("mapping {}", path.display()))?;
    let mut exports = HashMap::new();
    let mut ordinals = HashMap::new();
    let mut forwards = HashMap::new();
    for e in &m.info.exports {
        match (&e.rva, &e.forward) {
            (Some(rva), _) => {
                let at = m.at(*rva);
                ordinals.insert(e.ordinal, at);
                if let Some(n) = &e.name {
                    exports.insert(n.clone(), at);
                }
            }
            (None, Some(f)) => {
                if let Some(n) = &e.name {
                    forwards.insert(n.clone(), f.clone());
                }
            }
            _ => {}
        }
    }
    let tls_index = crate::thread::register_static_tls(&m);
    if !m.info.is_dll() {
        if let Some(i) = tls_index {
            TITLE_TLS_INDEX.store(i, std::sync::atomic::Ordering::Release);
        }
    }
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("?").to_owned();
    let module: &'static Module =
        Box::leak(Box::new(Module { name, path: path.to_path_buf(), m, exports, ordinals, forwards, tls_index }));
    // Registered before its imports are bound, so a cycle finds it.
    reg().modules.push(module);
    bind(module);
    image::protect(&module.m)?;
    if module.is_dll() {
        reg().init_order.push(module);
    }
    Ok(module)
}

/// Resolves `name` in `module`'s exports, following forwarders.
pub fn export(module: &'static Module, name: &str) -> Option<usize> {
    if let Some(&a) = module.exports.get(name) {
        return Some(a);
    }
    let f = module.forwards.get(name)?;
    let (dll, sym) = f.split_once('.')?;
    let target = load_library(dll)?;
    match sym.strip_prefix('#') {
        Some(o) => o.parse().ok().and_then(|o| target.ordinals.get(&o).copied()),
        None => export(target, sym),
    }
}

/// How one import was bound.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Binding {
    /// A host function of ours.
    Host,
    /// An export of a DLL the title ships.
    Shipped,
    /// A reporting stub: not provided yet.
    Stub,
}

/// Every import binding made so far: (dll, function, binding).
pub static BINDINGS: Mutex<Vec<(String, String, Binding)>> = Mutex::new(Vec::new());

/// Points every IAT slot of `module` at its target.
fn bind(module: &'static Module) {
    let dir = title_dir();
    for imp in &module.m.info.imports {
        let shipped = find_file(&dir, &imp.dll).and_then(|p| by_name(&imp.dll).map(Ok).unwrap_or_else(|| load(&p)).ok());
        for e in &imp.entries {
            let target = match (&shipped, &e.symbol) {
                (Some(dll), ImportSymbol::Name { name, .. }) => export(dll, name),
                (Some(dll), ImportSymbol::Ordinal(o)) => dll.ordinals.get(o).copied(),
                (None, ImportSymbol::Name { name, .. }) => crate::host::lookup(name),
                (None, ImportSymbol::Ordinal(o)) if imp.dll.eq_ignore_ascii_case("ws2_32.dll") => {
                    crate::host::net::ordinal_name(*o).and_then(crate::host::lookup)
                }
                (None, ImportSymbol::Ordinal(1)) if imp.dll.eq_ignore_ascii_case("gameinput.dll") => {
                    crate::host::lookup("GameInputCreate")
                }
                (None, ImportSymbol::Ordinal(1)) if imp.dll.eq_ignore_ascii_case("xaudio2_9.dll") => {
                    crate::host::lookup("XAudio2Create")
                }
                (None, ImportSymbol::Ordinal(_)) => None,
            };
            let binding = match (&target, &shipped) {
                (None, _) => Binding::Stub,
                (Some(_), Some(_)) => Binding::Shipped,
                (Some(_), None) => Binding::Host,
            };
            BINDINGS.lock().unwrap_or_else(|e| e.into_inner()).push((imp.dll.clone(), e.symbol.to_string(), binding));
            let name = e.symbol.to_string();
            let at = match (target, binding) {
                (Some(t), Binding::Host) if crate::trace::traceable(&name) => crate::trace::thunk(&name, t),
                (Some(t), _) => t,
                (None, _) => crate::stubs::stub(&imp.dll, &name),
            };
            // SAFETY: the IAT slot lies inside the mapped image, still writable.
            unsafe { (module.m.at(e.iat_slot_rva) as *mut u64).write_unaligned(at as u64) };
        }
    }
}

/// Points the IAT slot of `module`'s import from `dll` (its name without `.dll`, case
/// ignored) whose name starts with `symbol` at `to`: what the slot held, `None` if there is no
/// such import. For larp's import hooks (`crate::hooks::bvh`).
pub fn hook_import(module: &'static Module, dll: &str, symbol: &str, to: usize) -> Option<usize> {
    for imp in &module.m.info.imports {
        if !imp.dll.to_ascii_lowercase().trim_end_matches(".dll").eq(&dll.to_ascii_lowercase()) {
            continue;
        }
        for e in &imp.entries {
            let ImportSymbol::Name { name, .. } = &e.symbol else { continue };
            if !name.starts_with(symbol) {
                continue;
            }
            let at = module.m.at(e.iat_slot_rva);
            // SAFETY: the IAT slot inside the mapped image.
            let was = unsafe { (at as *const u64).read_unaligned() } as usize;
            // SAFETY: as above; the bytes compared before the write, no title code runs yet.
            unsafe { crate::patch::patch(at, &(was as u64).to_le_bytes(), &(to as u64).to_le_bytes()) }.ok()?;
            return Some(was);
        }
    }
    None
}

/// The bound import of `module` from `dll` whose name starts with `symbol`: its slot's value.
pub fn bound_import(module: &'static Module, dll: &str, symbol: &str) -> Option<usize> {
    module.m.info.imports.iter().filter(|i| i.dll.to_ascii_lowercase().trim_end_matches(".dll") == dll.to_ascii_lowercase()).find_map(|imp| {
        imp.entries.iter().find_map(|e| match &e.symbol {
            // SAFETY: the IAT slot inside the mapped image.
            ImportSymbol::Name { name, .. } if name.starts_with(symbol) => Some(unsafe { (module.m.at(e.iat_slot_rva) as *const u64).read_unaligned() } as usize),
            _ => None,
        })
    })
}

/// `GetProcAddress` for a host DLL name: our function, else a stub.
pub fn host_proc(dll: &str, name: &str) -> usize {
    crate::host::lookup(name).unwrap_or_else(|| crate::stubs::stub(dll, name))
}

/// The title executable's static TLS index (`usize::MAX` before it is loaded or if it has
/// none): its slot in every thread's TLS array.
static TITLE_TLS_INDEX: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(usize::MAX);

/// The title executable's static TLS index, once it is loaded.
pub fn title_tls_index() -> Option<usize> {
    let i = TITLE_TLS_INDEX.load(std::sync::atomic::Ordering::Acquire);
    (i != usize::MAX).then_some(i)
}
