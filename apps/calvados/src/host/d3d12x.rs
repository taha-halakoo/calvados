//! `d3d12_xs.dll`'s device creation: larp's `larp-gpu` (the Xbox D3D12 device titles use,
//! built on desktop D3D12) running on Apple's D3DMetal in this process. Its Direct3D and
//! Win32 imports are answered by `crate::gpu::platform`.

#![allow(non_snake_case)]

use crate::exports;
use crate::gpu::{self, d3dmetal};
use crate::progress;

pub fn exports() -> Vec<super::Export> {
    let mut e = exports![D3D12XboxCreateDevice];
    e.extend([
        ("D3D12SerializeRootSignature", larp_gpu::root::serialize as *const () as usize),
        ("D3D12SerializeVersionedRootSignature", larp_gpu::root::serialize_versioned as *const () as usize),
        // The AMD upscaler's (Series S).
        ("D3D12CreateRootSignatureDeserializer", larp_gpu::root::create_deserializer as *const () as usize),
        // A data import: the title reads the device's interface id at this address.
        ("IID_ID3D12Device", (&raw const larp_gpu::device::IID) as usize),
    ]);
    e
}

/// Calvados amber, the colour of the diagnostic host frame (`CALVADOS_HOST_FRAME`).
const AMBER: [f32; 4] = [0.78, 0.45, 0.12, 1.0];

extern "win64" fn D3D12XboxCreateDevice(adapter: usize, params: usize, iid: usize, out: usize) -> i32 {
    let d = match d3dmetal::get() {
        Ok(d) => d,
        Err(e) => stop(&format!("D3DMetal could not be loaded: {e}"), 8),
    };
    eprintln!("calvados: D3D12XboxCreateDevice: larp-gpu on D3DMetal ({}) on {}", d.path.display(), gpu::gpu_name());
    if std::env::var_os("CALVADOS_HOST_FRAME").is_some() {
        // A check of the path beneath larp-gpu: Calvados' own swap chain on the window.
        match gpu::window(0).map(|w| d3dmetal::present_host_frame(w.hwnd, AMBER, 3)) {
            Some(Ok((w, h))) => eprintln!("calvados: host frame presented ({w}x{h})"),
            Some(Err(e)) => eprintln!("calvados: host frame failed: {e}"),
            None => eprintln!("calvados: host frame: no window"),
        }
    }
    // As larp's own runtime does: resource memory from the title's allocator (which honours
    // the title's hooks), and a host GPU failure ends the run with a report.
    // SAFETY: the host's XMemAlloc/XMemFree, with the same arguments and convention
    // (addresses as words).
    let (alloc, free) = unsafe {
        (
            std::mem::transmute::<usize, larp_gpu::resource::AllocRoutine>(super::xbox::XMemAlloc as *const () as usize),
            std::mem::transmute::<usize, larp_gpu::resource::FreeRoutine>(super::xbox::XMemFree as *const () as usize),
        )
    };
    larp_gpu::resource::use_allocator(alloc, free);
    larp_gpu::on_failure(gpu_failed);
    // Pin larp-gpu frame/translator threads to Apple Silicon P-cores (USER_INTERACTIVE)
    // and push live in-world background PSO compilers onto E-cores (UTILITY), while
    // keeping bulk loading-screen warmup on all cores (USER_INITIATED).
    larp_gpu::on_frame_thread(|| {
        // SAFETY: sets QoS class on the calling pthread.
        unsafe {
            libc::pthread_set_qos_class_self_np(libc::qos_class_t::QOS_CLASS_USER_INTERACTIVE, 0);
        }
    });
    larp_gpu::on_background_thread(|ecores_only| {
        let qos = if ecores_only {
            libc::qos_class_t::QOS_CLASS_UTILITY
        } else {
            libc::qos_class_t::QOS_CLASS_USER_INITIATED
        };
        // SAFETY: sets QoS class on the calling pthread.
        unsafe {
            libc::pthread_set_qos_class_self_np(qos, 0);
        }
    });
    // SAFETY: larp-gpu's device entry, with the title's arguments as given.
    let create: extern "win64" fn(usize, usize, usize, usize) -> i32 =
        unsafe { std::mem::transmute(larp_gpu::device::create as *const () as usize) };
    let hr = create(adapter, params, iid, out);
    if hr < 0 {
        stop(&format!("larp-gpu's device creation failed (hr {:#010x})", hr as u32), 8);
    }
    progress::stage(progress::GPU);
    progress::watch_gpu();
    let (w, h) = crate::gpu::output_size();
    larp_gpu::set_display_size(w, h);
    eprintln!("calvados: the title renders for a {w}x{h} display (CALVADOS_RESOLUTION to change)");
    // The title's XMem memory is guarded as views are (no write watches on macOS).
    larp_gpu::set_view_test(crate::host::memory::is_xmem);
    eprintln!("calvados: the title's Xbox D3D12 device is up (larp-gpu on D3DMetal)");
    hr
}

/// A host GPU failure ends the run like a crash, with the progress panel.
fn gpu_failed(what: &str) -> ! {
    stop(&format!("host GPU failure: {what}"), 9)
}

fn stop(why: &str, code: i32) -> ! {
    eprintln!("calvados: {why}");
    progress::panel("d3d12_xs.dll!D3D12XboxCreateDevice (larp-gpu on D3DMetal)");
    super::ucrt::flush_all();
    std::process::exit(code)
}
