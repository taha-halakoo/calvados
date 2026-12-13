//! The Win32 file API and the CRT's low-level file descriptors, on the macOS
//! file system. Paths go through [`super::host_path`] (`G:` is the title's
//! folder, other drives live under `~/Games/calvados/drives`).
#![allow(non_snake_case)]

use std::collections::HashMap;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::os::unix::fs::{FileExt, MetadataExt};
use std::path::PathBuf;
use std::sync::{LazyLock, Mutex};

use libc::c_int;

use super::{Bool, FALSE, Handle, TRUE, cstr, host_path, unix_to_filetime, wstr};
use crate::exports;
use crate::thread::set_last_error;

pub fn exports() -> Vec<super::Export> {
    exports![
        CreateFileW, CreateFileA, CreateFile2, ReadFile, WriteFile, SetFilePointer, SetFilePointerEx, GetFileSizeEx,
        GetFileInformationByHandle, GetFileTime, SetFileTime, SetEndOfFile, FlushFileBuffers,
        GetFileAttributesW, GetFileAttributesA, GetFileAttributesExW, SetFileAttributesW, DeleteFileW,
        CreateDirectoryW, RemoveDirectoryW, MoveFileExW, CopyFile2, CreateHardLinkW, CreateSymbolicLinkW,
        FindFirstFileW, FindFirstFileExW, FindNextFileW, FindClose, GetDiskFreeSpaceExW, GetTempPathW,
        _open, _wopen, _read, _write, _close, _lseeki64,
    ]
}

const INVALID_HANDLE_VALUE: Handle = usize::MAX;
const ERROR_FILE_NOT_FOUND: u32 = 2;
const ERROR_PATH_NOT_FOUND: u32 = 3;
const ERROR_ACCESS_DENIED: u32 = 5;
const ERROR_NO_MORE_FILES: u32 = 18;
const ERROR_FILE_EXISTS: u32 = 80;
const ERROR_ALREADY_EXISTS: u32 = 183;
const FILE_ATTRIBUTE_READONLY: u32 = 0x1;
const FILE_ATTRIBUTE_DIRECTORY: u32 = 0x10;
const FILE_ATTRIBUTE_NORMAL: u32 = 0x80;

enum Entry {
    File { f: File, path: PathBuf },
    Find { items: Vec<(String, fs::Metadata)>, next: usize },
}

static OPEN: LazyLock<Mutex<HashMap<Handle, Entry>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

fn io_error(e: &std::io::Error) -> u32 {
    match e.kind() {
        std::io::ErrorKind::NotFound => ERROR_FILE_NOT_FOUND,
        std::io::ErrorKind::PermissionDenied => ERROR_ACCESS_DENIED,
        std::io::ErrorKind::AlreadyExists => ERROR_FILE_EXISTS,
        _ => ERROR_PATH_NOT_FOUND,
    }
}

fn attributes(md: &fs::Metadata) -> u32 {
    let mut a = if md.is_dir() { FILE_ATTRIBUTE_DIRECTORY } else { FILE_ATTRIBUTE_NORMAL };
    if md.permissions().readonly() {
        a |= FILE_ATTRIBUTE_READONLY;
        a &= !FILE_ATTRIBUTE_NORMAL;
    }
    a
}

fn times(md: &fs::Metadata) -> (u64, u64, u64) {
    (
        unix_to_filetime(md.ctime(), md.ctime_nsec() as u32),
        unix_to_filetime(md.atime(), md.atime_nsec() as u32),
        unix_to_filetime(md.mtime(), md.mtime_nsec() as u32),
    )
}

/// `CloseHandle` for file and find handles; `false` if `h` is not one.
pub fn close(h: Handle) -> bool {
    OPEN.lock().unwrap_or_else(|e| e.into_inner()).remove(&h).is_some()
}

fn with_file<R>(h: Handle, f: impl FnOnce(&mut File) -> std::io::Result<R>) -> Option<R> {
    let mut open = OPEN.lock().unwrap_or_else(|e| e.into_inner());
    match open.get_mut(&h) {
        Some(Entry::File { f: file, .. }) => match f(file) {
            Ok(r) => Some(r),
            Err(e) => {
                set_last_error(io_error(&e));
                None
            }
        },
        _ => {
            set_last_error(6); // ERROR_INVALID_HANDLE
            None
        }
    }
}

fn create(path: String, access: u32, disposition: u32) -> Handle {
    const GENERIC_READ: u32 = 0x8000_0000;
    const GENERIC_WRITE: u32 = 0x4000_0000;
    const GENERIC_ALL: u32 = 0x1000_0000;
    let host = host_path(&path);
    let existed = host.exists();
    let write = access & (GENERIC_WRITE | GENERIC_ALL | 0x2 | 0x4 | 0x100) != 0;
    let read = access & (GENERIC_READ | GENERIC_ALL | 0x1) != 0 || !write;
    let mut o = OpenOptions::new();
    o.read(read || host.is_dir()).write(write && !host.is_dir());
    match disposition {
        1 => {
            o.create_new(true);
        }
        2 => {
            o.create(true).truncate(true);
        }
        4 => {
            o.create(true);
        }
        5 => {
            o.truncate(true);
        }
        _ => {}
    }
    if matches!(disposition, 1 | 2 | 4)
        && let Some(dir) = host.parent()
        && !dir.exists()
        && host.starts_with(super::drives_root())
    {
        let _ = fs::create_dir_all(dir);
    }
    // Windows creates with any access, Rust's `create`/`create_new` need write access: an
    // existing file under CREATE_NEW is the caller's error, and a read-only handle that
    // creates or truncates gets its file made first.
    if disposition == 1 && existed {
        set_last_error(ERROR_FILE_EXISTS);
        return INVALID_HANDLE_VALUE;
    }
    if !write && matches!(disposition, 1 | 2 | 4 | 5) && !host.is_dir() {
        let made = match disposition {
            1 | 4 if !existed => fs::File::create(&host).map(drop),
            2 | 5 if existed || disposition == 2 => fs::File::create(&host).map(drop),
            _ => Ok(()),
        };
        if let Err(e) = made {
            set_last_error(io_error(&e));
            return INVALID_HANDLE_VALUE;
        }
        o = OpenOptions::new();
        o.read(true);
    }
    match o.open(&host) {
        Ok(f) => {
            let h = super::sync::new_other_handle();
            OPEN.lock().unwrap_or_else(|e| e.into_inner()).insert(h, Entry::File { f, path: host });
            set_last_error(if existed && matches!(disposition, 2 | 4) { ERROR_ALREADY_EXISTS } else { 0 });
            h
        }
        Err(e) => {
            set_last_error(io_error(&e));
            INVALID_HANDLE_VALUE
        }
    }
}

extern "win64" fn CreateFileW(p: *const u16, access: u32, _share: u32, _sa: usize, disp: u32, _flags: u32, _t: Handle) -> Handle {
    // SAFETY: a NUL-terminated UTF-16 path.
    create(unsafe { wstr(p) }, access, disp)
}

extern "win64" fn CreateFileA(p: *const u8, access: u32, _share: u32, _sa: usize, disp: u32, _flags: u32, _t: Handle) -> Handle {
    // SAFETY: a NUL-terminated path.
    create(unsafe { cstr(p) }, access, disp)
}

extern "win64" fn CreateFile2(p: *const u16, access: u32, _share: u32, disp: u32, _params: usize) -> Handle {
    // SAFETY: a NUL-terminated UTF-16 path.
    create(unsafe { wstr(p) }, access, disp)
}

/// OVERLAPPED: Internal, InternalHigh, Offset, OffsetHigh, hEvent.
fn overlapped_offset(ov: *mut u8) -> Option<u64> {
    if ov.is_null() {
        return None;
    }
    // SAFETY: the caller's OVERLAPPED.
    unsafe { Some(u64::from((ov.add(16) as *const u32).read_unaligned()) | u64::from((ov.add(20) as *const u32).read_unaligned()) << 32) }
}

fn complete_overlapped(ov: *mut u8, n: usize) {
    if ov.is_null() {
        return;
    }
    // SAFETY: the caller's OVERLAPPED; its event (if any) is signalled.
    unsafe {
        (ov as *mut usize).write_unaligned(0);
        (ov.add(8) as *mut usize).write_unaligned(n);
        let ev = (ov.add(24) as *const Handle).read_unaligned();
        if ev != 0 {
            super::sync::signal_event(ev);
        }
    }
}

extern "win64" fn ReadFile(h: Handle, buf: *mut u8, n: u32, done: *mut u32, ov: *mut u8) -> Bool {
    // SAFETY: the caller's buffer of `n` bytes.
    let dst = unsafe { std::slice::from_raw_parts_mut(buf, n as usize) };
    let at = overlapped_offset(ov);
    let r = with_file(h, |f| match at {
        Some(off) => {
            let mut total = 0;
            while total < dst.len() {
                let at = off + total as u64;
                let k = super::memory::kernel_write(&mut dst[total..], |b| f.read_at(b, at))?;
                if k == 0 {
                    break;
                }
                total += k;
            }
            Ok(total)
        }
        None => {
            let mut total = 0;
            while total < dst.len() {
                let k = super::memory::kernel_write(&mut dst[total..], |b| {
                    use std::io::Read;
                    (&mut *f).read(b)
                })?;
                if k == 0 {
                    break;
                }
                total += k;
            }
            Ok(total)
        }
    });
    let Some(k) = r else { return FALSE };
    if !done.is_null() {
        // SAFETY: the caller's optional out pointer.
        unsafe { done.write_unaligned(k as u32) };
    }
    complete_overlapped(ov, k);
    TRUE
}

extern "win64" fn WriteFile(h: Handle, buf: *const u8, n: u32, done: *mut u32, ov: *mut u8) -> Bool {
    // SAFETY: the caller's buffer of `n` bytes.
    let src = unsafe { std::slice::from_raw_parts(buf, n as usize) };
    let at = overlapped_offset(ov);
    let r = with_file(h, |f| match at {
        Some(off) => f.write_all_at(src, off).map(|()| src.len()),
        None => f.write_all(src).map(|()| src.len()),
    });
    let Some(k) = r else { return FALSE };
    if !done.is_null() {
        // SAFETY: the caller's optional out pointer.
        unsafe { done.write_unaligned(k as u32) };
    }
    complete_overlapped(ov, k);
    TRUE
}

fn seek(h: Handle, dist: i64, method: u32) -> Option<u64> {
    let pos = match method {
        1 => SeekFrom::Current(dist),
        2 => SeekFrom::End(dist),
        _ => SeekFrom::Start(dist as u64),
    };
    with_file(h, |f| f.seek(pos))
}

extern "win64" fn SetFilePointerEx(h: Handle, dist: i64, new: *mut i64, method: u32) -> Bool {
    let Some(p) = seek(h, dist, method) else { return FALSE };
    if !new.is_null() {
        // SAFETY: the caller's optional out pointer.
        unsafe { new.write_unaligned(p as i64) };
    }
    TRUE
}

extern "win64" fn SetFilePointer(h: Handle, low: i32, high: *mut i32, method: u32) -> u32 {
    let dist = if high.is_null() {
        i64::from(low)
    } else {
        // SAFETY: the caller's high part.
        (i64::from(unsafe { high.read_unaligned() }) << 32) | i64::from(low as u32)
    };
    let Some(p) = seek(h, dist, method) else { return u32::MAX };
    if !high.is_null() {
        // SAFETY: the caller's high part.
        unsafe { high.write_unaligned((p >> 32) as i32) };
    }
    p as u32
}

extern "win64" fn GetFileSizeEx(h: Handle, out: *mut i64) -> Bool {
    let Some(len) = with_file(h, |f| f.metadata().map(|m| m.len())) else { return FALSE };
    // SAFETY: the caller's out pointer.
    unsafe { out.write_unaligned(len as i64) };
    TRUE
}

extern "win64" fn GetFileInformationByHandle(h: Handle, out: *mut u8) -> Bool {
    let Some(md) = with_file(h, |f| f.metadata()) else { return FALSE };
    let (c, a, w) = times(&md);
    // BY_HANDLE_FILE_INFORMATION (52 bytes).
    // SAFETY: the caller's structure.
    unsafe {
        (out as *mut u32).write_unaligned(attributes(&md));
        (out.add(4) as *mut u64).write_unaligned(c);
        (out.add(12) as *mut u64).write_unaligned(a);
        (out.add(20) as *mut u64).write_unaligned(w);
        (out.add(28) as *mut u32).write_unaligned(md.dev() as u32);
        (out.add(32) as *mut u32).write_unaligned((md.len() >> 32) as u32);
        (out.add(36) as *mut u32).write_unaligned(md.len() as u32);
        (out.add(40) as *mut u32).write_unaligned(md.nlink() as u32);
        (out.add(44) as *mut u32).write_unaligned((md.ino() >> 32) as u32);
        (out.add(48) as *mut u32).write_unaligned(md.ino() as u32);
    }
    TRUE
}

extern "win64" fn GetFileTime(h: Handle, c: *mut u64, a: *mut u64, w: *mut u64) -> Bool {
    let Some(md) = with_file(h, |f| f.metadata()) else { return FALSE };
    let (tc, ta, tw) = times(&md);
    for (p, v) in [(c, tc), (a, ta), (w, tw)] {
        if !p.is_null() {
            // SAFETY: the caller's optional out pointers.
            unsafe { p.write_unaligned(v) };
        }
    }
    TRUE
}

extern "win64" fn SetFileTime(_h: Handle, _c: usize, _a: usize, _w: usize) -> Bool {
    TRUE
}

extern "win64" fn SetEndOfFile(h: Handle) -> Bool {
    with_file(h, |f| {
        let p = f.stream_position()?;
        f.set_len(p)
    })
    .map_or(FALSE, |()| TRUE)
}

extern "win64" fn FlushFileBuffers(h: Handle) -> Bool {
    with_file(h, |f| f.sync_data()).map_or(FALSE, |()| TRUE)
}

fn attrs_of(path: String) -> u32 {
    match fs::metadata(host_path(&path)) {
        Ok(md) => attributes(&md),
        Err(e) => {
            set_last_error(io_error(&e));
            u32::MAX
        }
    }
}

extern "win64" fn GetFileAttributesW(p: *const u16) -> u32 {
    // SAFETY: a NUL-terminated UTF-16 path.
    attrs_of(unsafe { wstr(p) })
}

extern "win64" fn GetFileAttributesA(p: *const u8) -> u32 {
    // SAFETY: a NUL-terminated path.
    attrs_of(unsafe { cstr(p) })
}

extern "win64" fn GetFileAttributesExW(p: *const u16, _level: u32, out: *mut u8) -> Bool {
    // SAFETY: a NUL-terminated UTF-16 path.
    let md = match fs::metadata(host_path(&unsafe { wstr(p) })) {
        Ok(md) => md,
        Err(e) => {
            set_last_error(io_error(&e));
            return FALSE;
        }
    };
    let (c, a, w) = times(&md);
    // WIN32_FILE_ATTRIBUTE_DATA (36 bytes).
    // SAFETY: the caller's structure.
    unsafe {
        (out as *mut u32).write_unaligned(attributes(&md));
        (out.add(4) as *mut u64).write_unaligned(c);
        (out.add(12) as *mut u64).write_unaligned(a);
        (out.add(20) as *mut u64).write_unaligned(w);
        (out.add(28) as *mut u32).write_unaligned((md.len() >> 32) as u32);
        (out.add(32) as *mut u32).write_unaligned(md.len() as u32);
    }
    TRUE
}

extern "win64" fn SetFileAttributesW(_p: *const u16, _a: u32) -> Bool {
    TRUE
}

fn result(r: std::io::Result<()>) -> Bool {
    match r {
        Ok(()) => TRUE,
        Err(e) => {
            set_last_error(io_error(&e));
            FALSE
        }
    }
}

extern "win64" fn DeleteFileW(p: *const u16) -> Bool {
    // SAFETY: a NUL-terminated UTF-16 path.
    result(fs::remove_file(host_path(&unsafe { wstr(p) })))
}

extern "win64" fn CreateDirectoryW(p: *const u16, _sa: usize) -> Bool {
    // SAFETY: a NUL-terminated UTF-16 path.
    let path = host_path(&unsafe { wstr(p) });
    if path.exists() {
        set_last_error(ERROR_ALREADY_EXISTS);
        return FALSE;
    }
    result(fs::create_dir_all(path))
}

extern "win64" fn RemoveDirectoryW(p: *const u16) -> Bool {
    // SAFETY: a NUL-terminated UTF-16 path.
    result(fs::remove_dir(host_path(&unsafe { wstr(p) })))
}

extern "win64" fn MoveFileExW(a: *const u16, b: *const u16, _flags: u32) -> Bool {
    // SAFETY: NUL-terminated UTF-16 paths.
    result(fs::rename(host_path(&unsafe { wstr(a) }), host_path(&unsafe { wstr(b) })))
}

extern "win64" fn CopyFile2(a: *const u16, b: *const u16, _params: usize) -> i32 {
    // SAFETY: NUL-terminated UTF-16 paths.
    match fs::copy(host_path(&unsafe { wstr(a) }), host_path(&unsafe { wstr(b) })) {
        Ok(_) => 0,
        Err(e) => (0x8007_0000u32 | io_error(&e)) as i32,
    }
}

extern "win64" fn CreateHardLinkW(new: *const u16, existing: *const u16, _sa: usize) -> Bool {
    // SAFETY: NUL-terminated UTF-16 paths.
    result(fs::hard_link(host_path(&unsafe { wstr(existing) }), host_path(&unsafe { wstr(new) })))
}

extern "win64" fn CreateSymbolicLinkW(link: *const u16, target: *const u16, _flags: u32) -> u8 {
    // SAFETY: NUL-terminated UTF-16 paths.
    u8::from(std::os::unix::fs::symlink(host_path(&unsafe { wstr(target) }), host_path(&unsafe { wstr(link) })).is_ok())
}

// ---- directory search ----

/// Case-insensitive `*` / `?` match.
fn glob(pat: &str, name: &str) -> bool {
    fn go(p: &[char], n: &[char]) -> bool {
        match (p.first(), n.first()) {
            (None, None) => true,
            (Some('*'), _) => go(&p[1..], n) || (!n.is_empty() && go(p, &n[1..])),
            (Some('?'), Some(_)) => go(&p[1..], &n[1..]),
            (Some(a), Some(b)) => a.eq_ignore_ascii_case(b) && go(&p[1..], &n[1..]),
            _ => false,
        }
    }
    let p: Vec<char> = pat.chars().collect();
    let n: Vec<char> = name.chars().collect();
    pat == "*.*" || go(&p, &n)
}

fn write_find_data(out: *mut u8, name: &str, md: &fs::Metadata) {
    let (c, a, w) = times(md);
    let units: Vec<u16> = name.encode_utf16().take(259).collect();
    // WIN32_FIND_DATAW (592 bytes): attrs, three FILETIMEs, size high/low, reserved, name[260], alt[14].
    // SAFETY: the caller's structure.
    unsafe {
        std::ptr::write_bytes(out, 0, 592);
        (out as *mut u32).write_unaligned(attributes(md));
        (out.add(4) as *mut u64).write_unaligned(c);
        (out.add(12) as *mut u64).write_unaligned(a);
        (out.add(20) as *mut u64).write_unaligned(w);
        (out.add(28) as *mut u32).write_unaligned((md.len() >> 32) as u32);
        (out.add(32) as *mut u32).write_unaligned(md.len() as u32);
        std::ptr::copy_nonoverlapping(units.as_ptr(), out.add(44) as *mut u16, units.len());
    }
}

fn find_first(pattern: String, out: *mut u8) -> Handle {
    let p = pattern.replace('/', "\\");
    let (dir, pat) = match p.rfind('\\') {
        Some(i) => (p[..i].to_owned(), p[i + 1..].to_owned()),
        None => (String::new(), p.clone()),
    };
    let host_dir = host_path(if dir.is_empty() { "." } else { &dir });
    let Ok(rd) = fs::read_dir(&host_dir) else {
        set_last_error(ERROR_PATH_NOT_FOUND);
        return INVALID_HANDLE_VALUE;
    };
    let mut items: Vec<(String, fs::Metadata)> = Vec::new();
    if let Ok(md) = fs::metadata(&host_dir) {
        for dot in [".", ".."] {
            if glob(&pat, dot) {
                items.push((dot.to_owned(), md.clone()));
            }
        }
    }
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if glob(&pat, &name)
            && let Ok(md) = e.metadata()
        {
            items.push((name, md));
        }
    }
    if items.is_empty() {
        set_last_error(ERROR_FILE_NOT_FOUND);
        return INVALID_HANDLE_VALUE;
    }
    write_find_data(out, &items[0].0, &items[0].1);
    let h = super::sync::new_other_handle();
    OPEN.lock().unwrap_or_else(|e| e.into_inner()).insert(h, Entry::Find { items, next: 1 });
    h
}

extern "win64" fn FindFirstFileW(p: *const u16, out: *mut u8) -> Handle {
    // SAFETY: a NUL-terminated UTF-16 pattern.
    find_first(unsafe { wstr(p) }, out)
}

extern "win64" fn FindFirstFileExW(p: *const u16, _level: u32, out: *mut u8, _op: u32, _filter: usize, _flags: u32) -> Handle {
    // SAFETY: a NUL-terminated UTF-16 pattern.
    find_first(unsafe { wstr(p) }, out)
}

extern "win64" fn FindNextFileW(h: Handle, out: *mut u8) -> Bool {
    let mut open = OPEN.lock().unwrap_or_else(|e| e.into_inner());
    let Some(Entry::Find { items, next }) = open.get_mut(&h) else {
        set_last_error(6);
        return FALSE;
    };
    let Some((name, md)) = items.get(*next) else {
        set_last_error(ERROR_NO_MORE_FILES);
        return FALSE;
    };
    write_find_data(out, name, md);
    *next += 1;
    TRUE
}

extern "win64" fn FindClose(h: Handle) -> Bool {
    if close(h) { TRUE } else { FALSE }
}

extern "win64" fn GetDiskFreeSpaceExW(_p: *const u16, avail: *mut u64, total: *mut u64, free: *mut u64) -> Bool {
    // SAFETY: statvfs of the drives folder into a zeroed struct.
    let (a, t) = unsafe {
        let mut s: libc::statvfs = std::mem::zeroed();
        let root = std::ffi::CString::new(super::drives_root().to_string_lossy().as_bytes()).unwrap_or_default();
        libc::statvfs(root.as_ptr(), &mut s);
        (s.f_bavail as u64 * s.f_frsize, s.f_blocks as u64 * s.f_frsize)
    };
    for (p, v) in [(avail, a), (total, t), (free, a)] {
        if !p.is_null() {
            // SAFETY: the caller's optional out pointers.
            unsafe { p.write_unaligned(v) };
        }
    }
    TRUE
}

extern "win64" fn GetTempPathW(n: u32, buf: *mut u16) -> u32 {
    let s: Vec<u16> = "T:\\\0".encode_utf16().collect();
    if (n as usize) < s.len() {
        return s.len() as u32;
    }
    // SAFETY: the caller's buffer of `n` units.
    unsafe { std::ptr::copy_nonoverlapping(s.as_ptr(), buf, s.len()) };
    (s.len() - 1) as u32
}

// ---- CRT low-level descriptors ----

fn crt_open(path: String, flags: c_int) -> c_int {
    let mut f = match flags & 3 {
        1 => libc::O_WRONLY,
        2 => libc::O_RDWR,
        _ => libc::O_RDONLY,
    };
    if flags & 0x8 != 0 {
        f |= libc::O_APPEND;
    }
    if flags & 0x100 != 0 {
        f |= libc::O_CREAT;
    }
    if flags & 0x200 != 0 {
        f |= libc::O_TRUNC;
    }
    if flags & 0x400 != 0 {
        f |= libc::O_EXCL;
    }
    let Ok(p) = std::ffi::CString::new(host_path(&path).to_string_lossy().as_bytes()) else { return -1 };
    // SAFETY: plain open of a host path.
    unsafe { libc::open(p.as_ptr(), f, 0o644) }
}

extern "win64" fn _open(p: *const u8, flags: c_int, _mode: c_int) -> c_int {
    // SAFETY: a NUL-terminated path.
    crt_open(unsafe { cstr(p) }, flags)
}

extern "win64" fn _wopen(p: *const u16, flags: c_int, _mode: c_int) -> c_int {
    // SAFETY: a NUL-terminated UTF-16 path.
    crt_open(unsafe { wstr(p) }, flags)
}

extern "win64" fn _read(fd: c_int, buf: *mut libc::c_void, n: u32) -> c_int {
    // SAFETY: the caller's buffer of `n` bytes.
    let dst = unsafe { std::slice::from_raw_parts_mut(buf as *mut u8, n as usize) };
    let r = super::memory::kernel_write(dst, |b| {
        // SAFETY: the caller's buffer.
        let k = unsafe { libc::read(fd, b.as_mut_ptr().cast(), b.len()) };
        if k < 0 { Err(std::io::Error::last_os_error()) } else { Ok(k as c_int) }
    });
    r.unwrap_or(-1)
}

extern "win64" fn _write(fd: c_int, buf: *const libc::c_void, n: u32) -> c_int {
    // SAFETY: the caller's buffer of `n` bytes.
    unsafe { libc::write(fd, buf, n as usize) as c_int }
}

extern "win64" fn _close(fd: c_int) -> c_int {
    // SAFETY: a descriptor from _open.
    unsafe { libc::close(fd) }
}

extern "win64" fn _lseeki64(fd: c_int, off: i64, whence: c_int) -> i64 {
    // SAFETY: a descriptor from _open.
    unsafe { libc::lseek(fd, off, whence) }
}
