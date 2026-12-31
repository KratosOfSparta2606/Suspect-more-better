// SPDX-License-Identifier: GPL-3.0-or-later
//! Prefetches what rays can hit out of RAM into CPU L1/L2 cache before the engine gathers it.
//!
//! Ported from Xiaohu Native (`larpxiaohu/xiaohu-launcher`, GPL-3.0-or-later; idea NOTICE#27).
//! On by default in SMB (`SMB_RAY_AHEAD=0` disables). 100% bit-identical output — only issues
//! `_mm_prefetch(_MM_HINT_T0)` along the exact pointer chains the engine reads immediately after.
use std::arch::x86_64::{_MM_HINT_T0, _mm_prefetch};
use std::sync::atomic::{AtomicUsize, Ordering::*};

use crate::title::get;

/// `fn(scene)`, and its single call site.
const GATHERS: usize = 0x326_1FD0;
const CALL: (usize, [u8; 5]) = (0x16E_FAB6, [0xE8, 0x15, 0x25, 0xB7, 0x01]);
/// Current frame counter (`+0x32622c7`).
const FRAME: usize = 0x77A_E494;

/// The scene's two gather lists: `[list_ptr_offset, count_offset]` (`+0x32626dd`).
const LISTS: [[usize; 2]; 2] = [[0xB0, 0xAC], [0xA0, 0x9C]];
const ENTRY: usize = 24;
const TOO_MANY: u32 = 1 << 16;

// Entity field offsets read by the title's gather loop.
const MODEL: usize = 0x8;
const SEEN: usize = 0x10;
const NUMBER: usize = 0xC0;
const KIND: usize = 0x138;
const PARTS_IN: usize = 0x298;
const PARTS_BEHIND: usize = 0x220;
const PARTS_BIT: (usize, u8) = (0x33D, 0x10);
const STAND: usize = 0x90;
const STRUCTURE: usize = 0x50;
const HAS_ONE: usize = 0x31;

/// Entries prefetched in parallel per block to overlap memory latency.
const BLOCK: usize = 12;

fn reads_model(kind: u8) -> bool {
    !matches!(kind, 0x0 | 0x1 | 0x8 | 0xD | 0x10 | 0x15 | 0x19)
}

#[inline(always)]
fn ask(at: usize) {
    // SAFETY: `_mm_prefetch` is a non-faulting hint; invalid addresses are ignored by hardware.
    unsafe { _mm_prefetch::<_MM_HINT_T0>(at as *const i8) }
}

/// # Safety
/// `things` must come from a live gather list that the engine reads on this thread in `frame`.
#[inline]
unsafe fn block(things: &mut [usize], frame: u32) {
    let mut model = [0usize; BLOCK];
    let mut parts = [0usize; BLOCK];
    for &t in things.iter() {
        for line in [0, NUMBER, KIND] {
            ask(t.wrapping_add(line));
        }
    }
    // SAFETY: every read mirrors the engine's own gather loop immediately following.
    unsafe {
        for (n, t) in things.iter_mut().enumerate() {
            if *t == 0 || get::<u32>(*t + SEEN) != frame || get::<u32>(*t + NUMBER) == u32::MAX {
                *t = 0;
                continue;
            }
            let kind = get::<u8>(*t + KIND);
            if reads_model(kind) {
                model[n] = get(*t + MODEL);
                ask(model[n]);
                ask(model[n].wrapping_add(STRUCTURE));
            }
            if matches!(kind, 0x6 | 0x1B) {
                parts[n] = *t;
                for line in [PARTS_IN, PARTS_BEHIND, PARTS_BIT.0] {
                    ask(*t + line);
                }
            }
        }
        for n in 0..things.len() {
            if model[n] != 0 {
                model[n] = get(model[n] + STRUCTURE);
                ask(model[n]);
            }
            if parts[n] != 0 {
                let t = parts[n];
                let behind = get::<u8>(t + PARTS_BIT.0) & PARTS_BIT.1 == 0;
                parts[n] = if behind { get(t + PARTS_BEHIND) } else { 0 };
                ask(if behind { parts[n].wrapping_add(STAND) } else { get(t + PARTS_IN) });
            }
        }
        for n in 0..things.len() {
            if model[n] != 0 {
                model[n] = get(model[n]);
                ask(model[n]);
            }
            if parts[n] != 0 {
                ask(get(parts[n] + STAND));
            }
        }
        for &on in model[..things.len()].iter().filter(|&&on| on != 0) {
            ask(get::<usize>(on).wrapping_add(HAS_ONE));
        }
    }
}

/// # Safety
/// `scene` must be the live scene pointer passed to `GATHERS`.
unsafe fn go_ahead(scene: usize, frame: u32) {
    for [list, count] in LISTS {
        // SAFETY: by contract.
        let (list, count) = unsafe { (get::<usize>(scene + list), get::<u32>(scene + count)) };
        if list == 0 || count > TOO_MANY {
            continue;
        }
        for first in (0..count as usize).step_by(BLOCK) {
            let len = BLOCK.min(count as usize - first);
            // SAFETY: entries within the list bounds.
            let mut things: [usize; BLOCK] = std::array::from_fn(|n| if n < len { unsafe { get(list + (first + n) * ENTRY) } } else { 0 });
            // SAFETY: by contract.
            unsafe { block(&mut things[..len], frame) };
        }
    }
}

static BASE: AtomicUsize = AtomicUsize::new(0);

unsafe extern "system" fn gathers(scene: usize) -> usize {
    let base = BASE.load(Acquire);
    // SAFETY: live scene and frame counter right before the engine gathers it.
    unsafe { go_ahead(scene, get(base + FRAME)) };
    // SAFETY: original gather function with its exact ABI.
    unsafe { std::mem::transmute::<usize, unsafe extern "system" fn(usize) -> usize>(base + GATHERS)(scene) }
}

fn enabled() -> bool {
    !std::env::var("SMB_RAY_AHEAD")
        .ok()
        .is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "off" | "false" | "no"))
}

/// # Safety
/// See [`super::install`].
pub(super) unsafe fn install(base: usize) {
    if !enabled() {
        tracing::info!("SMB: ray_ahead prefetch disabled (SMB_RAY_AHEAD=0)");
        return;
    }
    BASE.store(base, Release);
    // SAFETY: call_site verifies the expected 5 bytes before patching.
    match unsafe { suspect_loader::call_site(base + CALL.0, &CALL.1, gathers as *const () as usize) } {
        Ok(()) => tracing::info!("SMB: RT scene gather CPU prefetch active (+{:#x})", CALL.0),
        Err(e) => tracing::warn!("SMB: RT scene gather prefetch skipped: {e}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn call_target_matches_gathers() {
        let away = i32::from_le_bytes(CALL.1[1..].try_into().unwrap());
        assert_eq!((CALL.1[0], (CALL.0 + 5).wrapping_add_signed(away as isize)), (0xE8, GATHERS));
    }
}
