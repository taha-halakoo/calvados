//! Names of host code for crash reports: the nearest function symbol from the image's own
//! Mach-O symbol table (D3DMetal and Calvados keep theirs), which `dladdr` does not read
//! (it knows exported symbols only). Only addresses in an image's code segment are named,
//! so data a stack word points at is not taken for a frame.

use std::collections::HashMap;
use std::sync::Mutex;

/// One image: its code range and its function symbols, sorted by address.
struct Image {
    name: String,
    text: (usize, usize),
    symbols: Vec<(usize, String)>,
}

static IMAGES: Mutex<Option<HashMap<usize, Image>>> = Mutex::new(None);

/// `name+offset (image)` for host code at `at`, or `image+offset` with no symbol; None for
/// an address that is not code of a loaded image.
pub fn describe(at: usize) -> Option<String> {
    // SAFETY: an address lookup; `dladdr` reads only the loaded images' tables.
    let (header, path) = unsafe {
        let mut info: libc::Dl_info = std::mem::zeroed();
        if at < 0x1000 || libc::dladdr(at as *const libc::c_void, &mut info) == 0 || info.dli_fbase.is_null() {
            return None;
        }
        (info.dli_fbase as usize, std::ffi::CStr::from_ptr(info.dli_fname).to_string_lossy().into_owned())
    };
    let mut images = IMAGES.try_lock().ok()?;
    let image = images.get_or_insert_with(HashMap::new).entry(header).or_insert_with(|| load(header, &path));
    if !(image.text.0..image.text.1).contains(&at) {
        return None;
    }
    let i = image.symbols.partition_point(|s| s.0 <= at);
    Some(match i.checked_sub(1).map(|i| &image.symbols[i]) {
        Some((start, name)) => format!("{name}+{:#x} ({})", at - start, image.name),
        None => format!("{}+{:#x}", image.name, at - header),
    })
}

/// Reads the image at `header`: its `__TEXT` range and its defined section symbols.
fn load(header: usize, path: &str) -> Image {
    const LC_SEGMENT_64: u32 = 0x19;
    const LC_SYMTAB: u32 = 0x2;
    const N_STAB: u8 = 0xe0;
    const N_TYPE: u8 = 0x0e;
    const N_SECT: u8 = 0x0e;
    let name = path.rsplit('/').next().unwrap_or(path).to_owned();
    let mut image = Image { name, text: (0, 0), symbols: Vec::new() };
    // SAFETY: the image's Mach-O header and load commands, and its __LINKEDIT (symbol and
    // string tables), mapped while it stays loaded.
    unsafe {
        let ncmds = *((header + 16) as *const u32);
        let mut p = header + 32;
        let (mut text, mut text_size, mut le_vm, mut le_off) = (0u64, 0u64, 0u64, 0u64);
        let mut symtab = None;
        for _ in 0..ncmds {
            let cmd = *(p as *const u32);
            let size = *((p + 4) as *const u32) as usize;
            if cmd == LC_SEGMENT_64 {
                let seg = std::slice::from_raw_parts((p + 8) as *const u8, 16);
                let (vmaddr, vmsize, fileoff) = (*((p + 24) as *const u64), *((p + 32) as *const u64), *((p + 40) as *const u64));
                if seg.starts_with(b"__TEXT\0") {
                    (text, text_size) = (vmaddr, vmsize);
                } else if seg.starts_with(b"__LINKEDIT\0") {
                    (le_vm, le_off) = (vmaddr, fileoff);
                }
            } else if cmd == LC_SYMTAB {
                symtab = Some((*((p + 8) as *const u32), *((p + 12) as *const u32), *((p + 16) as *const u32)));
            }
            p += size;
        }
        let slide = header as u64 - text;
        image.text = (header, header + text_size as usize);
        let Some((symoff, nsyms, stroff)) = symtab else { return image };
        if le_vm == 0 {
            return image;
        }
        let linkedit = slide + le_vm - le_off;
        let syms = (linkedit + u64::from(symoff)) as usize;
        let strs = (linkedit + u64::from(stroff)) as usize;
        for i in 0..nsyms as usize {
            let n = syms + i * 16;
            let ty = *((n + 4) as *const u8);
            let value = *((n + 8) as *const u64);
            if ty & N_STAB != 0 || ty & N_TYPE != N_SECT || value == 0 {
                continue;
            }
            let strx = *(n as *const u32) as usize;
            let s = std::ffi::CStr::from_ptr((strs + strx) as *const std::ffi::c_char).to_string_lossy();
            let at = (slide + value) as usize;
            if (image.text.0..image.text.1).contains(&at) {
                image.symbols.push((at, s.trim_start_matches('_').to_owned()));
            }
        }
    }
    image.symbols.sort_unstable_by_key(|s| s.0);
    image
}
