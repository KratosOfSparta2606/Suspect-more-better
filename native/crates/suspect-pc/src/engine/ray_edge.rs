//! Posts, parked cars and other things no longer blink in reflections while the camera sways.
//!
//! What was wrong: the engine leaves an object out of what rays see once it looks smaller than a fixed angle, and asks anew in every frame. The camera is
//! never quite still, so an object whose size is right at that angle is in one frame's reflections and not in the next one's.
//!
//! What this does: the limit gets a second, lower step for whoever is already in. The engine's own test runs first and decides; then an object it has
//! just turned away is let in again if rays saw it in the last few frames and it is only a little too small ([`Margin`]).
//!
//! Why it does no harm: an object only stays in, it is always the engine that lets it in first; one bit of the engine's is all that is changed, and it is
//! one the engine's test has set in that same call. What we remember has a fixed size and nobody waits for it ([`Recent`]). Where a list is missing
//! or an object is unknown, the engine's answer stands.
//!
//! Only with `SUSPECT_NATIVE_RAYS_HOLD=1`.
//!
//! The places and the numbers are from Tequila (see NOTICE.md).
use std::sync::atomic::{
    AtomicU32, AtomicU64, AtomicUsize,
    Ordering::{Acquire, Relaxed, Release},
};

use crate::engine::title_code::{self, Site};

// ---- What rays saw lately ----

/// For how many frames an object counts as seen.
const LASTS: u32 = 8;
/// A row is one cache line, so a look costs one line at most. 2,048 rows of 8 have room for the 7,000 objects or so
/// that a frame has at the very most. Where a row is full the oldest of it is forgotten, and the engine decides. It is 128 KiB, once.
const ROWS: usize = 2048;

#[repr(align(64))]
struct Row([AtomicU64; 8]);

/// The objects rays saw lately, each with the frame it was last seen in.
///
/// The upper half of a slot is a fingerprint of the object, the lower half the whole number of the frame. An empty slot is 0: seen in frame 0, which makes
/// it the oldest of its row. There are no locks: of two threads that write to one slot the later one wins, and the other's object is not remembered, which
/// leaves it to the engine. Should two objects ever share row and fingerprint, one that is a little too small stays without having been in.
struct Recent([Row; ROWS]);

impl Recent {
    const fn new() -> Self {
        Self([const { Row([const { AtomicU64::new(0) }; 8]) }; ROWS])
    }

    /// Where `key` belongs, and its fingerprint. Objects lie at even steps in memory, so the bits are mixed first, with the end of SplitMix64.
    fn locate(&self, key: u64) -> (&[AtomicU64; 8], u32) {
        let a = (key ^ (key >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        let b = (a ^ (a >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        let mixed = b ^ (b >> 31);
        (&self.0[mixed as usize % ROWS].0, (mixed >> 32) as u32)
    }

    fn remember(&self, key: u64, now: u32) {
        let (row, print) = self.locate(key);
        let mut slot = &row[0];
        let mut longest = 0;
        for other in row {
            let word = other.load(Relaxed);
            if (word >> 32) as u32 == print {
                slot = other;
                break;
            }
            // (Another thread may be a frame ahead: what it wrote is the newest, not the oldest.)
            let since = (now.wrapping_sub(word as u32) as i32).max(0) as u32;
            if since > longest {
                (slot, longest) = (other, since);
            }
        }
        slot.store(u64::from(print) << 32 | u64::from(now), Relaxed);
    }

    fn forget(&self, key: u64) {
        let (row, print) = self.locate(key);
        for slot in row {
            if (slot.load(Relaxed) >> 32) as u32 == print {
                slot.store(0, Relaxed);
            }
        }
    }

    fn seen_lately(&self, key: u64, now: u32) -> bool {
        let (row, print) = self.locate(key);
        row.iter()
            .map(|slot| slot.load(Relaxed))
            .any(|word| (word >> 32) as u32 == print && now.wrapping_sub(word as u32) <= LASTS)
    }
}

// ---- The decision ----

/// The classes the engine has an angle for, and the first one's bit in an object's word.
const CLASSES: usize = 15;
const FIRST_CLASS: u32 = 12;
const PERSON: usize = 1;
const VEHICLE: usize = 4;

/// The highest of an object's classes is the one that counts.
fn class_of(word: u32) -> Option<usize> {
    let classes = word >> FIRST_CLASS & ((1 << CLASSES) - 1);
    classes.checked_ilog2().map(|n| n as usize)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Verdict {
    /// Not our business: large enough or small enough for the engine to be right.
    Leave,
    /// May stay if it is in.
    Close,
    /// Too small even for that.
    Below,
}

/// By how much an object may fall short, in shares of the size the engine asks for.
struct Margin {
    /// The lower step.
    keep: f32,
    /// Outside of these nobody looks the object up. Nearly all that stands still is outside, which saves the time; what moves crosses them too fast.
    follow: Option<(f32, f32)>,
}

impl Margin {
    const fn of(class: usize) -> Margin {
        match class {
            PERSON | VEHICLE => Margin {
                keep: 0.85,
                follow: None,
            },
            _ => Margin {
                keep: 0.92,
                follow: Some((0.736, 1.15)),
            },
        }
    }

    /// `asked`: the radius the engine wants to see at the object's distance.
    fn judge(&self, radius: f32, asked: f32) -> Verdict {
        let sound = radius > 0.0 && asked >= 0.0;
        let far_off = |(low, high): (f32, f32)| radius < asked * low || radius > asked * high;
        if !sound || self.follow.is_some_and(far_off) {
            Verdict::Leave
        } else if radius >= asked * self.keep {
            Verdict::Close
        } else {
            Verdict::Below
        }
    }
}

// ---- What the engine has in its memory ----

/// The engine's test of sizes: a phase, a lot of objects, their distances, and how many fours of them.
const TEST: usize = 0x55A_B4F0;
type Test = extern "system" fn(usize, usize, *const f32, i32);
/// Its two calls: with distances from the camera, and with those through the openings of an interior.
const FROM_CAMERA: (usize, [u8; 5]) = (0xA_8AE7, [0xE8, 0x04, 0x2A, 0x50, 0x05]);
const BY_OPENINGS: (usize, [u8; 5]) = (0xA_8B7C, [0xE8, 0x6F, 0x29, 0x50, 0x05]);
/// The number of the frame.
const FRAME: usize = 0x77A_E494;

/// The stack frame of the walk that makes the calls. The lot it tests is a packed copy of what `WALK_SOURCE` points to.
const WALK_SOURCE: usize = 0x78;
const WALK_TASK: usize = 0xA8;
const WALK_PHASE: usize = 0x1330;
/// A phase: flags, of which one says that it is for rays; which bit of the masks is its own; the smallest angle of each class, in degrees.
const PHASE_FLAGS: usize = 0x70D;
const IS_FOR_RAYS: u8 = 0x10;
const PHASE_BIT: usize = 0x718;
const PHASE_ANGLES: usize = 0x7A0;
/// A lot: pointers to one list each. A mask has a bit for every phase that leaves the object out; a spot is the object's index in the source, by which
/// distances and numbers go; the numbers count from the task's first object, and only the source has them.
const LOT_CLASSES: usize = 0x28;
const LOT_RADII: usize = 0x68;
const LOT_MASKS: usize = 0xB0;
const LOT_NUMBERS: usize = 0xB8;
const LOT_SPOTS: usize = 0xC0;
/// A task: some objects in a row of a store.
const TASK_STORE: usize = 0x1E0;
const TASK_COUNT: usize = 0x1E8;
const TASK_FIRST: usize = 0x1EC;
/// A store: either a plain list of pointers to objects, or records that begin with one.
const STORE_IS_LIST: usize = 0x28;
const STORE_LIST: usize = 0x50;
const STORE_RECORDS: usize = 0x08;
const RECORD: usize = 0x50;

/// The code all of the above was read from. If one byte of it is another, nothing is changed.
#[rustfmt::skip]
const SITES: [&Site; 31] = [
    // The two calls, and the test they go to.
    &Site { at: FROM_CAMERA.0, bytes: &FROM_CAMERA.1 },
    &Site { at: BY_OPENINGS.0, bytes: &BY_OPENINGS.1 },
    &Site { at: TEST, bytes: &[0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x81, 0xEC, 0x78, 0x01, 0x00, 0x00] },
    // In the test: the bit, the masks, the classes; the angle, the radius and the distance.
    &Site { at: 0x55A_B5BF, bytes: &[0x8A, 0x80, 0x18, 0x07, 0x00, 0x00] },
    &Site { at: 0x55A_B600, bytes: &[0x48, 0x8B, 0x87, 0xB0, 0x00, 0x00, 0x00] },
    &Site { at: 0x55A_B61F, bytes: &[0x4C, 0x8B, 0x47, 0x28] },
    &Site { at: 0x55A_B73B, bytes: &[
        0xC5, 0x7A, 0x10, 0xA4, 0x8A, 0xA0, 0x07, 0x00, 0x00, 0x48, 0x8B, 0x4F, 0x68, 0x48, 0x8B, 0x97, 0xC0, 0x00, 0x00, 0x00, 0xC5, 0xFA,
        0x10, 0x34, 0x81, 0x48, 0x8B, 0x44, 0x24, 0x48, 0x48, 0x8B, 0x4C, 0x24, 0x38, 0x8B, 0x04, 0x82, 0xC5, 0xFA, 0x10, 0x0C, 0x81,
    ] },
    // Where the lots are filled.
    &Site { at: 0x9_75F9, bytes: &[0x49, 0x8B, 0x74, 0x24, 0x68] },
    &Site { at: 0x9_76B0, bytes: &[0x49, 0x8B, 0xBC, 0x24, 0xC0, 0x00, 0x00, 0x00] },
    &Site { at: 0xA_5DD8, bytes: &[0x4D, 0x8B, 0x85, 0x90, 0x00, 0x00, 0x00] },
    // The walk's frame: the task, the source, and the phase twice.
    &Site { at: 0x9_6FE9, bytes: &[0x48, 0x89, 0x8C, 0x24, 0xA8, 0x00, 0x00, 0x00] },
    &Site { at: 0x9_6FF4, bytes: &[0x4C, 0x89, 0x6C, 0x24, 0x78] },
    &Site { at: 0xA_8AD1, bytes: &[0x48, 0x8B, 0x8C, 0x24, 0x30, 0x13, 0x00, 0x00] },
    &Site { at: 0xA_8B1F, bytes: &[0x48, 0x8B, 0xBC, 0x24, 0x30, 0x13, 0x00, 0x00] },
    // From the task to the objects, in both kinds of store.
    &Site { at: 0x4F2_B9BE, bytes: &[0x44, 0x8B, 0x87, 0xE8, 0x01, 0x00, 0x00] },
    &Site { at: 0x4F2_C0D5, bytes: &[0x4C, 0x8B, 0x87, 0xE0, 0x01, 0x00, 0x00] },
    &Site { at: 0x4F2_C834, bytes: &[0xF6, 0x41, 0x28, 0x01] },
    &Site { at: 0x4F2_C83A, bytes: &[0x44, 0x8B, 0x87, 0xEC, 0x01, 0x00, 0x00] },
    &Site { at: 0x4F2_C849, bytes: &[0x48, 0x83, 0xC1, 0x50] },
    &Site { at: 0x4F2_C885, bytes: &[0x8B, 0x87, 0xEC, 0x01, 0x00, 0x00] },
    &Site { at: 0x4F2_C896, bytes: &[0x48, 0x8D, 0x04, 0x80, 0x48, 0xC1, 0xE0, 0x04, 0x48, 0x03, 0x41, 0x08] },
    &Site { at: 0x4F2_E340, bytes: &[0x89, 0xD0, 0x48, 0x8B, 0x04, 0xC1, 0xC3] },
    &Site { at: 0x4F2_EA40, bytes: &[0x89, 0xD0, 0x48, 0x8D, 0x04, 0x80, 0x48, 0xC1, 0xE0, 0x04, 0x48, 0x8B, 0x04, 0x01, 0xC3] },
    // The source's numbers.
    &Site { at: 0x4F2_DCBD, bytes: &[0x49, 0x8B, 0x86, 0xB8, 0x00, 0x00, 0x00] },
    &Site { at: 0x4F2_E67A, bytes: &[0x48, 0x8B, 0x83, 0xB8, 0x00, 0x00, 0x00] },
    // One more frame.
    &Site { at: 0x267_86C9, bytes: &[0xFF, 0x05, 0xC5, 0x5D, 0x13, 0x05] },
    // How the phase for rays gets its flag and its angles.
    &Site { at: 0xB4_A348, bytes: &[0x66, 0xC7, 0x81, 0x9A, 0x00, 0x00, 0x00, 0x01, 0x00] },
    &Site { at: 0xF3_DF05, bytes: &[0x66, 0xC7, 0x86, 0x9A, 0x00, 0x00, 0x00, 0x04, 0x00] },
    &Site { at: 0xA1_EEB5, bytes: &[0x80, 0x8E, 0x0D, 0x07, 0x00, 0x00, 0x10] },
    &Site { at: 0xA1_EF43, bytes: &[0xC5, 0xFA, 0x10, 0x57, 0x10, 0xC5, 0xEA, 0x59, 0x15, 0xF0, 0x9F, 0x12, 0x0A] },
    &Site { at: 0xA1_EF5D, bytes: &[0xC5, 0xFA, 0x11, 0x96, 0xB0, 0x07, 0x00, 0x00] },
];

/// An address of the engine's that is not 0.
#[derive(Clone, Copy)]
struct At(usize);

impl At {
    fn new(address: usize) -> Option<At> {
        (address != 0).then_some(At(address))
    }

    /// # Safety
    /// A `T` is `offset` bytes from here.
    unsafe fn get<T: Copy>(self, offset: usize) -> T {
        // SAFETY: by contract.
        unsafe { ((self.0 + offset) as *const T).read_unaligned() }
    }

    /// # Safety
    /// A list of `T` with more than `n` entries begins here.
    unsafe fn nth<T: Copy>(self, n: usize) -> T {
        // SAFETY: by contract.
        unsafe { self.get(n * size_of::<T>()) }
    }

    /// # Safety
    /// A pointer is `offset` bytes from here.
    unsafe fn follow(self, offset: usize) -> Option<At> {
        // SAFETY: by contract.
        At::new(unsafe { self.get(offset) })
    }
}

/// The lists that belong to one call of the test.
struct Lot {
    classes: At,
    radii: At,
    masks: At,
    spots: At,
    distances: At,
    numbers: At,
    /// The task's first object, the bytes from one to the next, and how many there are.
    objects: At,
    step: usize,
    count: u32,
}

impl Lot {
    /// Nothing if any of the lists is missing.
    ///
    /// # Safety
    /// `walk` is the stack frame of the engine's walk, which has just called the test with `lot` and `distances`.
    unsafe fn gather(walk: At, lot: usize, distances: *const f32) -> Option<Lot> {
        // SAFETY: by contract; no pointer is followed that is 0.
        unsafe {
            let lot = At::new(lot)?;
            let task = walk.follow(WALK_TASK)?;
            let store = task.follow(TASK_STORE)?;
            let (list, step) = match store.get::<u8>(STORE_IS_LIST) & 1 {
                0 => (STORE_RECORDS, RECORD),
                _ => (STORE_LIST, size_of::<usize>()),
            };
            let first = task.get::<u32>(TASK_FIRST) as usize;
            Some(Lot {
                classes: lot.follow(LOT_CLASSES)?,
                radii: lot.follow(LOT_RADII)?,
                masks: lot.follow(LOT_MASKS)?,
                spots: lot.follow(LOT_SPOTS)?,
                distances: At::new(distances as usize)?,
                numbers: walk.follow(WALK_SOURCE)?.follow(LOT_NUMBERS)?,
                objects: At(store.follow(list)?.0 + first * step),
                step,
                count: task.get(TASK_COUNT),
            })
        }
    }

    /// The address of the object at `spot`. It is never read from: it only tells objects apart.
    ///
    /// # Safety
    /// `spot` is below the count.
    unsafe fn object(&self, spot: usize) -> Option<At> {
        // SAFETY: by contract, and the number is below the count too.
        unsafe {
            let number: u32 = self.numbers.nth(spot);
            if number >= self.count {
                return None;
            }
            self.objects.follow(number as usize * self.step)
        }
    }
}

// ---- One call of the test ----

/// How many objects of one call can be close to their limit. The engine alone decides about any more.
const MOST_CLOSE: usize = 128;

struct Pass<'a> {
    recent: &'a Recent,
    now: u32,
    phase: At,
    by_openings: bool,
}

impl Pass<'_> {
    /// How large a radius the phase asks for at one metre. What is no angle gives no number, and no number is left to the engine.
    ///
    /// # Safety
    /// The phase is the engine's, and `class` is below [`CLASSES`].
    unsafe fn asked_at_one_metre(&self, class: usize) -> f32 {
        // SAFETY: by contract.
        let degrees: f32 = unsafe { self.phase.get(PHASE_ANGLES + class * size_of::<f32>()) };
        if degrees > 0.0 && degrees < 90.0 {
            degrees.to_radians().tan()
        } else {
            f32::NAN
        }
    }

    /// Runs the engine's test, `engine`, and lets those in again that may stay. Says how many.
    ///
    /// # Safety
    /// The phase is the engine's, and the lot has `entries` entries that this thread alone works on.
    unsafe fn run(&self, lot: &Lot, entries: usize, engine: impl FnOnce()) -> u64 {
        // SAFETY: by contract.
        let bit = unsafe { self.phase.get::<u8>(PHASE_BIT) } & 63;
        let out = 1u64 << bit;
        let mut asked = [None; CLASSES];
        // An entry and its key in what we remember.
        let mut close = [(0usize, 0u64); MOST_CLOSE];
        let mut found = 0;
        for entry in 0..entries {
            // SAFETY: by contract; a spot is compared before it is used.
            unsafe {
                // (Somebody else has left it out, or it only fills up the last four.)
                if lot.masks.nth::<u64>(entry) & out != 0 {
                    continue;
                }
                let spot: u32 = lot.spots.nth(entry);
                let Some(class) = class_of(lot.classes.nth(entry)).filter(|_| spot < lot.count)
                else {
                    continue;
                };
                let spot = spot as usize;
                let at_one_metre =
                    *asked[class].get_or_insert_with(|| self.asked_at_one_metre(class));
                let distance: f32 = lot.distances.nth(spot);
                let verdict =
                    Margin::of(class).judge(lot.radii.nth(entry), distance * at_one_metre);
                if verdict == Verdict::Leave {
                    continue;
                }
                let Some(object) = lot.object(spot) else {
                    continue;
                };
                // Each phase and each of the two calls has its own answer. (Addresses end below bit 47.)
                let key =
                    object.0 as u64 ^ u64::from(bit) << 48 ^ u64::from(self.by_openings) << 56;
                if verdict == Verdict::Below {
                    self.recent.forget(key);
                } else if found < MOST_CLOSE {
                    close[found] = (entry, key);
                    found += 1;
                }
            }
        }
        engine();
        let mut kept = 0;
        for &(entry, key) in &close[..found] {
            let mask = (lot.masks.0 as *mut u64).wrapping_add(entry);
            // SAFETY: the mask of one of the entries above.
            unsafe {
                let after = mask.read_unaligned();
                if after & out != 0 {
                    if !self.recent.seen_lately(key, self.now) {
                        continue;
                    }
                    mask.write_unaligned(after & !out);
                    kept += 1;
                }
            }
            self.recent.remember(key, self.now);
        }
        kept
    }
}

// ---- In the engine ----

/// Where the game is mapped; 0 until a call comes to us.
static GAME: AtomicUsize = AtomicUsize::new(0);
static RECENT: Recent = Recent::new();
/// For the log: objects let in again, calls for rays, and calls without one of the lists.
static KEPT: AtomicU64 = AtomicU64::new(0);
static CALLS: AtomicU64 = AtomicU64::new(0);
static BLIND: AtomicU64 = AtomicU64::new(0);

/// Stands where the engine's test is called. [`enter`] gives it the walk's stack frame in place of the phase, which that frame has too.
unsafe extern "system" fn sizes<const BY_OPENINGS: bool>(
    walk: usize,
    lot: usize,
    distances: *const f32,
    fours: i32,
) {
    let game = GAME.load(Acquire);
    // SAFETY: the engine's function and the frame's number in the game whose code was compared, and the stack frame of the walk that waits for us.
    unsafe {
        let walk = At(walk);
        let phase: usize = walk.get(WALK_PHASE);
        let engine =
            || std::mem::transmute::<usize, Test>(game + TEST)(phase, lot, distances, fours);
        let for_rays = |phase: &At| phase.get::<u8>(PHASE_FLAGS) & IS_FOR_RAYS != 0;
        let Some(phase) = At::new(phase).filter(|phase| fours > 0 && for_rays(phase)) else {
            return engine();
        };
        CALLS.fetch_add(1, Relaxed);
        let Some(lot) = Lot::gather(walk, lot, distances) else {
            BLIND.fetch_add(1, Relaxed);
            return engine();
        };
        let pass = Pass {
            recent: &RECENT,
            now: (*((game + FRAME) as *const AtomicU32)).load(Relaxed),
            phase,
            by_openings: BY_OPENINGS,
        };
        let kept = pass.run(&lot, fours as usize * 4, engine);
        if kept != 0 {
            KEPT.fetch_add(kept, Relaxed);
        }
    }
}

/// The calls lead here. Above the return address the walk's stack frame begins.
#[unsafe(naked)]
extern "C" fn enter<const BY_OPENINGS: bool>() {
    core::arch::naked_asm!("lea rcx, [rsp + 8]", "jmp {}", sym sizes::<BY_OPENINGS>)
}

/// What the log says about it from time to time.
pub(crate) fn line() -> Option<String> {
    if GAME.load(Relaxed) == 0 {
        return None;
    }
    let [kept, calls, blind] = [&KEPT, &CALLS, &BLIND].map(|n| n.load(Relaxed));
    Some(format!(
        "rays: {kept} times something at the edge of its size was kept, in {calls} lots; {blind} lots lacked a list"
    ))
}

/// # Safety
/// `base` is the mapped program of the build, of which nothing runs yet.
unsafe fn place(base: usize) -> Result<(), String> {
    // SAFETY: by contract; what the calls lead to takes what the engine's test takes, and runs it.
    let lead = |(at, was): (usize, [u8; 5]), to: extern "C" fn()| unsafe {
        suspect_loader::call_site(base + at, &was, to as *const () as usize)
            .map_err(|e| e.to_string())
    };
    // SAFETY: by contract.
    unsafe { title_code::compare(base, &SITES)? };
    lead(FROM_CAMERA, enter::<false>)?;
    GAME.store(base, Release);
    // (One without the other is of use too.)
    if let Err(why) = lead(BY_OPENINGS, enter::<true>) {
        tracing::warn!(
            "the engine: reflections of what is seen through an interior's openings can still blink: {why}"
        );
    }
    Ok(())
}

/// Call before the game runs.
pub(super) fn install(base: usize) {
    title_code::on_request(
        "SUSPECT_NATIVE_RAYS_HOLD",
        "what is at the edge of its size stays in what rays see",
        "it can come and go in reflections",
        // SAFETY: the mapped program of the build, before any thread of the game runs.
        || unsafe { place(base) },
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::title_code::image::Image;
    use std::cell::Cell;

    const BIT: u8 = 41;
    const OUT: u64 = 1 << BIT;
    /// Some other phase's bit, which has to stay.
    const FOREIGN: u64 = 1 << 3;
    const LAMP: usize = 2;
    const LAMP_RADIUS: f32 = 0.5;
    const LAMP_ANGLE: f32 = 2.0;
    const CAR_RADIUS: f32 = 2.0;
    const CAR_ANGLE: f32 = 2.5;

    /// A structure of the engine's, with only what is put into it.
    struct Block(Box<[Cell<u64>]>);

    impl Block {
        fn new(size: usize) -> Block {
            Block(vec![Cell::new(0); size.div_ceil(8)].into())
        }

        fn address(&self) -> usize {
            self.0.as_ptr() as usize
        }

        fn put<T: Copy>(&self, offset: usize, value: T) {
            assert!(offset + size_of::<T>() <= self.0.len() * 8);
            // SAFETY: inside the cells.
            unsafe { ((self.address() + offset) as *mut T).write_unaligned(value) };
        }

        fn list<T: Copy>(values: &[T]) -> Block {
            let block = Block::new(size_of_val(values));
            for (n, &value) in values.iter().enumerate() {
                block.put(n * size_of::<T>(), value);
            }
            block
        }

        fn get<T: Copy>(&self, offset: usize) -> T {
            assert!(offset + size_of::<T>() <= self.0.len() * 8);
            // SAFETY: inside the cells.
            unsafe { At(self.address()).get(offset) }
        }
    }

    thread_local!(static RUNS: Cell<u32> = const { Cell::new(0) });

    /// Does what the engine's test does with these lists.
    extern "system" fn engines_test(phase: usize, lot: usize, distances: *const f32, fours: i32) {
        RUNS.set(RUNS.get() + 1);
        // SAFETY: the blocks of the test below.
        unsafe {
            let (phase, lot) = (At(phase), At(lot));
            let lists = [LOT_CLASSES, LOT_RADII, LOT_MASKS, LOT_SPOTS].map(|at| lot.follow(at));
            let [Some(classes), Some(radii), Some(masks), Some(spots)] = lists else {
                return;
            };
            for n in 0..fours as usize * 4 {
                let distance = *distances.add(spots.nth::<u32>(n) as usize);
                let looks = (radii.nth::<f32>(n) / distance).atan().to_degrees();
                let class = class_of(classes.nth(n)).unwrap();
                if looks < phase.get::<f32>(PHASE_ANGLES + 4 * class) {
                    let mask = (masks.0 as *mut u64).add(n);
                    *mask |= 1 << phase.get::<u8>(PHASE_BIT);
                }
            }
        }
    }

    /// Goes to `to` with a stack that is the walk's when the code there has taken 28h bytes of it: the source, the task and the phase are where the walk
    /// has them.
    #[unsafe(naked)]
    unsafe extern "system" fn walk_to(
        source_task_phase_to: &[usize; 4],
        lot: usize,
        distances: *const f32,
        fours: i32,
    ) {
        core::arch::naked_asm!(
            "sub rsp, 0xC00",
            "test [rsp], eax",
            "sub rsp, 0x718",
            "mov rax, [rcx]",
            "mov [rsp + {source}], rax",
            "mov rax, [rcx + 8]",
            "mov [rsp + {task}], rax",
            "mov rax, [rcx + 16]",
            "mov [rsp + {phase}], rax",
            "mov rax, [rcx + 24]",
            "call rax",
            "add rsp, 0x1318",
            "ret",
            source = const WALK_SOURCE - 0x30,
            task = const WALK_TASK - 0x30,
            phase = const WALK_PHASE - 0x30,
        )
    }

    /// A street with a lamp, a car, a second lamp that is left out for another reason, and an entry that only fills up the four.
    struct Street {
        image: Image,
        frame: u32,
        phase: Block,
        lot: Block,
        source: Block,
        task: Block,
        store: Block,
        masks: Block,
        distances: Block,
        _lists: [Block; 6],
    }

    impl Street {
        fn new(first_frame: u32) -> Street {
            let image = Image::new(&SITES);
            image.write(FRAME, &[0; 4]);
            // SAFETY: the test's own image.
            unsafe { place(image.base) }.unwrap();
            // mov rax, engines_test; jmp rax
            let to = (engines_test as *const () as usize).to_le_bytes();
            image.write(TEST, &[&[0x48, 0xB8][..], &to, &[0xFF, 0xE0]].concat());
            for (call, _) in [FROM_CAMERA, BY_OPENINGS] {
                // sub rsp, 28h; (the call); add rsp, 28h; ret
                image.write(call - 4, &[0x48, 0x83, 0xEC, 0x28]);
                image.write(call + 5, &[0x48, 0x83, 0xC4, 0x28, 0xC3]);
            }
            // (Bits below the classes, and a lower class, do not count.)
            let lamp = 1u32 << (12 + LAMP) | 0x7FF;
            let car = 1u32 << (12 + VEHICLE) | 1 << (12 + PERSON);
            let classes = Block::list(&[lamp, car, lamp, lamp]);
            let radii = Block::list(&[LAMP_RADIUS, CAR_RADIUS, LAMP_RADIUS, LAMP_RADIUS]);
            let spots = Block::list(&[1u32, 3, 0, 2]);
            let numbers = Block::list(&[0u32, 2, 1, 3]);
            // (The task begins at the third object.)
            let objects = [0x10, 0x20, 0x30, 0x40, 0x50, 0x60].map(|n| 0x7FF6_5000_0000usize + n);
            let list = Block::list(&objects);
            let records = Block::list(&objects.map(|object| {
                let mut record = [0usize; RECORD / 8];
                record[0] = object;
                record
            }));
            let street = Street {
                image,
                frame: first_frame,
                phase: Block::new(0x800),
                lot: Block::new(0x100),
                source: Block::new(0x100),
                task: Block::new(0x200),
                store: Block::new(0x80),
                masks: Block::new(32),
                distances: Block::new(16),
                _lists: [classes, radii, spots, numbers, list, records],
            };
            let [classes, radii, spots, numbers, list, records] =
                street._lists.each_ref().map(Block::address);
            street.phase.put(PHASE_FLAGS, IS_FOR_RAYS);
            street.phase.put(PHASE_BIT, BIT);
            street.phase.put(PHASE_ANGLES + 4 * LAMP, LAMP_ANGLE);
            street.phase.put(PHASE_ANGLES + 4 * VEHICLE, CAR_ANGLE);
            street.lot.put(LOT_CLASSES, classes);
            street.lot.put(LOT_RADII, radii);
            street.lot.put(LOT_SPOTS, spots);
            street.lot.put(LOT_MASKS, street.masks.address());
            street.source.put(LOT_NUMBERS, numbers);
            street.task.put(TASK_STORE, street.store.address());
            street.task.put(TASK_COUNT, 4u32);
            street.task.put(TASK_FIRST, 2u32);
            street.store.put(STORE_IS_LIST, 1u8);
            street.store.put(STORE_LIST, list);
            street.store.put(STORE_RECORDS, records);
            street
        }

        /// The next frame, with the lamp and the car at such shares of the size the engine asks for. Whether rays see them.
        fn next(&mut self, call: (usize, [u8; 5]), lamp: f32, car: f32) -> (bool, bool) {
            self.frame = self.frame.wrapping_add(1);
            self.image.write(FRAME, &self.frame.to_le_bytes());
            let lamp = LAMP_RADIUS / LAMP_ANGLE.to_radians().tan() / lamp;
            let car = CAR_RADIUS / CAR_ANGLE.to_radians().tan() / car;
            for (n, distance) in [lamp, lamp, lamp, car].into_iter().enumerate() {
                self.distances.put(4 * n, distance);
            }
            for (n, mask) in [FOREIGN, FOREIGN, FOREIGN | OUT, FOREIGN | OUT]
                .into_iter()
                .enumerate()
            {
                self.masks.put(8 * n, mask);
            }
            let runs = RUNS.get();
            let to = [
                self.source.address(),
                self.task.address(),
                self.phase.address(),
                self.image.base + call.0 - 4,
            ];
            // SAFETY: the code written in `new`, which reads the blocks of this street.
            unsafe { walk_to(&to, self.lot.address(), self.distances.address() as _, 1) };
            assert_eq!(RUNS.get(), runs + 1, "the engine's test runs once");
            let seen = [0, 1, 2, 3].map(|n| {
                let mask: u64 = self.masks.get(8 * n);
                assert_eq!(mask & !OUT, FOREIGN);
                mask & OUT == 0
            });
            assert_eq!(seen[2..], [false; 2], "left out for another reason");
            (seen[0], seen[1])
        }
    }

    impl Drop for Street {
        fn drop(&mut self) {
            GAME.store(0, Relaxed);
        }
    }

    /// From the engine's calls to its masks. (All in one test: the game's address, the memory and the counts are there once.)
    #[test]
    fn who_is_in_stays_in_while_the_camera_sways() {
        let mut street = Street::new(u32::MAX - 6);
        // Being close to the limit is not enough to come in.
        assert_eq!(street.next(FROM_CAMERA, 0.99, 0.99), (false, false));
        assert_eq!(street.next(FROM_CAMERA, 1.01, 1.01), (true, true));
        assert_eq!(KEPT.load(Relaxed), 0);
        // To and fro, over the end of the frame's number.
        for _ in 0..12 {
            assert_eq!(street.next(FROM_CAMERA, 0.97, 0.97), (true, true));
            assert_eq!(street.next(FROM_CAMERA, 1.02, 1.02), (true, true));
        }
        assert_eq!(KEPT.load(Relaxed), 24);
        // Records in place of the list: the same objects.
        street.store.put(STORE_IS_LIST, 0u8);
        assert_eq!(street.next(FROM_CAMERA, 0.93, 0.86), (true, true));
        // The other call has seen none of them yet.
        assert_eq!(street.next(BY_OPENINGS, 0.93, 0.86), (false, false));
        assert_eq!(street.next(BY_OPENINGS, 1.01, 0.86), (true, false));
        assert_eq!(street.next(BY_OPENINGS, 0.93, 0.86), (true, false));
        assert_eq!(KEPT.load(Relaxed), 27);
        // Past its margin each goes, and has to be as large as ever to come back.
        assert_eq!(street.next(FROM_CAMERA, 0.91, 0.86), (false, true));
        assert_eq!(street.next(FROM_CAMERA, 0.99, 0.84), (false, false));
        assert_eq!(street.next(FROM_CAMERA, 0.99, 0.99), (false, false));
        assert_eq!(street.next(FROM_CAMERA, 1.01, 1.01), (true, true));
        assert_eq!(KEPT.load(Relaxed), 28);

        // Without any one of the lists the engine is on its own.
        assert_eq!(BLIND.load(Relaxed), 0);
        let pointers = [
            (&street.lot, LOT_CLASSES),
            (&street.lot, LOT_RADII),
            (&street.lot, LOT_MASKS),
            (&street.lot, LOT_SPOTS),
            (&street.source, LOT_NUMBERS),
            (&street.task, TASK_STORE),
            (&street.store, STORE_RECORDS),
        ]
        .map(|(block, at)| (block.address(), at));
        for (block, at) in pointers {
            let pointer = (block + at) as *mut usize;
            // SAFETY: in the street's blocks, which nothing else uses now.
            let was = unsafe { pointer.replace(0) };
            street.next(FROM_CAMERA, 0.99, 0.99);
            // SAFETY: as above.
            unsafe { pointer.write(was) };
        }
        assert_eq!((KEPT.load(Relaxed), BLIND.load(Relaxed)), (28, 7));
        // And so it is in a phase that is not for rays.
        let calls = CALLS.load(Relaxed);
        street.phase.put(PHASE_FLAGS, !IS_FOR_RAYS);
        assert_eq!(street.next(FROM_CAMERA, 0.99, 0.99), (false, false));
        assert_eq!(CALLS.load(Relaxed), calls);
        let line = line().unwrap();
        assert!(
            line.starts_with("rays: 28 times something at the edge of its size"),
            "{line}"
        );
    }

    #[test]
    fn only_what_is_near_its_limit_is_followed() {
        let judge = |class, radius| Margin::of(class).judge(radius, 1.0);
        for (radius, verdict) in [
            (1.16, Verdict::Leave),
            (1.14, Verdict::Close),
            (0.93, Verdict::Close),
            (0.91, Verdict::Below),
            (0.74, Verdict::Below),
            (0.73, Verdict::Leave),
            (0.0, Verdict::Leave),
            (f32::NAN, Verdict::Leave),
        ] {
            assert_eq!(judge(LAMP, radius), verdict, "{radius}");
        }
        for class in [PERSON, VEHICLE] {
            let verdicts = [9.0, 0.86, 0.84, 0.1].map(|radius| judge(class, radius));
            let [close, below] = [Verdict::Close, Verdict::Below];
            assert_eq!(verdicts, [close, close, below, below]);
        }
        assert_eq!(Margin::of(PERSON).judge(1.0, f32::NAN), Verdict::Leave);
        assert_eq!(class_of(0xF800_0FFF), None);
        assert_eq!(class_of(1 << 26 | 1 << 12), Some(14));
    }

    #[test]
    fn what_was_seen_is_known_for_eight_frames() {
        let recent = Recent::new();
        let last = u32::MAX - 2;
        recent.remember(5, last);
        assert!(recent.seen_lately(5, last.wrapping_add(8)));
        assert!(!recent.seen_lately(5, last.wrapping_add(9)));
        assert!(!recent.seen_lately(6, last));
        recent.forget(5);
        assert!(!recent.seen_lately(5, last));
    }

    #[test]
    fn a_full_frame_fits_and_new_objects_push_out_old_ones() {
        let recent = Recent::new();
        for frame in 1..=20 {
            let keys =
                (0..7_000u64).map(|n| 0x7FF6_0000_0000 + (u64::from(frame) * 7_000 + n) * 0x150);
            keys.clone().for_each(|key| recent.remember(key, frame));
            let known = keys.filter(|&key| recent.seen_lately(key, frame)).count();
            assert!(known > 6_900, "{known} in frame {frame}");
        }
    }

    #[test]
    fn other_code_is_left_as_it_is() {
        Image::new(&SITES).refuses_other_code(&SITES, place);
    }
}
