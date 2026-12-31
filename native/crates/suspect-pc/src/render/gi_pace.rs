// SPDX-License-Identifier: GPL-3.0-or-later
//! World-space RTGI cache pacing (`SMB_GI_CHECK_HZ`, `SMB_GI_CACHE_HZ`).
//!
//! Ported from Xiaohu Native (`larpxiaohu/xiaohu-launcher`, GPL-3.0-or-later).
//! GTA VI's two RTGI world-space caches (`CS_IrradianceCache_ShadeVerify` and
//! `CS_Primary_ShadeVerify`) were built for 30 Hz on console; at 45–60 FPS on PC they run
//! ~1.5–2x more often than designed. Pacing them to 35 Hz (staggered in anti-phase) keeps
//! full console-or-better RTGI responsiveness while trimming redundant RTGI GPU overhead.
//! Set `SMB_GI_CHECK_HZ=0` and `SMB_GI_CACHE_HZ=0` to disable at any time.
use std::sync::{Mutex, Once, OnceLock};
use std::time::Instant;

use super::plan::Source;

const BUDGET: u32 = 256;
const LEAST: u32 = 96;
const SETTLE: u32 = 60;
const LONG_US: u64 = 250_000;
const LATE_MOST: u64 = 4;
const EARLY_US: u64 = 1_500;

const CHECK_HITS: u64 = 0x5a51_983c_7d66_607b; // CS_IrradianceCache_ShadeVerify
const CHECK_SURFACES: u64 = 0xba8d_7e91_86d1_3c60; // CS_Primary_ShadeVerify
const SCHED_HITS: u64 = 0x29cb_081b_31c4_db70; // CS_IrradianceCache_Schedule
const SCHED_SURFACES: u64 = 0x321c_c098_721d_9ca3; // CS_Primary_Schedule

fn parse_hz(var: &str, min: u32, max: u32) -> Option<u32> {
    let raw = std::env::var(var).ok()?;
    let t = raw.trim().to_ascii_lowercase();
    if t.is_empty() || matches!(t.as_str(), "0" | "off" | "false" | "no") {
        None
    } else {
        t.parse::<u32>().ok().filter(|hz| (min..=max).contains(hz))
    }
}

fn check_hz() -> Option<u32> {
    static HZ: OnceLock<Option<u32>> = OnceLock::new();
    *HZ.get_or_init(|| {
        let hz = parse_hz("SMB_GI_CHECK_HZ", 10, 120);
        if let Some(hz) = hz {
            tracing::info!(hz, "SMB: RTGI cache verify checks paced at {hz} Hz (SMB_GI_CHECK_HZ=0 to disable)");
        }
        hz
    })
}

fn cache_hz() -> Option<u32> {
    static HZ: OnceLock<Option<u32>> = OnceLock::new();
    *HZ.get_or_init(|| {
        let hz = parse_hz("SMB_GI_CACHE_HZ", 20, 120);
        if let Some(hz) = hz {
            tracing::info!(hz, "SMB: RTGI cache scheduled turnover paced at {hz} Hz (SMB_GI_CACHE_HZ=0 to disable)");
        }
        hz
    })
}

fn check_cache(hash: u64) -> Option<usize> {
    match hash {
        CHECK_HITS => Some(0),
        CHECK_SURFACES => Some(1),
        _ => None,
    }
}

fn schedule_cache(hash: u64) -> Option<usize> {
    match hash {
        SCHED_HITS => Some(0),
        SCHED_SURFACES => Some(1),
        _ => None,
    }
}

struct Rate {
    last_frame: Option<u64>,
    last_us: u64,
    steady: u32,
    due_us: u64,
    last_ran: bool,
}

impl Rate {
    const fn new() -> Self {
        Self { last_frame: None, last_us: 0, steady: 0, due_us: 0, last_ran: true }
    }

    fn runs_now(&mut self, frame: u64, now_us: u64, period_us: u64, phase_us: u64) -> bool {
        let first_due = |now: u64| now.saturating_add(period_us.saturating_sub(phase_us));
        match self.last_frame {
            Some(last) if last == frame => return self.last_ran,
            Some(last) if frame < last && last - frame <= LATE_MOST => return self.last_ran,
            Some(last) if frame > last => {
                let took = now_us.saturating_sub(self.last_us) / (frame - last);
                self.last_frame = Some(frame);
                self.last_us = now_us;
                if took >= LONG_US {
                    self.steady = 0;
                    self.due_us = first_due(now_us);
                    self.last_ran = true;
                    return true;
                }
                self.steady = self.steady.saturating_add(1);
            }
            _ => {
                self.last_frame = Some(frame);
                self.last_us = now_us;
                self.steady = 0;
                self.due_us = first_due(now_us);
                self.last_ran = true;
                return true;
            }
        }
        if self.steady < SETTLE {
            self.due_us = first_due(now_us);
            self.last_ran = true;
            return true;
        }
        if now_us + EARLY_US < self.due_us {
            self.last_ran = false;
            return false;
        }
        let over = now_us.saturating_sub(self.due_us) / period_us.max(1);
        self.due_us = self.due_us.saturating_add((over + 1).saturating_mul(period_us));
        self.last_ran = true;
        true
    }
}

struct Pace {
    last: Option<(u64, u64)>,
    frame_us: u64,
    steady: u32,
}

impl Pace {
    const fn new() -> Self {
        Self { last: None, frame_us: 0, steady: 0 }
    }

    fn budget(&mut self, frame: u64, now_us: u64, hz: u32) -> u32 {
        match self.last {
            Some((last, _)) if last == frame => {}
            Some((last, _)) if frame < last && last - frame <= LATE_MOST => {}
            Some((last, at)) if frame > last => {
                let took = now_us.saturating_sub(at) / (frame - last);
                self.last = Some((frame, now_us));
                if took >= LONG_US {
                    self.frame_us = 0;
                    self.steady = 0;
                } else {
                    self.frame_us = if self.frame_us == 0 { took } else { (self.frame_us * 15 + took) / 16 };
                    self.steady = self.steady.saturating_add(1);
                }
            }
            _ => {
                self.last = Some((frame, now_us));
                self.frame_us = 0;
                self.steady = 0;
            }
        }
        if self.steady < SETTLE {
            return BUDGET;
        }
        let cells = (u64::from(BUDGET) * u64::from(hz) * self.frame_us).div_ceil(1_000_000);
        cells.clamp(u64::from(LEAST), u64::from(BUDGET)) as u32
    }
}

/// Whether an indirect compute dispatch for `hash` is a GI `ShadeVerify` check not yet due.
pub(super) fn skip_check(hash: u64, frame: u64) -> bool {
    let Some(cache) = check_cache(hash) else { return false };
    let Some(hz) = check_hz() else { return false };
    if !super::light::rays() {
        return false;
    }
    static START: OnceLock<Instant> = OnceLock::new();
    static RATES: [Mutex<Rate>; 2] = [const { Mutex::new(Rate::new()) }; 2];
    let now_us = START.get_or_init(Instant::now).elapsed().as_micros() as u64;
    let period_us = 1_000_000 / u64::from(hz);
    let phase_us = if cache == 1 { period_us / 2 } else { 0 };
    let skip = !RATES[cache].lock().unwrap_or_else(|e| e.into_inner()).runs_now(frame, now_us, period_us, phase_us);
    if skip {
        static SAID: [Once; 2] = [const { Once::new() }; 2];
        SAID[cache].call_once(|| {
            tracing::info!(program = format_args!("{hash:016x}"), hz, "SMB: RTGI ShadeVerify paced cleanly (first skipped frame)");
        });
    }
    skip
}

/// Reduced schedule cell budget for `hash` at `frame`, or `None` when stock `BUDGET` applies.
pub(super) fn cells_for(hash: u64, frame: u64) -> Option<u32> {
    let _ = schedule_cache(hash)?;
    let hz = cache_hz()?;
    if !super::light::rays() {
        return None;
    }
    static START: OnceLock<Instant> = OnceLock::new();
    static PACE: Mutex<Pace> = Mutex::new(Pace::new());
    let now_us = START.get_or_init(Instant::now).elapsed().as_micros() as u64;
    let cells = PACE.lock().unwrap_or_else(|e| e.into_inner()).budget(frame, now_us, hz);
    (cells < BUDGET).then_some(cells)
}

fn budget_word_index(from: &[(u32, Source)], words: &[u32]) -> Option<usize> {
    let mut found = None;
    for &(dest, src) in from {
        let Source::Constant { slot, dword } = src else { continue };
        if dword == 0 || words.get(dest as usize).copied() != Some(BUDGET) {
            continue;
        }
        let prev_small = from.iter().any(|&(pdest, psrc)| {
            matches!(psrc, Source::Constant { slot: s, dword: d } if s == slot && d == dword - 1)
                && words.get(pdest as usize).copied().is_some_and(|v| v < 32)
        });
        if prev_small {
            if found.is_some() {
                return None;
            }
            found = Some(dest as usize);
        }
    }
    found
}

/// Replaces the verified `BUDGET` root constant in `words` with `cells`.
pub(super) fn apply_budget(hash: u64, cells: u32, from: &[(u32, Source)], words: &mut [u32]) {
    let Some(cache) = schedule_cache(hash) else { return };
    if let Some(dest) = budget_word_index(from, words)
        && let Some(to) = words.get_mut(dest)
    {
        *to = cells;
        static SAID: [Once; 2] = [const { Once::new() }; 2];
        SAID[cache].call_once(|| {
            tracing::info!(program = format_args!("{hash:016x}"), cells, dest, "SMB: RTGI schedule budget paced cleanly");
        });
    }
}
