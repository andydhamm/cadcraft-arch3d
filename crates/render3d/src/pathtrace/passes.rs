//! A pass cut into tiles a card finishes quickly, with a couple of them queued at a time.
//!
//! An operating system resets a card that works on one dispatch for about two seconds, and a wait
//! that covers a whole queue tells nothing about how far the card is. So a pass of `spp` samples a
//! pixel is submitted tile by tile, each as large as the card has shown it does in [`TARGET`], and at
//! most [`MOST_QUEUED`] are unfinished at any time: a wait covers one tile, and what a step reports
//! is done.
//!
//! A graphics card traces thousands of pixels at once, and a tile lasts at least as long as its longest
//! path: one of few pixels takes as long as one that fills the card. So a tile that would last too long
//! is given fewer samples a pixel before it is given fewer pixels, and the rest of its samples follow in
//! further tiles of the same place. A processor that stands in for a card is full with a few pixels, and
//! beginning a pixel can cost it as much as many samples: there a tile has all the samples of the pass and
//! as many pixels as fit in the time. What a place costs is remembered for each band of [`BAND`] rows, so
//! a dear one, or a tile the card was held up in, makes no other tile smaller.

use std::collections::VecDeque;
use std::time::Duration;

/// Seconds one tile should take.
const TARGET: f64 = 0.25;
/// Seconds a tile of one sample a pixel may be expected to take before it is cut below [`FULL`] pixels.
const LIMIT: f64 = 0.35;
/// Seconds after which a step returns, its pass finished or not.
const STEP: f64 = 0.25;
/// Most tiles submitted and not yet finished: the card starts the next while the first is waited for.
pub(super) const MOST_QUEUED: usize = 2;
/// Rows of pixels whose cost is known together: a row of the kernel's workgroups.
const BAND: u32 = 8;
/// Pixels that keep a graphics card busy to the end of a tile.
const FULL: u64 = 1 << 16;
/// Pixels times samples of the first tile, which pays for the card's set-up.
const FIRST_WORK: f64 = 4096.0;
/// The most a tile takes in the whole first pass: its cheap parts (a sky) say nothing about the dear
/// ones.
const UNKNOWN_WORK: f64 = 65536.0;
/// The most one tile's time changes the size of the next.
const MOST_CHANGE: f64 = 4.0;
/// How long one tile may take before the card is taken for hung.
pub(super) const TILE_TIMEOUT: Duration = Duration::from_secs(300);

/// Some samples of every pixel of a rectangle of the image, its corner on a multiple of eight pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct ImageTile {
    pub at: [u32; 2],
    pub size: [u32; 2],
    /// The first of the samples, counted from the start of the pass, and how many.
    pub first: u32,
    pub samples: u32,
}

impl ImageTile {
    fn pixels(&self) -> u64 {
        u64::from(self.size[0]) * u64::from(self.size[1])
    }

    /// Pixels times samples.
    fn work(&self) -> u64 {
        self.pixels() * u64::from(self.samples)
    }

    fn bands(&self) -> std::ops::Range<usize> {
        (self.at[1] / BAND) as usize..(self.at[1] + self.size[1]).div_ceil(BAND) as usize
    }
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
#[derive(Clone, Debug, Default)]
pub(super) struct Passes {
    size: [u32; 2],
    /// A processor stands in for the card.
    processor: bool,
    /// The corner of the next place; a pass is over at the last row.
    next: [u32; 2],
    /// The place being traced and how many samples of it are submitted.
    place: Option<ImageTile>,
    /// Pixels times samples traced of the running pass, and those it has.
    traced: u64,
    whole: u64,
    /// Seconds per pixel and sample in each band: as the last whole pass had them (empty before the
    /// first is done), and the dearest tile of the running pass.
    known: Vec<f64>,
    seen: Vec<f64>,
    /// How many times longer than expected the last tile took, at least 1.
    slower: f64,
    /// The first tile is done; it paid for the card's set-up.
    warm: bool,
    /// Pixels times samples of a tile of the first pass.
    unknown: f64,
}

impl Passes {
    /// The passes of an image of `size` on a graphics card, or on a processor that stands in for one.
    pub(super) fn new(size: (u32, u32), processor: bool) -> Self {
        let bands = size.1.div_ceil(BAND) as usize;
        Passes { size: [size.0, size.1], processor, unknown: FIRST_WORK, slower: 1.0, seen: vec![0.0; bands], ..Default::default() }
    }

    /// The share of the running pass that is done, 0 between passes.
    pub(super) fn share(&self) -> f32 {
        self.traced as f32 / self.whole.max(1) as f32
    }

    /// Seconds a pixel and sample of `band` is expected to take.
    fn cost(&self, band: usize) -> f64 {
        self.known.get(band).map_or(TARGET / self.unknown, |c| c * self.slower)
    }

    /// Seconds a sample of every pixel of `tile` is expected to take.
    fn expected(&self, tile: &ImageTile) -> f64 {
        let across = f64::from(self.size[0].min(tile.size[0]));
        let rows = |b: usize| f64::from(BAND.min(self.size[1].saturating_sub(b as u32 * BAND)));
        tile.bands().map(|b| self.cost(b) * across * rows(b)).sum()
    }

    /// The next place of a pass of `spp` samples a pixel: bands of rows, as many as can have all their
    /// samples in one tile, and on a graphics card about [`FULL`] pixels unless these take too long for
    /// even one sample.
    fn place(&self, spp: u32) -> Option<ImageTile> {
        let ([w, h], [x, y]) = (self.size, self.next);
        if y >= h || w == 0 {
            return None;
        }
        let mut place = ImageTile { at: [x, y], size: [w - x, 0], ..Default::default() };
        while x == 0 && y + place.size[1] < h {
            let more = ImageTile { size: [w, (place.size[1] + BAND).min(h - y)], ..place };
            let once = self.expected(&more);
            let enough = self.processor || (place.size[1] > 0 && more.pixels() > FULL);
            if once > LIMIT || (enough && once * f64::from(spp) > TARGET) {
                break;
            }
            place = more;
        }
        if place.size[1] == 0 {
            // A band takes too long: a piece of it, on a card with one sample a pixel.
            let samples = if self.processor { spp } else { 1 };
            let across = TARGET / (self.cost((y / BAND) as usize) * f64::from(BAND * BAND * samples));
            place.size = [(across.clamp(1.0, 1e6) as u32 * BAND).min(w - x), BAND.min(h - y)];
        }
        Some(place)
    }

    /// The next tile of a pass of `spp` samples a pixel; `None` when the pass is all submitted.
    fn cut(&mut self, spp: u32) -> Option<ImageTile> {
        let place = match self.place {
            Some(place) => place,
            None => {
                let place = self.place(spp)?;
                let [x, y] = [place.at[0] + place.size[0], place.at[1] + place.size[1]];
                self.next = if x < self.size[0] { [x, place.at[1]] } else { [0, y] };
                place
            }
        };
        let fit = (TARGET / self.expected(&place)).clamp(1.0, 1e6) as u32;
        let tile = ImageTile { samples: fit.min(spp - place.first), ..place };
        let first = tile.first + tile.samples;
        self.place = (first < spp).then_some(ImageTile { first, ..place });
        Some(tile)
    }

    /// Learn from `tile`, which took `seconds`.
    fn learn(&mut self, tile: &ImageTile, seconds: f64) {
        let seconds = seconds.max(1e-9);
        let fit = (TARGET / seconds).clamp(1.0 / MOST_CHANGE, MOST_CHANGE) * tile.work() as f64;
        if !std::mem::replace(&mut self.warm, true) {
            // The first tile's time holds the card's set-up: the card is this fast or faster.
            self.unknown = self.unknown.max(fit).min(UNKNOWN_WORK);
            return;
        }
        let cost = seconds / tile.work().max(1) as f64;
        if self.known.is_empty() {
            self.unknown = fit.clamp(64.0, UNKNOWN_WORK);
        } else {
            let once = self.expected(tile) / self.slower;
            self.slower = (seconds / (once * f64::from(tile.samples)).max(1e-12)).clamp(1.0, MOST_CHANGE);
        }
        for band in tile.bands() {
            if let Some(seen) = self.seen.get_mut(band) {
                *seen = seen.max(cost);
            }
        }
    }

    /// Trace tiles of a pass of `spp` samples a pixel for about [`STEP`] seconds, and wait for all of
    /// them. True when the pass is done; the next call then begins another.
    pub(super) fn run<C: Card>(&mut self, card: &mut C, spp: u32) -> Result<bool, String> {
        self.whole = u64::from(self.size[0]) * u64::from(self.size[1]) * u64::from(spp.max(1));
        let mut begun = card.now();
        let mut ended = begun;
        let mut queued: VecDeque<(C::Mark, f64, ImageTile)> = VecDeque::new();
        loop {
            let late = card.now() - begun >= STEP;
            let tile = if late { None } else { self.cut(spp.max(1)) };
            let room = if tile.is_some() { MOST_QUEUED - 1 } else { 0 };
            while queued.len() > room {
                let Some((mark, sent, tile)) = queued.pop_front() else { break };
                card.wait(mark)?;
                let now = card.now();
                self.traced += tile.work();
                if !self.warm {
                    // The set-up the first tile pays for is not the step's.
                    begun = now;
                }
                self.learn(&tile, now - sent.max(ended));
                ended = now;
            }
            let Some(tile) = tile else { break };
            queued.push_back((card.submit(tile)?, card.now(), tile));
        }
        if self.place.is_some() || self.next[1] < self.size[1] {
            return Ok(false);
        }
        // A band only the first tile was in costs what the dearest other does.
        let dearest = self.seen.iter().copied().fold(0.0, f64::max);
        if dearest > 0.0 {
            self.known = self.seen.iter().map(|c| if *c > 0.0 { *c } else { dearest }).collect();
        }
        self.seen.iter_mut().for_each(|c| *c = 0.0);
        (self.next, self.traced) = ([0, 0], 0);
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

    /// A card that takes `cost` seconds a pixel and sample, by row, and `path` seconds a sample for the
    /// longest path of a tile whatever its size, and `entry` seconds a pixel of a tile whatever its
    /// samples, and works through its queue in order.
    struct StandIn {
        cost: fn(u32) -> f64,
        path: f64,
        entry: f64,
        processor: bool,
        /// Tiles the card is held up in for a second.
        held_up: Vec<usize>,
        spp: u32,
        clock: f64,
        /// When each submission will be done, and the one after the last waited for.
        done_at: Vec<f64>,
        waited: usize,
        most: usize,
        longest: f64,
        /// How often each pixel was traced.
        traced: Vec<u32>,
        width: u32,
    }

    impl StandIn {
        fn new(size: (u32, u32), spp: u32, cost: fn(u32) -> f64) -> Self {
            let traced = vec![0; size.0 as usize * size.1 as usize];
            StandIn {
                cost,
                path: 0.0,
                entry: 0.0,
                processor: false,
                held_up: Vec::new(),
                spp,
                clock: 0.0,
                done_at: Vec::new(),
                waited: 0,
                most: 0,
                longest: 0.0,
                traced,
                width: size.0,
            }
        }
    }

    impl Card for StandIn {
        type Mark = usize;
        fn submit(&mut self, t: ImageTile) -> Result<usize, String> {
            assert!(t.samples > 0 && t.first + t.samples <= self.spp);
            let mut seconds = 2e-4
                + self.path * f64::from(t.samples)
                + self.entry * t.pixels() as f64
                + if self.held_up.contains(&self.done_at.len()) { 1.0 } else { 0.0 };
            for y in t.at[1]..t.at[1] + t.size[1] {
                seconds += (self.cost)(y) * f64::from(t.size[0]) * f64::from(t.samples);
                for x in t.at[0]..t.at[0] + t.size[0] {
                    self.traced[(y * self.width + x) as usize] += t.samples;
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
        let mut passes = Passes::new(size, card.processor);
        let mut steps = 0;
        for pass in 1..=2 {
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
            assert!(card.traced.iter().all(|n| *n == pass * card.spp), "every sample of every pixel once a pass");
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

    /// Small tiles waste a card: each lasts as long as its longest path.
    #[test]
    fn a_long_path_makes_no_tile_small() {
        // The dear rows cost twenty times the others, and the longest path of any tile 6 ms a sample.
        let cost = |y: u32| if (100..140).contains(&y) { 10e-6 } else { 0.5e-6 };
        let work: f64 = (0..360).map(|y| cost(y) * 640.0 * 8.0).sum();
        for held_up in [vec![], vec![5], vec![3, 9, 14]] {
            let mut card = StandIn::new((640, 360), 8, cost);
            (card.path, card.held_up) = (6e-3, held_up.clone());
            two_passes((640, 360), &mut card);
            let took = card.clock - held_up.len() as f64;
            assert!(took < 1.2 * 2.0 * work, "{took} s for {} s of work, {} tiles, held up {held_up:?}", 2.0 * work, card.done_at.len());
            assert!(card.longest < 1.0 + 0.8, "a tile of {} s", card.longest);
        }
    }

    /// Beginning a pixel costs a processor time in every tile, so a tile has all the samples.
    #[test]
    fn a_processor_gets_the_samples_of_a_pixel_at_once() {
        for size in [(480, 320), (1200, 800), (2400, 1600)] {
            let pixels = f64::from(size.0) * f64::from(size.1);
            // As much for beginning as for ten samples; alone, and four times slower beside other work.
            for load in [1.0, 4.0] {
                let cost: fn(u32) -> f64 = if load > 1.0 { |_| 2e-6 } else { |_| 0.5e-6 };
                let mut card = StandIn::new(size, 4, cost);
                (card.entry, card.processor) = (5e-6 * load, true);
                two_passes(size, &mut card);
                let best = 2.0 * pixels * (card.entry + 4.0 * cost(0));
                assert!(card.clock < 1.1 * best, "{size:?}, load {load}: {} s where {best} s do, {} tiles", card.clock, card.done_at.len());
                assert!(card.longest < 1.0, "a tile of {} s", card.longest);
            }
        }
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
        assert_eq!(Passes::new((64, 64), false).run(&mut Hung, 1), Err("hung".into()));
    }
}
