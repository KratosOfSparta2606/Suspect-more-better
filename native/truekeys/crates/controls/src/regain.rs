//! When the mouse's raw input comes back to the game after another component of the process took it. Windows gives it to one window a process, so an
//! overlay that opens can leave the camera without a mouse for good.

/// How long the first dispute waits, and the longest one: two who both want the mouse must not take it from each other all the time.
const FIRST_MS: u64 = 1_000;
const LONGEST_MS: u64 = 8_000;
/// Kept for so long, the mouse is not disputed any more.
const KEPT_MS: u64 = 3_000;

/// Whether the mouse is taken back at all, by what `SUSPECT_NATIVE_MOUSE_RAW_THREAD` says, in both schemes: off, whoever takes it keeps it.
pub fn wanted(says: Option<&str>) -> bool {
    says.and_then(crate::vodka::flag) != Some(false)
}

#[derive(Clone, Copy, Debug)]
pub struct Regain {
    /// When it was last taken back.
    taken: Option<u64>,
    /// How long the other keeps it if it takes it again right after.
    wait: u64,
}

impl Regain {
    pub const NEW: Regain = Regain { taken: None, wait: FIRST_MS };

    /// Asked about once a second: whether to take the mouse back at `now` (milliseconds). `front`: the game is in front and wants the mouse.
    /// `ours`: it comes to the game as it is.
    pub fn due(&mut self, front: bool, ours: bool, now: u64) -> bool {
        let since = self.taken.map(|at| now.saturating_sub(at));
        if !front || (ours && since.is_some_and(|ms| ms >= KEPT_MS)) {
            *self = Self::NEW;
        }
        if !front || ours || since.is_some_and(|ms| ms < self.wait) {
            return false;
        }
        if since.is_some() {
            self.wait = (self.wait * 2).min(LONGEST_MS);
        }
        self.taken = Some(now);
        true
    }

    /// The other took it again right after: what [`due`](Self::due) said last is not news.
    pub fn disputed(&self) -> bool {
        self.wait > FIRST_MS
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_overlay_opened_again_and_again_never_keeps_the_mouse() {
        let mut regain = Regain::NEW;
        for opened in 0..20u64 {
            let at = 10_000 + opened * 5_000;
            assert!(regain.due(true, false, at), "opened {opened} times");
            assert!(!regain.disputed());
            for second in 1..5 {
                assert!(!regain.due(true, true, at + second * 1_000));
            }
        }
    }

    #[test]
    fn one_that_takes_it_right_back_is_left_alone_longer_each_time() {
        let mut regain = Regain::NEW;
        let took: Vec<u64> = (0..40u64).filter(|&second| regain.due(true, false, second * 1_000)).collect();
        assert_eq!(took, [0, 1, 3, 7, 15, 23, 31, 39]);
        assert!(regain.disputed());
        // It is done with the mouse: the next one waits for nothing.
        assert!(!regain.due(true, true, 40_000) && !regain.due(true, true, 42_000));
        assert!(!regain.disputed());
        assert!(regain.due(true, false, 43_000));
    }

    #[test]
    fn the_switch_leaves_the_mouse_to_whoever_took_it() {
        assert!([None, Some(""), Some("1"), Some("on")].into_iter().all(wanted));
        assert!(!["0", " 0 ", "off", "OFF", "false", "no"].into_iter().any(|says| wanted(Some(says))));
    }

    #[test]
    fn behind_another_window_it_is_nobodys_business() {
        let mut regain = Regain::NEW;
        assert!(regain.due(true, false, 1_000));
        assert!(!regain.due(false, false, 1_500));
        // Back in front: at once.
        assert!(regain.due(true, false, 1_600));
    }
}
