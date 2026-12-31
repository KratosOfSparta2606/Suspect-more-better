//! When a tick of the game may begin, so that what the player does is read as late as it can be and the card still never runs dry.
//!
//! NVIDIA's own sleep lets a frame's first lists arrive as the card gets through with the frame before. But this engine's lists come over some ten
//! milliseconds, and the card is faster with the first of them than the processor is with the last: it stood for a sixth of each frame in the city. Here
//! the frame begins sooner by a lead ([`Lead::lead`]) that is as long as it takes for the card to have its next lists always, but no longer than a frame may
//! take until the card is through with it ([`LIMIT`]).
//!
//! How early the lists were is known from the batches of lists on the graphics queue: when one was given to it, and when the one before was done.
//!
//! That is for frames the card alone holds back, while we make pictures between them. For all others there are more rules ([`Lead::apart`]), on trial
//! behind [`super::reflex::own`]. The card also rests where a limit of frames a second, or a present that does not come back, holds the thread that feeds it:
//! its lists were not late then, and no tick has to begin sooner for that. With a limit a tick begins as late as its frame just comes to its turn
//! ([`Lead::for_turn`]). And the lead ends at what a frame takes until the card has all of its lists ([`Lead::reach`]), as measured, and not at a number of frames:
//! with long frames that was less than the card needs, and it stood.
use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

/// The lead goes to where a frame's lists are there this much before the card wants them (milliseconds), and so many times what that varies by; by this
/// part of what is missing with each frame, and never farther than so much.
const EARLY: f64 = 0.3;
const SPREADS: f64 = 1.25;
const STEP: f64 = 0.15;
const FARTHEST: f64 = 100.0;
/// A frame may take so many times what lies between two of them, on average, from its tick's beginning until the card is through with it: the card stands
/// rather than that what the player does is seen later still. With the driver's sleep it was 1.6 to 1.8 times, more where the processor has more to do;
/// a fixed time was too short there, and too long elsewhere.
const LIMIT: f64 = 1.75;
/// The lead gives way to that slowly, by this part of what is too much on average: one long frame is no reason for the next ones to begin late.
const GIVES: f64 = 0.01;
/// When the card will be through with a frame is reckoned from those before it, and put right by this part of what it was wrong by. Whole, one long frame
/// came back as a late tick and as another long frame three frames on, again and again.
const PUT_RIGHT: f64 = 0.25;
/// Ticks begin as far apart as the card works on a frame on average, and a tick is moved from there by this part of what it would have to be: without that
/// they came 24 to 32 milliseconds apart where the driver's sleep has them come 28, and every long gap between two was a long frame.
const PULL: f64 = 0.25;
/// So many frames' time too late is a pause. (One frame's was too little: a late tick alone makes that much, and it began anew.)
const PAUSE: f64 = 4.0;
/// The thread that draws was still at the frame before if one that is built waits longer for it, in milliseconds; and lists that go to the card within that
/// time after the thread that feeds it goes on had been there before.
const AT_ONCE: f64 = 0.2;
/// With a limit of frames a second a frame comes to its turn so many milliseconds early, and so many times what the way there varies by, but no more than
/// a frame early. (Too late by a little, it is shown late and the next one soon after it; with three times that was one of forty where some ticks are long.)
const IN_HAND: f64 = 1.0;
const SURE: f64 = 5.0;
/// A frame that comes to its turn so soon after the one before had gone was ready before that, and nobody knows for how long (milliseconds).
const READY: f64 = 3.0;
/// No tick waits longer than this, whatever was expected ([`Lead::longest`]: but for frames that are longer themselves).
const MOST: Duration = Duration::from_millis(60);
/// Slept in pieces of this, for what is known of the card changes meanwhile.
const PIECE: Duration = Duration::from_millis(2);
/// What is left of a wait that is not worth sleeping for.
const NEAR: Duration = Duration::from_micros(300);

struct Batch {
    n: u64,
    sent: Instant,
    /// Until when the thread that gave it was held back last.
    held: Option<Instant>,
    /// The last one of a frame: its number.
    ends: Option<u64>,
}

/// Times in milliseconds.
struct Lead {
    batches: VecDeque<Batch>,
    /// When the card was through with the last batch, and what it worked and stood since the last frame's end.
    done: Option<Instant>,
    worked: f64,
    stood: f64,
    /// What it rested besides, while the thread that feeds it was held back.
    rested: f64,
    /// When the first lists of the frame the card works on were given to it, and how long after its tick's beginning that is on average.
    first: Option<Instant>,
    ready: f64,
    /// How long a frame takes from its tick's beginning until the card is through with it, on average.
    took: f64,
    /// What lies between two frames on the card, on average.
    each: f64,
    /// The last frame the card is through with, and when it was, as reckoned ([`PUT_RIGHT`]).
    last: Option<(u64, Instant)>,
    /// How long the card works on a frame, on average.
    work: f64,
    /// How long before the card is through with one frame the next one's tick begins.
    lead: f64,
    /// By how much this frame's lists were there before the card wanted them, at the least (below nought: it stood); that on average, and how far it is
    /// from that on average.
    early: f64,
    usual: f64,
    spread: f64,
    /// The frames on their way.
    frames: VecDeque<Frame>,
    /// When the thread that draws was through with the last one.
    ended: Option<Instant>,
    /// What holds the frames back besides the card is told apart from it. Without that nothing below is ever filled in.
    apart: bool,
    /// Until when a limit of frames a second or a present held the thread that feeds the card back last.
    held: Option<Instant>,
    /// How long a frame takes from its tick's beginning until it comes to its turn, its lists all given to the card, on average (nought: not known), and
    /// how far it is from that on average.
    reach: f64,
    varies: f64,
    /// The last frame that came to its turn, when that is or was, and how long a frame is at the limit.
    turn: Option<(u64, Instant, Duration)>,
    /// What the tick that begins next has waited for.
    tick: For,
}

/// What a tick waited for last.
#[derive(Clone, Copy, PartialEq)]
enum For {
    Card,
    /// For its turn, when the card would have had it begin.
    Turn,
    /// For nothing: it was late as it was.
    Nothing,
}

struct Frame {
    n: u64,
    began: Instant,
    tick: For,
    built: Option<Instant>,
    /// How long it lay there built while the thread that draws was still at the one before.
    waited: f64,
}

impl Frame {
    /// How much later it could have begun and been as soon on the screen, if its lists were `early` before the card wanted them (milliseconds): what it
    /// waited for the thread that draws comes on top, and where that is the slowest of all the card stands whatever a tick does.
    fn spare(&self, early: f64) -> f64 {
        if self.waited > AT_ONCE { self.waited + early.max(0.0) } else { early }
    }
}

static LEAD: Mutex<Lead> = Mutex::new(Lead::new(8.0, false));

/// Since the last line: frames, and in microseconds what the card worked and stood in them, how long ticks waited, how long before the card was through with
/// the frame before they began, and how long a frame took from its tick's beginning until the card was through with it.
static COUNTS: [AtomicU64; 6] = [const { AtomicU64::new(0) }; 6];

fn lead() -> MutexGuard<'static, Lead> {
    LEAD.lock().unwrap_or_else(PoisonError::into_inner)
}

fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1000.0
}

/// The lead would grow by `step` for the card to have its lists always. It does only as far as frames take less than they may (`room`, below nought: they
/// take longer), but is not made shorter than what the driver's own sleep has too: that the first lists are there as the card is through with the frame
/// before (`least` from the lead as it is).
fn limited(step: f64, room: f64, least: f64) -> f64 {
    step.min(GIVES * room.max(least.min(0.0)))
}

/// When the card was through with a frame, that it was at `now` and with the one before at `before`; a pause ([`PAUSE`]) is not put right in steps.
fn reckoned(before: Instant, now: Instant, work: f64) -> Instant {
    let off = ms(now.saturating_duration_since(before)) - work;
    if off >= PAUSE * work { now } else { before + Duration::from_secs_f64((work + off * PUT_RIGHT) / 1000.0) }
}

/// A tick should wait `left` for the card and `even` for the ticks to be as far apart as the card needs for a frame (`each`; below nought: that is gone
/// by). What is a frame off is no matter of pace. (Not as far apart as frames are: a tick that is late once would make all after it late.)
fn evened(left: f64, even: f64, each: f64) -> f64 {
    if (left - even).abs() >= each { left } else { (even + (left - even) * PULL).max(0.0) }
}

impl Lead {
    const fn new(lead: f64, apart: bool) -> Lead {
        Lead {
            batches: VecDeque::new(),
            done: None,
            worked: 0.0,
            stood: 0.0,
            rested: 0.0,
            first: None,
            ready: 0.0,
            took: 0.0,
            each: 0.0,
            last: None,
            work: 0.0,
            lead,
            early: f64::MAX,
            usual: 0.0,
            spread: 0.0,
            frames: VecDeque::new(),
            ended: None,
            apart,
            held: None,
            reach: 0.0,
            varies: 2.0,
            turn: None,
            tick: For::Card,
        }
    }

    /// The thread that draws begins with `frame`. (From when it was built until now is no measure of its wait: some of that time goes by for every frame.)
    fn drawn(&mut self, frame: u64) {
        // (Behind a frame that is held back at its turn or in its present it cannot begin either.)
        let on = self.ended.max(self.held);
        if let Some(f) = self.frames.iter_mut().find(|f| f.n == frame) {
            f.waited = f.built.zip(on).map_or(0.0, |(built, on)| ms(on.saturating_duration_since(built)));
        }
    }

    fn sent(&mut self, n: u64, now: Instant) {
        // (What a batch waits for in the middle does not make it two.)
        if self.batches.back().is_none_or(|b| b.n < n) {
            self.batches.push_back(Batch { n, sent: now, held: self.held, ends: None });
        }
    }

    fn done(&mut self, n: u64, now: Instant) {
        while let Some(b) = self.batches.pop_front_if(|b| b.n <= n) {
            let before = self.done.unwrap_or(b.sent);
            // (Before that nobody could have given it.)
            let from = b.held.map_or(before, |held| before.max(held));
            let late = ms(b.sent.saturating_duration_since(from));
            self.first.get_or_insert(b.sent);
            // (One that lay ready until then says nothing of how early it was.)
            if from == before || late >= AT_ONCE {
                self.early = self.early.min(ms(from.saturating_duration_since(b.sent)) - late);
            }
            self.stood += late;
            self.rested += ms(from.saturating_duration_since(before));
            self.worked += ms(now.saturating_duration_since(before.max(b.sent)));
            self.done = Some(now);
            if let Some(frame) = b.ends {
                self.frame(frame, now);
            }
        }
    }

    /// The last batch given was the last of `frame`.
    fn whole(&mut self, frame: u64) {
        match (self.batches.back_mut(), self.done) {
            (Some(b), _) => b.ends = Some(frame),
            // (The card can be through with all of a frame before it is handed over: what makes the pictures between frames takes its time on the thread that
            // draws. Not counted, such a frame was one more to wait for: the next tick began a whole frame late, the card stood, and that made the next one.)
            (None, Some(done)) if self.first.is_some() => self.frame(frame, done),
            _ => {}
        }
    }

    fn frame(&mut self, frame: u64, now: Instant) {
        let (worked, stood, rested) = (std::mem::take(&mut self.worked), std::mem::take(&mut self.stood), std::mem::take(&mut self.rested));
        let mut early = std::mem::replace(&mut self.early, f64::MAX);
        let first = self.first.take();
        // (One that no tick made says nothing of when ticks should begin, like one whose tick waited for its turn.)
        let mut tick = For::Turn;
        // (Those of frames that never came.)
        while self.frames.pop_front_if(|f| f.n < frame).is_some() {}
        if let Some(f) = self.frames.pop_front_if(|f| f.n == frame) {
            early = f.spare(early);
            tick = f.tick;
            let took = now.saturating_duration_since(f.began);
            self.took = if self.took == 0.0 { ms(took).min(FARTHEST) } else { self.took + (ms(took).min(FARTHEST) - self.took) * 0.1 };
            if let Some(first) = first {
                self.ready += (ms(first.saturating_duration_since(f.began)).min(FARTHEST) - self.ready) * 0.1;
            }
            COUNTS[5].fetch_add(took.as_micros() as u64, Relaxed);
        }
        // (What holds the frames back keeps the card from its next one as work does.)
        let work = worked + rested;
        // (Not a picture of the loading screen, and not a pause.)
        if work > 500.0 {
            return;
        }
        self.work = if self.work == 0.0 { work } else { self.work + (work - self.work) * 0.125 };
        self.each = if self.each == 0.0 { work + stood } else { self.each + ((work + stood).min(FARTHEST) - self.each) * 0.05 };
        if !self.apart || tick != For::Turn && early < f64::MAX {
            self.spread += ((early - self.usual).abs().min(10.0) - self.spread) * 0.05;
            self.usual += (early - self.usual) * 0.1;
            let wrong = EARLY + SPREADS * self.spread - early;
            let step = STEP * wrong.clamp(-self.work, self.work);
            let (step, most) = match self.apart {
                false => (limited(step, LIMIT * self.each - self.took, self.ready - self.lead), FARTHEST),
                // (A tick that waits for nothing cannot begin sooner: what is added then has only to be taken away once the card is the slower one again.)
                true => (if tick == For::Nothing { step.min(0.0) } else { step }, self.most()),
            };
            self.lead = (self.lead + step).clamp(0.0, most);
        }
        // (One that was held back is no long frame, whose lateness is not to come back.)
        let kept = self.apart && (rested > 0.0 || tick == For::Turn);
        self.last = Some((frame, self.last.filter(|_| !kept).map_or(now, |(_, before)| reckoned(before, now, self.work))));
        for (count, us) in COUNTS.iter().zip([0.001, worked, stood + rested]) {
            count.fetch_add((us * 1000.0) as u64, Relaxed);
        }
        if let Some(next) = self.frames.front() {
            COUNTS[4].fetch_add(now.saturating_duration_since(next.began).as_micros() as u64, Relaxed);
        }
    }

    /// The longest lead that gives the card anything: with it, all of a frame's lists are there as it is through with the frame before.
    fn most(&self) -> f64 {
        if self.reach == 0.0 { FARTHEST } else { self.reach + SPREADS * self.varies }
    }

    /// `frame` comes to its turn `now`, which is or was at `turn`; there is one `every` so long.
    fn turns(&mut self, frame: u64, now: Instant, turn: Instant, every: Duration) {
        if !self.apart {
            return;
        }
        self.turn = Some((frame, turn, every));
        let Some(f) = self.frames.iter().find(|f| f.n == frame) else { return };
        let reach = (ms(now.saturating_duration_since(f.began)) - f.waited).clamp(0.0, FARTHEST);
        if self.reach == 0.0 {
            self.reach = reach;
            return;
        }
        // (One that lay ready took no longer than this, and maybe less.)
        let lay = self.held.is_some_and(|held| ms(now.saturating_duration_since(held)) < READY);
        // (A pause in the middle of one is no measure of the next.)
        let off = (reach - self.reach).clamp(-30.0, if lay { 0.0 } else { 30.0 });
        self.varies += (off.abs().min(10.0) - self.varies) * 0.05;
        self.reach += off * 0.1;
    }

    /// How long the tick of `frame` is still to wait, at a pace that is even ([`PULL`]).
    fn even(&self, frame: u64, now: Instant) -> Duration {
        let left = self.left(frame, now);
        let Some(before) = self.frames.back().map(|f| ms(now.saturating_duration_since(f.began))) else { return left };
        Duration::from_secs_f64(evened(ms(left), self.work - before, self.work) / 1000.0)
    }

    /// How long the tick of `frame` would have to wait for the card alone.
    fn left(&self, frame: u64, now: Instant) -> Duration {
        let Some((last, at)) = self.last else { return Duration::ZERO };
        let before = frame.saturating_sub(last + 1).min(4) as f64;
        if before == 0.0 {
            return Duration::ZERO;
        }
        let through = at + Duration::from_secs_f64(before * self.work / 1000.0);
        through.saturating_duration_since(now).saturating_sub(Duration::from_secs_f64(self.lead / 1000.0))
    }

    /// How long the tick of `frame` would have to wait for its turn alone, which the clock knows: a frame that was late does not make the next ones late.
    fn for_turn(&self, frame: u64, now: Instant) -> Duration {
        let Some((last, turn, every)) = self.turn.filter(|_| self.reach > 0.0) else { return Duration::ZERO };
        let early = self.reach + (IN_HAND + SURE * self.varies).min(ms(every));
        let turn = turn + every * frame.saturating_sub(last).min(4) as u32;
        turn.saturating_duration_since(now).saturating_sub(Duration::from_secs_f64(early / 1000.0))
    }

    /// The longest a tick waits. Where frames are longer than [`MOST`], the card's or those of a limit (5 to 15 a second behind another window, or
    /// while nobody plays), a tick waits for nearly all of one: cut short, each began too soon, and the frames piled up before the card. With half of one
    /// more what has piled up is gone after a few frames.
    fn longest(&self) -> Duration {
        if !self.apart {
            return MOST;
        }
        let every = self.turn.map_or(Duration::ZERO, |(.., every)| every);
        MOST.max(Duration::from_secs_f64(self.work / 1000.0).max(every) * 3 / 2)
    }

    /// How long the tick of `frame`, which waits since `since`, is still to wait, and for what if it is to.
    fn waits(&self, frame: u64, since: Instant, now: Instant) -> (Duration, For) {
        if now.saturating_duration_since(since) > self.longest() {
            return (Duration::ZERO, For::Card);
        }
        let (card, turn) = (self.even(frame, now), self.for_turn(frame, now));
        (card.max(turn), if card < NEAR { For::Turn } else { For::Card })
    }
}

/// Lists go to the graphics queue whose end will be its signal `n`.
pub(super) fn sent(n: u64) {
    lead().sent(n, Instant::now());
}

/// The card is through with signal `n` of the graphics queue.
pub(super) fn done(n: u64) {
    lead().done(n, Instant::now());
}

/// Frame `frame` was given to the card whole.
pub(super) fn whole(frame: u64) {
    if frame == 0 {
        return;
    }
    lead().whole(frame);
}

/// `frame` comes to its turn at `now`, which the clock has, or had, at `turn`; there is one `every` so long (nought: the frame has no number).
pub(super) fn turns(frame: u64, now: Instant, turn: Instant, every: Duration) {
    if frame != 0 {
        lead().turns(frame, now, turn, every);
    }
}

/// The thread that feeds the card goes on: its turn has come, or a present is back.
pub(super) fn held() {
    let mut l = lead();
    if l.apart {
        l.held = Some(Instant::now());
    }
}

/// The mode was switched on or off, or another sees to the wait: what is known is of another time.
pub(super) fn anew() {
    *lead() = Lead::new(8.0, super::reflex::own());
}

/// The tick of `frame` begins now, after so many microseconds of waiting.
pub(super) fn begins(frame: u64, waited: u64) {
    COUNTS[3].fetch_add(waited, Relaxed);
    let mut l = lead();
    let tick = std::mem::replace(&mut l.tick, For::Card);
    l.frames.push_back(Frame { n: frame, began: Instant::now(), tick, built: None, waited: 0.0 });
    while l.frames.len() > 16 {
        l.frames.pop_front();
    }
}

/// `frame` is built.
pub(super) fn built(frame: u64) {
    if let Some(f) = lead().frames.iter_mut().find(|f| f.n == frame) {
        f.built = Some(Instant::now());
    }
}

/// The thread that draws begins with `frame`.
pub(super) fn drawn(frame: u64) {
    lead().drawn(frame);
}

/// The thread that draws is through with a frame.
pub(super) fn ended() {
    lead().ended = Some(Instant::now());
}

/// Before the tick of `frame`: sleeps until it may begin.
pub(super) fn waits(frame: u64) {
    let began = Instant::now();
    let mut tick = For::Nothing;
    loop {
        let (left, what) = lead().waits(frame, began, Instant::now());
        // (At the few frames a second while nobody plays this is the long wait of each: whoever touches something then is not kept waiting.)
        if left < NEAR || super::reflex::own() && super::idle::stirs() {
            break;
        }
        tick = what;
        std::thread::sleep(left.min(PIECE));
    }
    lead().tick = tick;
}

/// What was counted since the last line, and who saw to the wait; none if there was nothing, or no tick is held.
pub(super) fn line() -> Option<String> {
    let [frames, worked, stood, waited, leads, late] = COUNTS.each_ref().map(|c| c.swap(0, Relaxed));
    let each = |us: u64| us as f64 / 1000.0 / frames.max(1) as f64;
    super::reflex::whose().filter(|_| frames > 0).map(|whose| {
        format!(
            "lead: {frames} frames, the wait is {whose}; in each the card worked {:.1} ms and stood {:.2}, its tick waited {:.1} ms and began {:.1} ms before the card was through with the one before, and {:.1} ms before it was through with its own",
            each(worked),
            each(stood),
            each(waited),
            each(leads),
            each(late)
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_long_frame_moves_what_is_reckoned_by_a_part_and_a_pause_by_all() {
        let start = Instant::now();
        let at = |ms: f64| start + Duration::from_secs_f64(ms / 1000.0);
        let is = |t: Instant, want: f64| assert!((ms(t.duration_since(start)) - want).abs() < 0.01, "{:?} for {want}", t.duration_since(start));
        is(reckoned(start, at(20.0), 20.0), 20.0);
        is(reckoned(start, at(28.0), 20.0), 22.0);
        is(reckoned(start, at(12.0), 20.0), 18.0);
        is(reckoned(start, at(48.0), 20.0), 27.0);
        is(reckoned(start, at(110.0), 20.0), 110.0);
    }

    #[test]
    fn frames_that_take_too_long_shorten_the_lead_down_to_what_the_driver_has() {
        // Room enough, and less than the card would like.
        assert_eq!(limited(0.5, 60.0, -20.0), 0.5);
        assert_eq!(limited(0.5, 10.0, -20.0), GIVES * 10.0);
        assert_eq!(limited(-0.5, 10.0, -20.0), -0.5);
        // Too long: shorter, but no shorter than the driver's.
        assert_eq!(limited(0.5, -10.0, -20.0), GIVES * -10.0);
        assert_eq!(limited(0.5, -40.0, -5.0), GIVES * -5.0);
        assert_eq!(limited(0.5, -40.0, 5.0), 0.0);
    }

    #[test]
    fn a_tick_is_moved_to_its_time_by_a_part_and_a_frame_off_by_all() {
        // In step; and the card wants it four sooner, or later.
        assert_eq!(evened(10.0, 10.0, 25.0), 10.0);
        assert_eq!(evened(6.0, 10.0, 25.0), 9.0);
        assert_eq!(evened(14.0, 10.0, 25.0), 11.0);
        // Its time in step is gone by.
        assert_eq!(evened(0.0, -8.0, 25.0), 0.0);
        // A pause.
        assert_eq!(evened(0.0, -30.0, 25.0), 0.0);
        assert_eq!(evened(40.0, 10.0, 25.0), 40.0);
    }

    /// Frames of three batches whose processor's part takes `ready` milliseconds from the tick on, on a card that works `work` on each.
    fn runs(ready: [f64; 3], work: [f64; 3], frames: u64) -> (f64, f64) {
        let start = Instant::now();
        let at = |ms: f64| start + Duration::from_secs_f64(ms / 1000.0);
        let mut l = Lead::new(0.0, false);
        let (mut tick, mut card, mut n, mut ends) = (0.0f64, 0.0f64, 0, Vec::new());
        for frame in 1..=frames {
            // What the card got through with until this tick is known to it; the wait is worked out anew as more is.
            loop {
                for &(n, t) in ends.iter().filter(|&&(_, t)| t <= tick) {
                    l.done(n, at(t));
                }
                ends.retain(|&(_, t)| t > tick);
                let left = ms(l.even(frame, at(tick)));
                if left < 0.3 {
                    break;
                }
                tick += left.min(2.0);
            }
            l.frames.push_back(Frame { n: frame, began: at(tick), tick: For::Card, built: None, waited: 0.0 });
            for k in 0..3 {
                n += 1;
                let sent = tick + ready[k];
                l.sent(n, at(sent));
                card = card.max(sent) + work[k];
                ends.push((n, card));
            }
            l.batches.back_mut().unwrap().ends = Some(frame);
            // (The next tick cannot begin before this one is over.)
            tick += ready[0];
        }
        (card / frames as f64, l.lead)
    }

    #[test]
    fn the_card_does_not_run_dry() {
        // The last lists are ready late: beginning as the card is through with the frame before would leave it standing for 8 ms.
        let (each, lead) = runs([4.0, 9.0, 16.0], [6.0, 6.0, 8.0], 400);
        assert!((20.0..21.0).contains(&each) && (3.0..9.0).contains(&lead), "{each} {lead}");
        // A card that is the slower one by far: the tick begins late.
        let (each, lead) = runs([2.0, 3.0, 4.0], [10.0, 20.0, 10.0], 400);
        assert!((40.0..41.5).contains(&each) && lead < 5.0, "{each} {lead}");
    }

    #[test]
    fn a_frame_the_card_is_through_with_before_it_is_handed_over_counts() {
        let start = Instant::now();
        let mut l = Lead::new(8.0, false);
        for frame in 1..=3 {
            let sent = start + frame as u32 * Duration::from_millis(33);
            l.frames.push_back(Frame { n: frame, began: sent - Duration::from_millis(10), tick: For::Card, built: None, waited: 0.0 });
            l.sent(frame, sent);
            l.done(frame, sent + Duration::from_millis(20));
            l.whole(frame);
            assert_eq!((l.last.unwrap().0, l.frames.len(), l.work.round(), l.took.round()), (frame, 0, 20.0, 30.0));
        }
        // Nothing was given to the card since: nothing is counted.
        l.whole(4);
        assert_eq!(l.last.unwrap().0, 3);
    }

    /// Frames built in 14 ms and drawn in 17, whose lists the card has 24 ms with; 11 ms after the last ones the frame is handed over with pictures of ours,
    /// which take the card 6 more. The tick of one frame stands for `stop` milliseconds. How far apart frames are a while after it, and the longest wait.
    fn after_a_stop(stop: f64) -> (f64, f64) {
        let start = Instant::now();
        let at = |ms: f64| start + Duration::from_secs_f64(ms / 1000.0);
        let mut l = Lead::new(8.0, false);
        // What happens when: lists are given (0), the card is through with them (1), a frame is handed over (2).
        let mut to_come: Vec<(f64, u8, u64)> = Vec::new();
        let (mut tick, mut card, mut n, mut handed, mut before, mut from, mut longest) = (0.0f64, 0.0f64, 0, 0.0f64, 0.0f64, 0.0, 0.0f64);
        for frame in 1..=400u64 {
            let began = tick;
            loop {
                to_come.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
                let gone = to_come.partition_point(|e| e.0 <= tick);
                for (t, what, n) in to_come.drain(..gone) {
                    match what {
                        0 => l.sent(n, at(t)),
                        1 => l.done(n, at(t)),
                        _ => l.whole(n),
                    }
                }
                let left = ms(l.even(frame, at(tick)));
                if left < 0.3 || tick - began > ms(MOST) {
                    break;
                }
                tick += left.min(2.0);
            }
            // (Frames are never as long as one another.)
            let uneven = |by: u64| [0.0, 2.6, 0.9, 1.7, 3.0, 0.4, 2.1][(frame * by % 7) as usize];
            let built = tick + 14.0 + uneven(1) + if frame == 100 { stop } else { 0.0 };
            l.frames.push_back(Frame { n: frame, began: at(tick), tick: For::Card, built: None, waited: (handed - built).max(0.0) });
            let draws = built.max(handed);
            let mut last = draws;
            for (after, work) in [(0.0, 7.0), (4.5, 7.0), (9.0, 6.0), (17.0, 4.0)] {
                n += 1;
                last = draws + after;
                card = card.max(last) + work;
                to_come.extend([(last, 0, n), (card, 1, n)]);
            }
            if frame > 200 {
                longest = longest.max(tick - began);
            }
            (before, handed) = (handed, last + 11.0 + uneven(3));
            to_come.push((handed, 2, frame));
            card = card.max(handed) + 6.0;
            // (No more than one built frame waits for the thread that draws.)
            tick = built.max(before);
            if frame == 200 {
                from = handed;
            }
        }
        ((handed - from) / 200.0, longest)
    }

    #[test]
    fn ticks_do_not_come_a_frame_late_again_and_again() {
        let (even, stopped) = (after_a_stop(0.0), after_a_stop(350.0));
        // (30 ms of the card's each. With frames left uncounted they were 59 and 65 ms apart, and a tick waited for up to 51.)
        assert!([even, stopped].iter().all(|&(each, wait)| each < 32.0 && wait < 25.0), "{even:?} {stopped:?}");
    }

    /// What a frame is made of, in milliseconds: its tick, what draws it after that (its lists come one by one over that time), and the card's work; how long a
    /// frame is at the limit; and how far apart something that is not ours lets presents through (nought: there is nothing of the kind).
    struct Scene {
        tick: f64,
        draws: f64,
        work: f64,
        limit: f64,
        outside: f64,
    }

    /// 18 ms of the card's at a limit of 30 a second. (Frames are never as long as one another.)
    fn usual(n: u64) -> Scene {
        Scene { tick: 9.0 + 2.0 * uneven(n, 1), draws: 12.0 + 1.5 * uneven(n, 3), work: 18.0, limit: 33.3, outside: 0.0 }
    }

    fn uneven(n: u64, by: u64) -> f64 {
        [0.0, 0.9, -0.6, 0.5, -1.0, 0.7, -0.5][(n * by % 7) as usize]
    }

    /// What came of a frame: when its tick began and how long that had waited, the lead then, when it was presented and when the card was through with it, and how long
    /// the card stood for it.
    struct Past {
        began: f64,
        waited: f64,
        lead: f64,
        shown: f64,
        through: f64,
        stood: f64,
    }

    /// So many frames of the engine's three threads and a card that are to go by the rules for all frames.
    fn plays(lead: f64, frames: usize, scene: impl Fn(u64) -> Scene) -> Vec<Past> {
        const LISTS: u32 = 8;
        let start = Instant::now();
        let at = |ms: f64| start + Duration::from_secs_f64(ms / 1000.0);
        let mut l = Lead::new(lead, true);
        l.tick = For::Nothing;
        let mut all: Vec<Past> = Vec::new();
        // The card: until when it works, the batches it was given, and when it is through with each.
        let (mut card, mut given, mut going) = (0.0f64, 0u64, VecDeque::<(f64, u64)>::new());
        // The tick's thread: until when one runs, or since when the next one waits; and the frame that is built and that nobody draws yet.
        let (mut runs, mut since, mut built) = (None::<f64>, 0.0f64, None::<u64>);
        // The thread that draws: until when. The one that feeds the card: with which frame, since when that is drawn, its lists so far, and when it may go on.
        let (mut draws, mut fed, mut lists, mut goes) = (None::<f64>, None::<(u64, f64)>, 0u32, None::<f64>);
        // The limit's clock: how long a frame is, since when, and its last turn; and when that other thing let the last present through.
        let (mut every, mut begun, mut turn, mut outside) = (0.0f64, 0.0f64, 0.0f64, 0.0f64);
        let (mut shown, mut t) = (0usize, 0.0f64);
        while shown < frames {
            t += 0.1;
            while let Some((through, n)) = going.pop_front_if(|g| g.0 <= t) {
                l.done(n, at(through));
            }
            let n = all.len() as u64;
            match runs {
                Some(until) if t < until || built.is_some() => {}
                Some(until) => {
                    if let Some(f) = l.frames.iter_mut().find(|f| f.n == n) {
                        f.built = Some(at(until));
                    }
                    l.tick = For::Nothing;
                    (runs, since, built) = (None, t, Some(n));
                }
                None => {
                    let (left, what) = l.waits(n + 1, at(since), at(t));
                    if left >= NEAR {
                        l.tick = what;
                    } else {
                        l.frames.push_back(Frame { n: n + 1, began: at(t), tick: l.tick, built: None, waited: 0.0 });
                        all.push(Past { began: t, waited: t - since, lead: l.lead, shown: 0.0, through: 0.0, stood: 0.0 });
                        runs = Some(t + scene(n + 1).tick);
                    }
                }
            }
            if draws.is_some_and(|until| t >= until) {
                l.ended = Some(at(t));
                draws = None;
            }
            if draws.is_none()
                && fed.is_none()
                && let Some(n) = built.take()
            {
                l.drawn(n);
                (draws, fed, lists) = (Some(t + scene(n).draws), Some((n, t)), 0);
            }
            let Some((n, drawn)) = fed else { continue };
            let s = scene(n);
            if lists < LISTS {
                if t >= drawn + s.draws * f64::from(lists + 1) / f64::from(LISTS) {
                    (given, lists) = (given + 1, lists + 1);
                    l.sent(given, at(t));
                    let past = &mut all[n as usize - 1];
                    past.stood += (t - card).max(0.0);
                    card = card.max(t) + s.work / f64::from(LISTS);
                    past.through = card;
                    going.push_back((card, given));
                }
            } else if let Some(until) = goes {
                // (No more than three wait to be shown.)
                if t >= until && all[..shown].iter().filter(|p| p.through > t).count() < 3 {
                    l.held = Some(at(t));
                    l.whole(n);
                    all[shown].shown = t;
                    (shown, fed, goes) = (shown + 1, None, None);
                }
            } else {
                if every != s.limit {
                    (every, begun, turn) = (s.limit, t, 0.0);
                }
                // (One that comes later than its turn goes at once, and the next has its own.)
                turn = ((t - begun) / every).floor().max(turn + 1.0);
                let due = begun + turn * every;
                l.turns(n, at(t), at(due), Duration::from_secs_f64(every / 1000.0));
                let mut until = due.max(t);
                if s.outside > 0.0 {
                    outside = (outside + s.outside).max(until);
                    until = outside;
                }
                goes = Some(until);
            }
        }
        all.truncate(shown);
        all
    }

    /// Of these frames: the longest time from one to the next, the longest from a tick's beginning until its frame can be seen, and how long the card stood for each.
    fn told(past: &[Past]) -> [f64; 3] {
        let apart = past.windows(2).map(|p| p[1].shown - p[0].shown).fold(0.0, f64::max);
        let seen = past.iter().map(|p| p.shown.max(p.through) - p.began).fold(0.0, f64::max);
        [apart, seen, past.iter().map(|p| p.stood).sum::<f64>() / past.len() as f64]
    }

    #[test]
    fn with_a_limit_frames_come_to_their_turns_in_time_and_hardly_sooner() {
        // Whatever the lead was before; and as good where the card needs nearly all of a frame. (By the rules for generated pictures: 100, 72, 59 and 60 to 63 ms.)
        for lead in [0.0, 60.0] {
            for (work, most) in [(18.0, 35.0), (29.0, 46.0), (30.5, 48.0), (32.0, 50.0)] {
                let past = plays(lead, 400, |n| Scene { work: work + if work > 20.0 { 1.5 * uneven(n, 5) } else { 0.0 }, ..usual(n) });
                let [apart, seen, _] = told(&past[100..]);
                assert!(apart < 33.7 && seen < most, "{work} from {lead}: {apart} {seen}");
            }
        }
    }

    #[test]
    fn long_frames_leave_the_card_its_lists_and_do_not_pile_up() {
        for lead in [0.0, 60.0] {
            // (By the rules for generated pictures the card stood for 1.3 ms; and with no tick waiting longer than 60 ms, frames of 80 were seen after 420.)
            for (work, most) in [(48.0, 95.0), (80.0, 125.0)] {
                let past = plays(lead, 400, |n| Scene { tick: 18.0 + 2.0 * uneven(n, 1), draws: 20.0 + 2.0 * uneven(n, 3), work: work + 5.0 * uneven(n, 5), limit: 16.6, outside: 0.0 });
                let ([_, seen, stood], least) = (told(&past[100..]), past[100..].iter().map(|p| p.lead).fold(f64::MAX, f64::min));
                assert!(stood < 0.6 && least > 15.0 && seen < most, "{work} from {lead}: {stood} {least} {seen}");
            }
        }
    }

    #[test]
    fn a_slow_limit_and_a_present_held_for_seconds_leave_nothing_behind() {
        // Ten and five frames a second, behind another window and while nobody plays; and then as many as before.
        for limit in [100.0, 200.0] {
            let past = plays(8.0, 300, |n| Scene { limit: if (100..200).contains(&n) { limit } else { 16.6 }, ..usual(n) });
            // (With no tick waiting longer than 60 ms: 240 and 540 ms.)
            let ([_, held, _], [apart, ..]) = (told(&past[130..199]), told(&past[205..]));
            assert!(held < 36.0 && apart < 27.0, "{limit}: {held} {apart}");
        }
        // (Until 9 s after the start, which is for some 5 s. Taken for work of the card's, it held the 30 frames after it back by 300 ms.)
        let past = plays(8.0, 300, |n| Scene { limit: 16.6, outside: if n == 200 { 9000.0 } else { 0.0 }, ..usual(n) });
        let after = past[230].shown - past[200].shown;
        assert!(past[199].shown > 8999.0 && after < 650.0, "{} {after}", past[199].shown);
    }

    #[test]
    fn a_processor_that_is_the_slower_one_leaves_nothing_to_be_taken_back() {
        for lead in [0.0, 60.0] {
            let past = plays(lead, 500, |n| match n {
                ..250 => Scene { tick: 30.0 + uneven(n, 1), draws: 12.0, work: 14.0, limit: 16.6, outside: 0.0 },
                _ => Scene { tick: 9.0 + uneven(n, 1), draws: 12.0, work: 30.0 + uneven(n, 5), limit: 16.6, outside: 0.0 },
            });
            assert!(past[100..249].iter().all(|p| p.waited < ms(NEAR)) && past[248].lead <= past[100].lead, "from {lead}: {} {}", past[100].lead, past[248].lead);
            // The card is the slower one again: within a second all is as if it always had been.
            let [_, seen, stood] = told(&past[280..]);
            assert!(stood < 0.2 && seen < 56.0, "from {lead}: {stood} {seen}");
        }
    }

    #[test]
    fn a_present_that_is_held_from_outside_is_not_the_cards_hunger() {
        for lead in [0.0, 60.0] {
            let past = plays(lead, 400, |n| Scene { limit: 16.6, outside: 33.3, ..usual(n) });
            let [apart, seen, _] = told(&past[100..]);
            // (Of three frames that wait to be shown each would be seen after 100 ms.)
            assert!(apart < 33.7 && seen < 70.0 && past[399].lead < 5.0, "from {lead}: {apart} {seen} {}", past[399].lead);
        }
    }

    #[test]
    fn a_limit_that_comes_and_goes_and_a_stop_are_over_within_a_second() {
        let past = plays(8.0, 600, |n| Scene { work: 18.0 + uneven(n, 5), limit: if (200..400).contains(&n) { 33.3 } else { 2.0 }, ..usual(n) });
        let [free, held, again] = [&past[100..199], &past[230..399], &past[430..]].map(told);
        assert!(held[0] < 33.7 && held[1] < 36.0, "{held:?}");
        assert!([free, again].iter().all(|of| of[1] < 40.0 && of[2] < 0.3), "{free:?} {again:?}");
        for (work, limit, most) in [(18.0, 33.3, 36.0), (30.0, 16.6, 56.0)] {
            let past = plays(8.0, 400, |n| {
                let s = usual(n);
                Scene { tick: s.tick + if n == 200 { 350.0 } else { 0.0 }, work, limit, ..s }
            });
            assert!(past[230..].iter().all(|p| p.shown.max(p.through) - p.began < most), "{work}: {:?}", told(&past[230..]));
        }
    }
}
