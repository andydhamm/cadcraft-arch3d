//! A pass cut into tiles a card finishes quickly, with a couple of them queued at a time.
//!
//! An operating system resets a card that works on one dispatch for about two seconds, and a wait
//! that covers a whole queue tells nothing about how far the card is. So a pass of `spp` samples a
//! pixel is submitted tile by tile, each as large as the card has shown it does in [`TARGET`], and at
//! most [`MOST_QUEUED`] are unfinished at any time: a wait covers one tile, and what a step reports
//! is done.

use std::collections::VecDeque;
use std::time::Duration;

/// Seconds one tile should take.
const TARGET: f64 = 0.25;
/// Seconds after which a step returns, its pass finished or not.
const STEP: f64 = 0.25;
/// Most tiles submitted and not yet finished: the card starts the next while the first is waited for.
pub(super) const MOST_QUEUED: usize = 2;
/// Pixels times samples of the first tile. The next ones double while they are quick.
const FIRST_WORK: u64 = 1 << 12;
/// The most a tile takes in the whole first pass: its cheap parts (a sky) say nothing about the dear
/// ones.
const UNKNOWN_WORK: u64 = 1 << 16;
/// How long one tile may take before the card is taken for hung.
pub(super) const TILE_TIMEOUT: Duration = Duration::from_secs(300);

/// A rectangle of the image, its corner on a multiple of eight pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct ImageTile {
    pub at: [u32; 2],
    pub size: [u32; 2],
}

/// What traces tiles: a graphics card, or a stand-in that counts.
pub(super) trait Card {
    type Mark;
    fn submit(&mut self, tile: ImageTile) -> Result<Self::Mark, String>;
    /// Wait until the tile of `mark` is done.
    fn wait(&mut self, mark: Self::Mark) -> Result<(), String>;
    /// Seconds on a clock that only rises.
    fn now(&self) -> f64;
}

/// Where a pass stands and how fast the card is.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Passes {
    size: [u32; 2],
    /// The corner of the next tile; a pass is over at the last row.
    next: [u32; 2],
    /// Pixels traced of the running pass.
    traced: u64,
    /// Seconds per pixel and sample of the dearest tile of the last whole pass.
    cost: Option<f64>,
    /// The same of the running pass.
    dearest: f64,
    /// The first tile is done; it paid for the card's set-up.
    warm: bool,
    /// Pixels times samples of a tile of the first pass.
    unknown: u64,
}

impl Passes {
    pub(super) fn new(size: (u32, u32)) -> Self {
        Passes { size: [size.0, size.1], unknown: FIRST_WORK, ..Default::default() }
    }

    /// The share of the running pass that is done, 0 between passes.
    pub(super) fn share(&self) -> f32 {
        self.traced as f32 / (u64::from(self.size[0]) * u64::from(self.size[1])).max(1) as f32
    }

    /// Pixels times samples of the next tile.
    fn work(&self) -> u64 {
        let known = self.cost.map(|c| c.max(self.dearest)).filter(|c| *c > 0.0);
        match known {
            Some(cost) => (TARGET / cost).clamp(64.0, 1e15) as u64,
            None if self.dearest > 0.0 => ((TARGET / self.dearest).max(64.0) as u64).min(self.unknown),
            None => self.unknown,
        }
    }

    /// The next tile of a pass of `spp` samples a pixel; `None` when the pass is all submitted.
    fn cut(&mut self, spp: u32) -> Option<ImageTile> {
        let ([w, h], [x, y]) = (self.size, self.next);
        if y >= h || w == 0 {
            return None;
        }
        let pixels = self.work() / u64::from(spp.max(1));
        let rows = u32::try_from(pixels / u64::from(w) / 8 * 8).unwrap_or(u32::MAX).min(h - y);
        if x == 0 && (rows >= 8 || rows == h - y) {
            self.next = [0, y.saturating_add(rows)];
            return Some(ImageTile { at: [0, y], size: [w, rows] });
        }
        // Less than a band of eight rows: pieces of one.
        let across = u32::try_from((pixels / 64).max(1) * 8).unwrap_or(u32::MAX).min(w - x);
        self.next = if x + across >= w { [0, y + 8] } else { [x + across, y] };
        Some(ImageTile { at: [x, y], size: [across, 8.min(h - y)] })
    }

    /// Learn from a tile of `work` pixels times samples that took `seconds`.
    fn learn(&mut self, work: u64, seconds: f64) {
        let whole = work * 2 >= self.work().min(UNKNOWN_WORK);
        if seconds < TARGET / 2.0 {
            self.unknown = (self.unknown * 2).min(UNKNOWN_WORK);
        }
        // The first tile's time holds the card's set-up, and a small one's its overhead.
        if std::mem::replace(&mut self.warm, true) && whole {
            self.dearest = self.dearest.max(seconds / work.max(1) as f64);
        }
    }

    /// Trace tiles of a pass of `spp` samples a pixel for about [`STEP`] seconds, and wait for all of
    /// them. True when the pass is done; the next call then begins another.
    pub(super) fn run<C: Card>(&mut self, card: &mut C, spp: u32) -> Result<bool, String> {
        let mut begun = card.now();
        let mut ended = begun;
        let mut queued: VecDeque<(C::Mark, f64, ImageTile)> = VecDeque::new();
        loop {
            let late = card.now() - begun >= STEP;
            let tile = if late { None } else { self.cut(spp) };
            let room = if tile.is_some() { MOST_QUEUED - 1 } else { 0 };
            while queued.len() > room {
                let Some((mark, sent, tile)) = queued.pop_front() else { break };
                card.wait(mark)?;
                let now = card.now();
                let pixels = u64::from(tile.size[0]) * u64::from(tile.size[1]);
                self.traced += pixels;
                if !self.warm {
                    // The set-up the first tile pays for is not the step's.
                    begun = now;
                }
                self.learn(pixels * u64::from(spp), now - sent.max(ended));
                ended = now;
            }
            let Some(tile) = tile else { break };
            queued.push_back((card.submit(tile)?, card.now(), tile));
        }
        if self.next[1] < self.size[1] {
            return Ok(false);
        }
        self.cost = Some(self.dearest).filter(|c| *c > 0.0).or(self.cost);
        (self.next, self.traced, self.dearest) = ([0, 0], 0, 0.0);
        Ok(true)
    }
}

/// Wait until `submission` is done; `what` names it when it does not end.
pub(super) fn wait(device: &wgpu::Device, submission: wgpu::SubmissionIndex, what: &str) -> Result<(), String> {
    let poll = wgpu::PollType::Wait { submission_index: Some(submission), timeout: Some(TILE_TIMEOUT) };
    device.poll(poll).map(|_| ()).map_err(|e| format!("the graphics card did not finish {what} in {} s: {e}", TILE_TIMEOUT.as_secs()))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    /// A card that takes `cost` seconds a pixel and sample, by row, and works through its queue in
    /// order.
    struct StandIn {
        cost: fn(u32) -> f64,
        spp: u32,
        clock: f64,
        /// When each submission will be done, and the one after the last waited for.
        done_at: Vec<f64>,
        waited: usize,
        most: usize,
        longest: f64,
        /// How often each pixel was traced.
        traced: Vec<u8>,
        width: u32,
    }

    impl StandIn {
        fn new(size: (u32, u32), spp: u32, cost: fn(u32) -> f64) -> Self {
            let traced = vec![0; size.0 as usize * size.1 as usize];
            StandIn { cost, spp, clock: 0.0, done_at: Vec::new(), waited: 0, most: 0, longest: 0.0, traced, width: size.0 }
        }
    }

    impl Card for StandIn {
        type Mark = usize;
        fn submit(&mut self, t: ImageTile) -> Result<usize, String> {
            let mut seconds = 2e-4;
            for y in t.at[1]..t.at[1] + t.size[1] {
                seconds += (self.cost)(y) * f64::from(t.size[0]) * f64::from(self.spp);
                for x in t.at[0]..t.at[0] + t.size[0] {
                    self.traced[(y * self.width + x) as usize] += 1;
                }
            }
            self.longest = self.longest.max(seconds);
            let from = self.done_at.last().copied().unwrap_or(0.0).max(self.clock);
            self.done_at.push(from + seconds);
            self.most = self.most.max(self.done_at.len() - self.waited);
            Ok(self.done_at.len() - 1)
        }
        fn wait(&mut self, mark: usize) -> Result<(), String> {
            assert_eq!(mark, self.waited, "in order, each once");
            self.waited += 1;
            self.clock = self.clock.max(self.done_at[mark]);
            Ok(())
        }
        fn now(&self) -> f64 {
            self.clock
        }
    }

    /// Two passes on `card`; the steps they took.
    fn two_passes(size: (u32, u32), card: &mut StandIn) -> usize {
        let mut passes = Passes::new(size);
        let mut steps = 0;
        for pass in 1..=2u8 {
            loop {
                let (before, share) = (card.clock, passes.share());
                let done = passes.run(card, card.spp).unwrap();
                steps += 1;
                assert_eq!(card.waited, card.done_at.len(), "a step leaves nothing queued");
                assert!(card.clock - before < 3.0, "a step of {} s cannot be cancelled in time", card.clock - before);
                if done {
                    break;
                }
                assert!(passes.share() > share, "progress rises");
            }
            assert!(card.traced.iter().all(|n| *n == pass), "every pixel once a pass");
        }
        steps
    }

    #[test]
    fn a_slow_card_never_has_more_than_two_tiles_queued_nor_a_long_one() {
        // A minute and more for a pass of four samples; the lower half is twenty times the upper.
        let slow = |y: u32| if y < 450 { 0.6e-6 } else { 12e-6 };
        let mut card = StandIn::new((1600, 900), 4, slow);
        let steps = two_passes((1600, 900), &mut card);
        assert!(card.most <= MOST_QUEUED, "{} unfinished submissions", card.most);
        assert!(card.longest < 1.5, "a tile of {} s", card.longest);
        assert!(card.clock > 60.0 && steps > 60, "{} s in {steps} steps", card.clock);
        // Ten times slower still.
        let mut card = StandIn::new((400, 300), 4, |_| 1e-4);
        two_passes((400, 300), &mut card);
        assert!(card.most <= MOST_QUEUED && card.longest < 1.5 && card.done_at.len() > 40, "{} s", card.longest);
    }

    #[test]
    fn a_fast_card_gets_whole_passes_once_it_is_known() {
        let mut card = StandIn::new((1600, 900), 4, |_| 2e-9);
        let steps = two_passes((1600, 900), &mut card);
        assert_eq!(steps, 2);
        // Bands of eight rows but for the first small tiles, then the whole image at once.
        assert!(card.done_at.len() <= 900usize.div_ceil(8) + 9, "{} submissions", card.done_at.len());
        // A small image takes few submissions from the start.
        let mut card = StandIn::new((64, 64), 4, |_| 2e-9);
        two_passes((64, 64), &mut card);
        assert!(card.done_at.len() <= 5, "{} submissions", card.done_at.len());
    }

    #[test]
    fn a_failing_wait_is_an_error() {
        struct Hung;
        impl Card for Hung {
            type Mark = ();
            fn submit(&mut self, _: ImageTile) -> Result<(), String> {
                Ok(())
            }
            fn wait(&mut self, _: ()) -> Result<(), String> {
                Err("hung".into())
            }
            fn now(&self) -> f64 {
                0.0
            }
        }
        assert_eq!(Passes::new((64, 64)).run(&mut Hung, 1), Err("hung".into()));
    }
}
