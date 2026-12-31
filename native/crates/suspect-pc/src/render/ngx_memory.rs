// SPDX-License-Identifier: GPL-3.0-or-later
//! High-priority D3D12 residency for NVIDIA DLSS/NGX allocations (300–700 MiB).
//!
//! Ported from Xiaohu Native (`larpxiaohu/xiaohu-launcher`, GPL-3.0-or-later).
//! Ensures Windows WDDM never demotes active DLSS/FG internal textures over PCIe ahead of
//! unused file textures on 8 GB cards. Enabled by default on 8 GB class cards (`SMB_NGX_PRIORITY=0/1`).
use std::collections::VecDeque;
use std::ffi::c_void;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock, PoisonError};

use windows::Win32::Graphics::Direct3D12::*;
use windows::core::{IUnknown, Interface};

use super::card;
use super::dlss::Map;

type Allocate = unsafe extern "C" fn(*mut D3D12_RESOURCE_DESC, i32, *mut D3D12_HEAP_PROPERTIES, *mut *mut c_void);
type Release = unsafe extern "C" fn(*mut c_void);

fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = match std::env::var("SMB_NGX_PRIORITY").ok().as_deref().map(str::trim) {
            Some("0" | "off" | "false" | "no") => false,
            Some("1" | "on" | "true" | "yes") => true,
            _ => card::tight_vram(),
        };
        if on {
            tracing::info!("SMB: DLSS/NGX allocations marked high-priority VRAM residency");
        }
        on
    })
}

/// Registers our high-priority allocation callbacks on the NGX parameter map before `CreateFeature`.
pub(super) fn give(map: Map) {
    if on() {
        let (make, free): (Allocate, Release) = (allocate, release);
        map.pointer(c"ResourceAllocCallback", make as *const c_void);
        map.pointer(c"ResourceReleaseCallback", free as *const c_void);
    }
}

unsafe extern "C" fn allocate(desc: *mut D3D12_RESOURCE_DESC, state: i32, heap: *mut D3D12_HEAP_PROPERTIES, out: *mut *mut c_void) {
    if out.is_null() {
        return;
    }
    // SAFETY: NGX-owned output slot and descriptor pointers live for the call.
    let (desc, heap) = unsafe {
        out.write(std::ptr::null_mut());
        (desc.as_ref(), heap.as_ref())
    };
    let (Some(desc), Some(heap), Some(card)) = (desc, heap, card::get()) else { return };
    let make = || {
        let mut made: Option<ID3D12Resource> = None;
        // SAFETY: plain D3D12 resource creation with NGX's own descriptors.
        unsafe { card.device.CreateCommittedResource(heap, D3D12_HEAP_FLAG_NONE, desc, D3D12_RESOURCE_STATES(state), None, &mut made) }.map(|()| made)
    };
    let made = match make().or_else(|_| {
        super::promise::refused();
        make()
    }) {
        Ok(Some(made)) => made,
        refused => {
            tracing::warn!("DLSS: {}x{} allocation refused: {:?}", desc.Width, desc.Height, refused.err());
            return;
        }
    };
    if heap.Type == D3D12_HEAP_TYPE_DEFAULT {
        card::stays_as_pictures(&card.device, &[&made]);
    }
    // SAFETY: transfer ownership to NGX.
    unsafe { out.write(made.into_raw()) };
}

static LEFT: Mutex<VecDeque<(u64, Left)>> = Mutex::new(VecDeque::new());
static FRAME: AtomicU64 = AtomicU64::new(0);
const FRAMES: u64 = 6;

struct Left(#[allow(dead_code, reason = "held until in-flight GPU frames finish")] IUnknown);
// SAFETY: D3D12 COM objects are thread-safe to drop on any thread.
unsafe impl Send for Left {}

/// Releases deferred NGX resources once in-flight frames have completed.
pub(super) fn frame() {
    let now = FRAME.fetch_add(1, Relaxed) + 1;
    let _gone: Vec<_> = {
        let mut left = LEFT.lock().unwrap_or_else(PoisonError::into_inner);
        let count = left.iter().take_while(|(since, _)| since + FRAMES <= now).count();
        left.drain(..count).collect()
    };
}

unsafe extern "C" fn release(object: *mut c_void) {
    if !object.is_null() {
        // SAFETY: object was returned by `allocate` via `into_raw`.
        let left = Left(unsafe { IUnknown::from_raw(object) });
        LEFT.lock().unwrap_or_else(PoisonError::into_inner).push_back((FRAME.load(Relaxed), left));
    }
}
