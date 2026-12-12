//! The texture allocator's shim (`d3d12ma/shim.cpp`, D3D12 Memory Allocator) where it is
//! not built, as on macOS (Calvados, on Apple's D3DMetal): each texture the title places is
//! a committed resource of its own. The shim's reason to exist, the cost of a committed
//! texture in Microsoft's graphics kernel, does not carry over to Metal, where a committed
//! resource is one texture allocation.
//!
//! Same functions and meanings as the shim's (`crate::texheap`), with no heaps: the counts
//! of heaps and blocks are the textures' own bytes, nothing is ever sparse, and nothing is
//! relocated.

use std::ffi::c_void;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

use windows::Win32::Graphics::Direct3D12::{
    D3D12_CPU_PAGE_PROPERTY_UNKNOWN, D3D12_HEAP_FLAG_NONE, D3D12_HEAP_PROPERTIES, D3D12_HEAP_TYPE_DEFAULT,
    D3D12_MEMORY_POOL_UNKNOWN, D3D12_RESOURCE_DESC, D3D12_RESOURCE_STATES, ID3D12Device, ID3D12Resource,
};
use windows::core::{HRESULT, Interface};

const S_OK: HRESULT = HRESULT(0);
const E_INVALIDARG: HRESULT = HRESULT(0x8007_0057_u32 as i32);
const E_NOTIMPL: HRESULT = HRESULT(0x8000_4001_u32 as i32);

/// What the shim's heaps object holds here: the bytes of the textures made.
struct Heaps {
    bytes: AtomicU64,
    count: AtomicU64,
}

#[unsafe(no_mangle)]
extern "C" fn larp_d3d12ma_create(
    _device: *mut c_void,
    _adapter: *mut c_void,
    _block: u64,
    _flags: u32,
    heaps: *mut *mut c_void,
) -> HRESULT {
    if heaps.is_null() {
        return E_INVALIDARG;
    }
    let made = Box::new(Heaps { bytes: AtomicU64::new(0), count: AtomicU64::new(0) });
    // SAFETY: the caller's out pointer.
    unsafe { heaps.write(Box::into_raw(made).cast()) };
    S_OK
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
extern "C" fn larp_d3d12ma_texture(
    heaps: *mut c_void,
    device: *mut c_void,
    desc: *const D3D12_RESOURCE_DESC,
    state: i32,
    _grow: i32,
    texture: *mut *mut c_void,
    bytes: *mut u64,
    how: *mut u32,
    saved: *mut u64,
) -> HRESULT {
    if heaps.is_null() || device.is_null() || desc.is_null() || texture.is_null() {
        return E_INVALIDARG;
    }
    // SAFETY: a live device the caller holds, borrowed for the call.
    let Some(device) = (unsafe { ID3D12Device::from_raw_borrowed(&device) }) else {
        return E_INVALIDARG;
    };
    let props = D3D12_HEAP_PROPERTIES {
        Type: D3D12_HEAP_TYPE_DEFAULT,
        CPUPageProperty: D3D12_CPU_PAGE_PROPERTY_UNKNOWN,
        MemoryPoolPreference: D3D12_MEMORY_POOL_UNKNOWN,
        CreationNodeMask: 1,
        VisibleNodeMask: 1,
    };
    let mut made: Option<ID3D12Resource> = None;
    // SAFETY: a whole description the caller holds; the out value is ours.
    let result = unsafe {
        device.CreateCommittedResource(&props, D3D12_HEAP_FLAG_NONE, desc, D3D12_RESOURCE_STATES(state), None, &mut made)
    };
    if let Err(e) = result {
        return e.code();
    }
    let Some(made) = made else { return E_INVALIDARG };
    // SAFETY: the same description, for its size.
    let size = unsafe { device.GetResourceAllocationInfo(0, std::slice::from_ref(&*desc)) }.SizeInBytes;
    // SAFETY: the shim's object, made by `larp_d3d12ma_create`.
    let h = unsafe { &*heaps.cast::<Heaps>() };
    h.bytes.fetch_add(size, Relaxed);
    h.count.fetch_add(1, Relaxed);
    // SAFETY: the caller's out pointers (the optional ones checked).
    unsafe {
        texture.write(made.into_raw());
        if !bytes.is_null() {
            bytes.write(size);
        }
        if !how.is_null() {
            how.write(0);
        }
        if !saved.is_null() {
            saved.write(0);
        }
    }
    S_OK
}

/// Writes `v` to each non-null pointer.
fn put(outs: &[*mut u64], v: u64) {
    for &o in outs {
        if !o.is_null() {
            // SAFETY: the caller's out pointer.
            unsafe { o.write(v) };
        }
    }
}

#[unsafe(no_mangle)]
extern "C" fn larp_d3d12ma_bytes(heaps: *mut c_void, all: *mut u64, taken: *mut u64) {
    // SAFETY: the shim's object, or null.
    let made = unsafe { heaps.cast::<Heaps>().as_ref() }.map_or(0, |h| h.bytes.load(Relaxed));
    put(&[all, taken], made);
}

#[unsafe(no_mangle)]
extern "C" fn larp_d3d12ma_blocks(_heaps: *mut c_void, count: *mut u64, bytes: *mut u64) {
    put(&[count, bytes], 0);
}

#[unsafe(no_mangle)]
extern "C" fn larp_d3d12ma_where(_heaps: *mut c_void, _texture: *mut c_void, heap: *mut u64, taken: *mut u64, size: *mut u64) {
    put(&[heap, taken, size], 0);
}

#[unsafe(no_mangle)]
extern "C" fn larp_d3d12ma_sparse(
    _heaps: *mut c_void,
    _most: u64,
    _sparse: *mut u64,
    _cap: u64,
    count: *mut u64,
    free: *mut u64,
) {
    put(&[count, free], 0);
}

#[unsafe(no_mangle)]
extern "C" fn larp_d3d12ma_relocate(
    _heaps: *mut c_void,
    _device: *mut c_void,
    _old: *mut c_void,
    _state: i32,
    _texture: *mut *mut c_void,
    _bytes: *mut u64,
) -> HRESULT {
    E_NOTIMPL
}
