//! Maps a PE32+ title image into this process the way the Windows loader does:
//! headers and sections at their RVAs, base relocations applied when the
//! preferred base is taken, and section protections set at the end.

use anyhow::{Context, Result, bail};
use larp_pe::ImageInfo;

const SCN_MEM_EXECUTE: u32 = 0x2000_0000;
const SCN_MEM_READ: u32 = 0x4000_0000;
const SCN_MEM_WRITE: u32 = 0x8000_0000;
const REL_BASED_ABSOLUTE: u16 = 0;
const REL_BASED_DIR64: u16 = 10;
const DIR_BASERELOC: usize = 5;

/// A title image mapped into this process.
pub struct Mapped {
    pub base: usize,
    pub size: usize,
    pub info: ImageInfo,
}

impl Mapped {
    /// The address of `rva` inside the mapped image.
    pub fn at(&self, rva: u32) -> usize {
        self.base + rva as usize
    }

    /// Reads a plain value at `rva`.
    ///
    /// # Safety
    /// `rva..rva + size_of::<T>()` must lie inside the image.
    pub unsafe fn read<T: Copy>(&self, rva: u32) -> T {
        // SAFETY: the caller keeps the read inside the mapping.
        unsafe { std::ptr::read_unaligned(self.at(rva) as *const T) }
    }
}

fn page_size() -> usize {
    // SAFETY: plain libc query.
    unsafe { libc::sysconf(libc::_SC_PAGESIZE) as usize }
}

fn align_up(v: usize, a: usize) -> usize {
    (v + a - 1) & !(a - 1)
}

/// Maps `data` (the title's file bytes), preferring its own image base.
pub fn map(data: &[u8]) -> Result<Mapped> {
    let info = ImageInfo::parse(data).context("not a PE32+ x64 image")?;
    let page = page_size();
    let size = align_up(info.size_of_image as usize, page);
    let want = info.image_base as usize;

    // SAFETY: anonymous private mapping; the hint is only a hint (no MAP_FIXED),
    // so nothing already mapped is replaced.
    let got = unsafe {
        libc::mmap(
            want as *mut libc::c_void,
            size,
            libc::PROT_READ | libc::PROT_WRITE,
            libc::MAP_PRIVATE | libc::MAP_ANON,
            -1,
            0,
        )
    };
    if got == libc::MAP_FAILED {
        bail!("could not reserve {size:#x} bytes for the title image");
    }
    let base = got as usize;

    // Headers: everything before the first section's data.
    let headers = info
        .sections
        .iter()
        .filter(|s| s.file_size > 0)
        .map(|s| s.file_offset as usize)
        .min()
        .unwrap_or(page)
        .min(data.len())
        .min(size);
    // SAFETY: both ranges are in bounds (checked above) and do not overlap.
    unsafe { std::ptr::copy_nonoverlapping(data.as_ptr(), base as *mut u8, headers) };

    for s in &info.sections {
        let len = (s.file_size as usize).min(s.virtual_size.max(s.file_size) as usize);
        let from = s.file_offset as usize;
        let to = s.rva as usize;
        if len == 0 {
            continue;
        }
        if from + len > data.len() || to + len > size {
            bail!("section {} lies outside the file or the image", s.name);
        }
        // SAFETY: bounds checked just above; the mapping is fresh and writable.
        unsafe { std::ptr::copy_nonoverlapping(data.as_ptr().add(from), (base + to) as *mut u8, len) };
    }

    let mapped = Mapped { base, size, info };
    let delta = base as i64 - want as i64;
    if delta != 0 {
        relocate(&mapped, data, delta)?;
    }
    Ok(mapped)
}

/// Applies the image's base relocations for a load `delta` bytes from its preferred base.
fn relocate(m: &Mapped, data: &[u8], delta: i64) -> Result<()> {
    let dir = larp_pe::layout::data_directory_offset(data, DIR_BASERELOC)
        .context("the image has no data directories")?;
    let rva = larp_pe::layout::read_u32(data, dir).unwrap_or(0) as usize;
    let len = larp_pe::layout::read_u32(data, dir + 4).unwrap_or(0) as usize;
    if rva == 0 || len == 0 {
        bail!("the preferred base is taken and the image has no relocations");
    }
    let mut at = rva;
    while at + 8 <= rva + len {
        // SAFETY: inside the relocation directory of the mapped image.
        let (page, block): (u32, u32) = unsafe { (m.read(at as u32), m.read(at as u32 + 4)) };
        if block < 8 {
            break;
        }
        for i in 0..(block as usize - 8) / 2 {
            // SAFETY: the entry lies inside this block.
            let e: u16 = unsafe { m.read((at + 8 + i * 2) as u32) };
            match e >> 12 {
                REL_BASED_ABSOLUTE => {}
                REL_BASED_DIR64 => {
                    let slot = m.at(page + u32::from(e & 0xfff)) as *mut i64;
                    // SAFETY: the relocation names a slot inside the image.
                    unsafe { slot.write_unaligned(slot.read_unaligned() + delta) };
                }
                t => bail!("unsupported relocation type {t}"),
            }
        }
        at += block as usize;
    }
    Ok(())
}

/// Gives each section the protection its characteristics ask for.
pub fn protect(m: &Mapped) -> Result<()> {
    let page = page_size();
    for s in &m.info.sections {
        let c = s.characteristics;
        let mut prot = 0;
        if c & SCN_MEM_READ != 0 {
            prot |= libc::PROT_READ;
        }
        if c & SCN_MEM_WRITE != 0 {
            prot |= libc::PROT_WRITE;
        }
        if c & SCN_MEM_EXECUTE != 0 {
            prot |= libc::PROT_EXEC | libc::PROT_READ;
        }
        let start = m.at(s.rva) & !(page - 1);
        let end = align_up(m.at(s.rva) + s.virtual_size as usize, page);
        // SAFETY: the range is inside our own mapping of the image.
        if unsafe { libc::mprotect(start as *mut libc::c_void, end - start, prot) } != 0 {
            bail!("mprotect of section {} failed: {}", s.name, std::io::Error::last_os_error());
        }
    }
    Ok(())
}
