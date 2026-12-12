//! Binds every function the title imports. Milestone 1 implements none of
//! them: each IAT slot points at its own small stub that, when called, names
//! the import and where the title called it from, then stops the run. The
//! first stub reached is the next function the macOS host has to provide.

use std::sync::OnceLock;

use anyhow::{Result, bail};

use crate::image::Mapped;

/// One import the title takes, as `dll!name`.
pub struct Import {
    pub dll: String,
    pub name: String,
}

static IMPORTS: OnceLock<Vec<Import>> = OnceLock::new();
static IMAGE: OnceLock<(usize, usize)> = OnceLock::new();

/// Size of one stub: `mov r11d, imm32` (6) + `mov rax, imm64` (10) + `jmp rax` (2), padded.
const STUB: usize = 32;

/// What [`bind`] did.
pub struct Bound {
    pub modules: usize,
    pub functions: usize,
}

/// Points every IAT slot of `m` at a stub of its own.
pub fn bind(m: &Mapped) -> Result<Bound> {
    let mut list = Vec::new();
    let mut slots = Vec::new();
    for module in &m.info.imports {
        for e in &module.entries {
            list.push(Import { dll: module.dll.clone(), name: e.symbol.to_string() });
            slots.push(e.iat_slot_rva);
        }
    }
    let n = list.len();
    let bytes = (n * STUB).max(1);
    // SAFETY: fresh anonymous mapping for the stubs.
    let stubs = unsafe {
        libc::mmap(
            std::ptr::null_mut(),
            bytes,
            libc::PROT_READ | libc::PROT_WRITE,
            libc::MAP_PRIVATE | libc::MAP_ANON,
            -1,
            0,
        )
    };
    if stubs == libc::MAP_FAILED {
        bail!("no memory for import stubs");
    }
    let trap = import_trap as *const () as u64;
    for (i, slot) in slots.iter().enumerate() {
        let s = stubs as usize + i * STUB;
        let mut code = [0xccu8; STUB];
        code[0..2].copy_from_slice(&[0x41, 0xbb]); // mov r11d, i
        code[2..6].copy_from_slice(&(i as u32).to_le_bytes());
        code[6..8].copy_from_slice(&[0x48, 0xb8]); // mov rax, import_trap
        code[8..16].copy_from_slice(&trap.to_le_bytes());
        code[16..18].copy_from_slice(&[0xff, 0xe0]); // jmp rax
        // SAFETY: inside the stub mapping and the image's IAT respectively.
        unsafe {
            std::ptr::copy_nonoverlapping(code.as_ptr(), s as *mut u8, STUB);
            (m.at(*slot) as *mut u64).write_unaligned(s as u64);
        }
    }
    // SAFETY: the stub mapping, now complete.
    if unsafe { libc::mprotect(stubs, bytes, libc::PROT_READ | libc::PROT_EXEC) } != 0 {
        bail!("could not make the import stubs executable");
    }
    let modules = m.info.imports.len();
    let _ = IMPORTS.set(list);
    let _ = IMAGE.set((m.base, m.size));
    Ok(Bound { modules, functions: n })
}

/// Every stub jumps here with its import's index in `r11` and the title's
/// return address on the stack.
#[unsafe(naked)]
unsafe extern "C" fn import_trap() {
    core::arch::naked_asm!(
        "mov rcx, r11",     // index
        "mov rdx, [rsp]",   // where the title called from
        "and rsp, -16",
        "sub rsp, 32",      // home space for a win64 call
        "call {report}",
        "ud2",
        report = sym unimplemented_import,
    )
}

extern "win64" fn unimplemented_import(index: u64, from: u64) -> ! {
    let (base, size) = IMAGE.get().copied().unwrap_or((0, 0));
    let what = IMPORTS
        .get()
        .and_then(|l| l.get(index as usize))
        .map_or_else(|| format!("import #{index}"), |i| format!("{}!{}", i.dll, i.name));
    let at = from as usize;
    let place = if at >= base && at < base + size {
        format!("title+{:#x}", at - base)
    } else {
        format!("{at:#x}")
    };
    eprintln!();
    eprintln!("vodka-mac: the title called {what}");
    eprintln!("           from {place} (return address)");
    eprintln!("           which the macOS host does not provide yet: this is the next function to implement.");
    std::process::exit(3);
}
