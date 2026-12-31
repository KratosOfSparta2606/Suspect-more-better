// SPDX-License-Identifier: GPL-3.0-or-later
//! Automatic WDDM eviction guard: kept file textures immediately give way as soon as Windows
//! demotes any GPU memory out of VRAM (`strayed`).
//!
//! Ported from Xiaohu Native (`larpxiaohu/xiaohu-launcher`, GPL-3.0-or-later).
//! Enabled by default in SMB (`SMB_KEPT_GIVE_WAY=0` disables).
use std::sync::{Mutex, OnceLock, PoisonError};
use std::time::Instant;

use super::strayed::{self, WORTH_A_WORD};

const MIB: u64 = 1 << 20;
const EASE: u64 = 512 * MIB;
const STEP: u64 = 256 * MIB;
const AGAIN: u64 = 10_000;
const MOST: u64 = 3072 * MIB;
const HELD: u64 = 500;

fn gives_way() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        !std::env::var("SMB_KEPT_GIVE_WAY")
            .ok()
            .is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "off" | "false" | "no"))
    })
}

#[derive(Clone, Copy)]
pub(super) struct Card {
    pub(super) room: u64,
    pub(super) free: u64,
    pub(super) usual: u64,
    pub(super) kept: u64,
}

impl Card {
    fn most(&self) -> u64 {
        MOST.min(self.room / 4)
    }
}

#[derive(Debug, Default)]
struct Eased {
    more: u64,
    raised: u64,
    stood: u64,
    over: Option<u64>,
    under: Option<u64>,
}

impl Eased {
    fn look(&mut self, now: u64, outside: u64, world: bool, card: Card) -> bool {
        if self.more == 0 && (card.free >= card.usual + EASE || !world) {
            self.stood = self.stood.max(outside);
        }
        self.under = (outside < self.stood).then(|| self.under.unwrap_or(now));
        if self.under.is_some_and(|since| now.saturating_sub(since) >= HELD) {
            (self.stood, self.under) = (outside, None);
        }
        self.over = (outside >= self.stood + WORTH_A_WORD).then(|| self.over.unwrap_or(now));
        let Some(since) = self.over else { return false };
        let some = card.kept >= WORTH_A_WORD;
        if now.saturating_sub(since) < HELD || self.more == 0 && !some {
            return false;
        }
        if some {
            let wait = if card.free >= card.usual + self.more { 3 * AGAIN } else { AGAIN };
            if self.more == 0 {
                self.raised = now;
            } else if now.saturating_sub(self.raised) >= wait {
                (self.more, self.raised) = (self.more + STEP, now);
            }
            self.more = self.more.max(outside - self.stood + EASE).min(card.most());
        }
        true
    }
}

static EASED: Mutex<(Eased, bool)> = Mutex::new((Eased { more: 0, raised: 0, stood: 0, over: None, under: None }, false));

fn now() -> u64 {
    static BEGAN: OnceLock<Instant> = OnceLock::new();
    BEGAN.get_or_init(Instant::now).elapsed().as_millis() as u64
}

/// Extra headroom kept file textures should leave free when Windows has evicted GPU memory.
pub(super) fn left_free(card: Card, heaps: u64) -> u64 {
    if !gives_way() {
        return 0;
    }
    let outside = strayed::bytes();
    let mut eased = EASED.lock().unwrap_or_else(PoisonError::into_inner);
    let (of, was) = &mut *eased;
    let had = of.more;
    let is = of.look(now(), outside, super::frames::world_drawn(), card);
    let [out, free, more, stood] = [outside, card.free, of.more, of.stood].map(|bytes| bytes >> 20);
    if of.more != had {
        tracing::info!("SMB: Windows moved {out} MiB out of VRAM ({free} MiB free); kept textures now leave {more} MiB extra free");
    }
    if std::mem::replace(was, is) && !is {
        tracing::info!("SMB: evicted VRAM recovered ({out} MiB outside, {stood} baseline, {free} MiB free)");
    }
    let holes = heaps / 8;
    if of.more == 0 { 0 } else { of.more + holes }
}
