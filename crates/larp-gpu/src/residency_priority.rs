//! WDDM video-memory residency priorities (`ID3D12Device1::SetResidencyPriority`),
//! adapted from Port Gellhorn (GPL-3.0-or-later).
//!
//! Assigns a 4-tier priority hierarchy strictly within D3D12's guaranteed
//! non-privileged range (`LOW`..=`HIGH`):
//! - [`Priority::Critical`] (`D3D12_RESIDENCY_PRIORITY_HIGH`): render targets,
//!   depth-stencil buffers, frame-gen/sharpening surfaces, and card buffer heaps.
//! - [`Priority::Elevated`] (`0x9000_0000`): shader-writable UAV textures and
//!   card UAV buffers.
//! - *(Untouched WDDM default `NORMAL`)*: streamed/sampled textures, so WDDM
//!   evicts cold streamed textures before hot frame targets under VRAM pressure.
//! - [`Priority::Low`] (`D3D12_RESIDENCY_PRIORITY_LOW`): system-memory upload
//!   and readback staging heaps.
//!
//! Enabled by default on native Windows; set `LARP_RESIDENCY_PRIORITY=0` to
//! disable. Automatically no-ops on Wine or drivers returning `E_NOTIMPL`.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use windows::Win32::Foundation::{E_NOINTERFACE, E_NOTIMPL};
use windows::Win32::Graphics::Direct3D12::{
    D3D12_RESIDENCY_PRIORITY, D3D12_RESIDENCY_PRIORITY_HIGH, D3D12_RESIDENCY_PRIORITY_LOW,
    ID3D12Device, ID3D12Device1, ID3D12Heap, ID3D12Pageable, ID3D12Resource,
};
use windows::core::Interface;

/// Midpoint between `D3D12_RESIDENCY_PRIORITY_NORMAL` (`0x7800_0000`) and
/// `D3D12_RESIDENCY_PRIORITY_HIGH` (`0xA001_0000`).
const PRIORITY_ELEVATED: D3D12_RESIDENCY_PRIORITY = D3D12_RESIDENCY_PRIORITY(0x9000_0000_u32 as i32);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Priority {
    Critical,
    Elevated,
    Low,
}

impl Priority {
    #[inline]
    pub(crate) const fn raw(self) -> D3D12_RESIDENCY_PRIORITY {
        match self {
            Self::Critical => D3D12_RESIDENCY_PRIORITY_HIGH,
            Self::Elevated => PRIORITY_ELEVATED,
            Self::Low => D3D12_RESIDENCY_PRIORITY_LOW,
        }
    }

    #[inline]
    const fn bucket(self) -> usize {
        match self {
            Self::Critical => 0,
            Self::Elevated => 1,
            Self::Low => 2,
        }
    }
}

static COUNTS: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];
static UNSUPPORTED: AtomicBool = AtomicBool::new(false);

fn enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        if crate::host::on_wine() {
            return false;
        }
        let off = std::env::var("LARP_RESIDENCY_PRIORITY")
            .ok()
            .is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "off" | "false" | "no"));
        if off {
            tracing::info!("WDDM residency priority: off (LARP_RESIDENCY_PRIORITY=0)");
            return false;
        }
        true
    })
}

fn apply(device: &ID3D12Device, pageable: &ID3D12Pageable, priority: Priority) {
    if !enabled() || UNSUPPORTED.load(Ordering::Relaxed) {
        return;
    }
    let Ok(device1) = device.cast::<ID3D12Device1>() else {
        UNSUPPORTED.store(true, Ordering::Relaxed);
        return;
    };
    let objects = [Some(pageable.clone())];
    let priorities = [priority.raw()];
    // SAFETY: valid device1, live single-element pageable slice, matching priority slice.
    match unsafe { device1.SetResidencyPriority(1, objects.as_ptr(), priorities.as_ptr()) } {
        Ok(()) => {
            COUNTS[priority.bucket()].fetch_add(1, Ordering::Relaxed);
        }
        Err(e) if e.code() == E_NOTIMPL || e.code() == E_NOINTERFACE => {
            UNSUPPORTED.store(true, Ordering::Relaxed);
        }
        Err(_) => {
            COUNTS[3].fetch_add(1, Ordering::Relaxed);
        }
    }
}

/// Sets WDDM residency priority on a committed `ID3D12Resource`.
pub(crate) fn set_resource(device: &ID3D12Device, resource: &ID3D12Resource, priority: Priority) {
    if let Ok(pageable) = resource.cast::<ID3D12Pageable>() {
        apply(device, &pageable, priority);
    }
}

/// Sets WDDM residency priority on an `ID3D12Heap`.
pub(crate) fn set_heap(device: &ID3D12Device, heap: &ID3D12Heap, priority: Priority) {
    if let Ok(pageable) = heap.cast::<ID3D12Pageable>() {
        apply(device, &pageable, priority);
    }
}

/// Picks the residency priority for a committed texture based on D3D12 resource flags.
/// Returns `None` for read-only streamed/sampled textures so they stay at WDDM `NORMAL`.
pub(crate) fn for_texture_flags(flags: u32) -> Option<Priority> {
    const ALLOW_RENDER_TARGET: u32 = 0x1;
    const ALLOW_DEPTH_STENCIL: u32 = 0x2;
    const ALLOW_UNORDERED_ACCESS: u32 = 0x4;
    if flags & (ALLOW_RENDER_TARGET | ALLOW_DEPTH_STENCIL) != 0 {
        Some(Priority::Critical)
    } else if flags & ALLOW_UNORDERED_ACCESS != 0 {
        Some(Priority::Elevated)
    } else {
        None
    }
}
