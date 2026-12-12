//! `d3d12_xs.dll`'s device creation, on Apple's D3DMetal running in this process.
//!
//! The title gets an Xbox D3D12 device: larp's `larp-gpu` implements that device on top
//! of desktop D3D12, and running it on D3DMetal is the next step of milestone 5. Until
//! then, `D3D12XboxCreateDevice` brings up everything beneath it (D3DMetal, the device,
//! the queue, a swap chain on the title's window) and shows Calvados' first frame there,
//! then stops: handing the title a desktop device would fail at its first Xbox method.

#![allow(non_snake_case)]

use crate::gpu::{self, d3dmetal};
use crate::exports;
use crate::progress;

pub fn exports() -> Vec<super::Export> {
    exports![D3D12XboxCreateDevice]
}

/// Calvados amber, the colour of the first frame.
const AMBER: [f32; 4] = [0.78, 0.45, 0.12, 1.0];

extern "win64" fn D3D12XboxCreateDevice(_adapter: usize, _params: usize, _iid: usize, _out: *mut usize) -> i32 {
    let d = match d3dmetal::get() {
        Ok(d) => d,
        Err(e) => stop(&format!("D3DMetal could not be loaded: {e}"), 8),
    };
    eprintln!("calvados: D3D12XboxCreateDevice: Direct3D 12 through D3DMetal ({})", d.path.display());
    if let Err(e) = d3dmetal::gpu() {
        stop(&format!("D3DMetal device creation: {e}"), 8);
    }
    progress::stage(progress::GPU);
    eprintln!("calvados: D3DMetal device and queue ready on {}", gpu::gpu_name());
    match gpu::window(0) {
        Some(w) => match d3dmetal::present_host_frame(w.hwnd, AMBER, 3) {
            Ok((width, height)) => eprintln!(
                "calvados: first frame presented in the \"{}\" window ({width}x{height}): swap chain, command list and present all work",
                gpu::WINDOW_TITLE
            ),
            Err(e) => eprintln!("calvados: presenting into the window failed: {e}"),
        },
        None => eprintln!("calvados: the title has made no window yet"),
    }
    eprintln!("calvados: next is the title's own Xbox D3D12 device: larp-gpu running on D3DMetal (milestone 5)");
    progress::panel("d3d12_xs.dll!D3D12XboxCreateDevice, with D3DMetal up (the title's Xbox device is next)");
    if gpu::window(0).is_none() {
        std::process::exit(4);
    }
    eprintln!("calvados: close the {} window (or press Ctrl-C) to finish", gpu::WINDOW_TITLE);
    super::ucrt::flush_all();
    loop {
        std::thread::park();
    }
}

fn stop(why: &str, code: i32) -> ! {
    eprintln!("calvados: {why}");
    progress::panel("d3d12_xs.dll!D3D12XboxCreateDevice");
    super::ucrt::flush_all();
    std::process::exit(code)
}
