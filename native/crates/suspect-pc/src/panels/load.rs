//! What the game costs the PC: how busy its processor and its graphics card are, and the memory of both.
use std::time::{Duration, Instant};

use windows::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX2};
use windows_sys::Win32::Foundation::FILETIME;
use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes, GetSystemTimes};

use super::figures::Figures;
use crate::render;

/// Time on all processors together: with this program, with nothing, and all there was.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Spent {
    game: u64,
    idle: u64,
    all: u64,
}

impl Spent {
    fn now() -> Option<Spent> {
        let time = |t: FILETIME| u64::from(t.dwHighDateTime) << 32 | u64::from(t.dwLowDateTime);
        let mut t = [FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 }; 7];
        let [born, gone, kernel, user, idle, all_kernel, all_user] = &mut t;
        // SAFETY: plain questions about this process and the system, with room for the answers.
        let known = unsafe { GetProcessTimes(GetCurrentProcess(), born, gone, kernel, user) != 0 && GetSystemTimes(idle, all_kernel, all_user) != 0 };
        // (The kernel's time has the idle time in it.)
        known.then(|| Spent { game: time(t[2]) + time(t[3]), idle: time(t[4]), all: time(t[5]) + time(t[6]) })
    }

    /// How busy the processor was since `before`, in percent: with the game, with everything.
    fn since(self, before: Spent) -> Option<[f32; 2]> {
        let all = self.all.checked_sub(before.all).filter(|&all| all > 0)? as f32;
        let part = |n: u64| (100.0 * n as f32 / all).clamp(0.0, 100.0);
        Some([part(self.game.saturating_sub(before.game)), 100.0 - part(self.idle.saturating_sub(before.idle))])
    }
}

/// What was last asked for, and what came of it.
#[derive(Default)]
pub(super) struct Load {
    spent: Option<(Instant, Spent)>,
    processor: Option<[f32; 2]>,
}

impl Load {
    /// Shorter than this the counts of time say little.
    const OVER: Duration = Duration::from_millis(900);

    /// Puts it all into the figures.
    pub(super) fn fill(&mut self, figures: &mut Figures, now: Instant) {
        match self.spent {
            Some((since, before)) if now.saturating_duration_since(since) >= Self::OVER => {
                if let Some(spent) = Spent::now() {
                    self.processor = spent.since(before);
                    self.spent = Some((now, spent));
                }
            }
            None => self.spent = Spent::now().map(|spent| (now, spent)),
            _ => {}
        }
        figures.processor = self.processor;
        figures.memory = memory();
        figures.card = render::card_busy();
        figures.card_memory = render::card_memory_used();
        figures.card_later = render::figures::kept().later;
        figures.waiting = render::pipelines_waiting();
    }
}

/// The game's memory: what is its alone and in the PC's memory now (its private working set), and all it was promised, there or in the page file
/// (its commit charge).
pub(super) fn own_memory() -> Option<[u64; 2]> {
    let mut game = PROCESS_MEMORY_COUNTERS_EX2::default();
    // (A Windows before the autumn of 2023 does not know the larger structure, or leaves its new fields empty: the whole working set, then.)
    [size_of::<PROCESS_MEMORY_COUNTERS_EX2>(), size_of::<PROCESS_MEMORY_COUNTERS>()].into_iter().find_map(|size| {
        game.cb = size as u32;
        // SAFETY: a question about this process; the structure is at least as large as is said.
        let known = unsafe { K32GetProcessMemoryInfo(windows::Win32::Foundation::HANDLE(GetCurrentProcess()), (&raw mut game).cast::<PROCESS_MEMORY_COUNTERS>(), game.cb) };
        let there = if game.PrivateWorkingSetSize > 0 { game.PrivateWorkingSetSize } else { game.WorkingSetSize };
        known.as_bool().then_some([there as u64, game.PagefileUsage as u64])
    })
}

/// What of the game's is in the PC's memory, and what is free there.
fn memory() -> Option<[u64; 2]> {
    let [game, _] = own_memory()?;
    // SAFETY: a question about the system; the structure says how large it is.
    unsafe {
        let mut all: MEMORYSTATUSEX = std::mem::zeroed();
        all.dwLength = size_of::<MEMORYSTATUSEX>() as u32;
        (GlobalMemoryStatusEx(&mut all) != 0).then_some([game, all.ullAvailPhys])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_processor_is_busy_with_what_is_not_idle() {
        let before = Spent { game: 100, idle: 1000, all: 5000 };
        let now = Spent { game: 1100, idle: 3500, all: 10_000 };
        assert_eq!(now.since(before), Some([20.0, 50.0]));
        assert_eq!(before.since(before), None);
        // (Idle time is counted by itself, and may be a little more than all.)
        assert_eq!(Spent { game: 100, idle: 7000, all: 10_000 }.since(before), Some([0.0, 0.0]));
    }

    #[test]
    fn this_program_has_memory_and_takes_time() {
        let [game, free] = memory().unwrap();
        assert!(game > 1 << 20 && free > 1 << 20, "{game} {free}");
        // What is in the PC's memory grows with what is written to, and what is promised without that.
        let before = own_memory().unwrap();
        let mut more = Vec::<u8>::with_capacity(64 << 20);
        let promised = own_memory().unwrap();
        more.resize(64 << 20, 1);
        let [there, all] = own_memory().unwrap();
        assert!(promised[1] >= before[1] + (48 << 20) && there >= promised[0] + (48 << 20) && all >= 64 << 20, "{before:?} {promised:?} {:?}", [there, all]);
        drop(std::hint::black_box(more));
        let (mut load, mut figures, t) = (Load::default(), Figures::default(), Instant::now());
        load.fill(&mut figures, t);
        assert_eq!(figures.processor, None);
        let before = Spent::now().unwrap();
        while Spent::now().unwrap() == before {
            std::hint::spin_loop();
        }
        load.fill(&mut figures, t + Duration::from_secs(1));
        let [game, all] = figures.processor.unwrap();
        assert!((0.0..=100.0).contains(&game) && (0.0..=100.0).contains(&all), "{game} {all}");
    }
}
