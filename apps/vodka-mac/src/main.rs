//! vodka-mac: runs an Xbox Series title in a native macOS process.
//!
//! Milestone 1 (loader): maps the title's PE image, binds its imports to
//! reporting stubs, gives the title thread a Windows TEB/PEB/TLS through `gs`,
//! runs the TLS callbacks and the entry point, and reports how far it got.
//! See `docs/macos-port.md`.

#[cfg(not(all(target_os = "macos", target_arch = "x86_64")))]
compile_error!("vodka-mac builds for x86_64-apple-darwin (the title's code is x86-64; it runs under Rosetta 2)");

mod crash;
mod image;
mod imports;
mod thread;

use anyhow::{Context, Result};

fn main() -> Result<()> {
    let path = std::env::args().nth(1).context("usage: vodka-mac <title.exe>")?;
    eprintln!("vodka-mac: reading {path}");
    let data = std::fs::read(&path).with_context(|| format!("reading {path}"))?;

    let m = image::map(&data)?;
    let at_base = m.base as u64 == m.info.image_base;
    eprintln!(
        "  image     {:#x} bytes at {:#x} ({})",
        m.size,
        m.base,
        if at_base { "its preferred base" } else { "relocated" }
    );
    eprintln!("  sections  {}", m.info.sections.iter().map(|s| s.name.as_str()).collect::<Vec<_>>().join(" "));

    let bound = imports::bind(&m)?;
    eprintln!("  imports   {} functions from {} DLLs bound to reporting stubs", bound.functions, bound.modules);

    let tls = thread::static_tls(&m);
    let callbacks: Vec<usize> =
        m.info.tls.as_ref().map(|t| t.callback_rvas.iter().map(|&r| m.at(r)).collect()).unwrap_or_default();
    eprintln!(
        "  tls       {} ({} callbacks)",
        tls.as_ref().map_or("none".to_owned(), |_| "static block".to_owned()),
        callbacks.len()
    );
    image::protect(&m)?;
    let peb = thread::make_peb(&m);
    crash::install(m.base, m.size);

    let entry = m.at(m.info.entry_rva);
    let base = m.base;
    let stack = (m.info.stack_reserve as usize).max(64 << 20);
    eprintln!("  entry     title+{:#x}, on a {} MiB stack", m.info.entry_rva, stack >> 20);
    eprintln!("vodka-mac: starting the title");

    let tls = std::sync::Arc::new(tls);
    let runner = std::thread::Builder::new()
        .name("title-main".into())
        .stack_size(stack)
        .spawn(move || {
            crash::alt_stack();
            thread::enter(peb, (*tls).as_ref());
            for cb in callbacks {
                // SAFETY: a TLS callback of the mapped image, called as Windows does (DLL_PROCESS_ATTACH).
                let f: extern "win64" fn(usize, u32, usize) = unsafe { std::mem::transmute(cb) };
                f(base, 1, 0);
            }
            // SAFETY: the image's entry point (an EXE's: no arguments).
            let f: extern "win64" fn() -> u32 = unsafe { std::mem::transmute(entry) };
            f()
        })?;
    let code = runner.join().map_err(|_| anyhow::anyhow!("the title thread panicked"))?;
    eprintln!("vodka-mac: the title's entry point returned {code}");
    Ok(())
}
