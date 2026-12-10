//! The direct camera's hand-out of mouse motion to the title's look blocks,
//! as plain data: no clock, no globals, no I/O. `super` reads the clock and
//! the mouse's running totals, calls [`Look::take`] / [`Look::clear`] under
//! one lock, and turns the [`Turn`] into the block's radians.
//!
//! Each look block keeps a cursor: how far into the mouse's totals it has
//! been given. A call gives the block all the motion since its own last
//! call, so no camera takes motion meant for another (one shared pool did:
//! a second camera asking a little late ate the first one's share), and a
//! slow frame turns the camera by everything the mouse did during it.

use std::num::NonZeroUsize;

/// How long a block counts as asked for after a call (µs). One slow frame
/// (over 100 ms when the card is busy) must neither hand the mouse to the
/// right stick nor drop the motion gathered during it; a menu or the map
/// (seconds) still drops it, so the view does not jump afterwards.
pub(super) const LIVE_US: u64 = 250_000;
/// Look blocks with a cursor of their own; a new block takes the oldest's.
const MOST_BLOCKS: usize = 4;

/// A point on larp's monotonic clock, in µs. "Never" is `None`, not 0.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Micros(pub(super) u64);

impl Micros {
    /// Whether `self` is less than [`LIVE_US`] after `earlier`.
    pub(super) fn within_live_of(self, earlier: Micros) -> bool {
        self.0.saturating_sub(earlier.0) < LIVE_US
    }
}

/// A look block's address; never null.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Block(NonZeroUsize);

impl Block {
    pub(super) fn new(address: usize) -> Option<Self> {
        NonZeroUsize::new(address).map(Self)
    }
}

/// The mouse's running totals: counts since the hook went in, never reset.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Totals {
    pub(super) x: i64,
    pub(super) y: i64,
}

/// What one call turns a camera by, in counts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Turn {
    pub(super) dx: i32,
    pub(super) dy: i32,
}

impl Turn {
    pub(super) const NONE: Turn = Turn { dx: 0, dy: 0 };

    fn between(from: Totals, to: Totals) -> Turn {
        let clamp = |v: i64| v.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32;
        Turn { dx: clamp(to.x.saturating_sub(from.x)), dy: clamp(to.y.saturating_sub(from.y)) }
    }

    pub(super) fn is_none(self) -> bool {
        self == Turn::NONE
    }
}

/// What a call did with the motion since its block's cursor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Handout {
    /// All of it turns the camera.
    Given(Turn),
    /// The block was not asked for within [`LIVE_US`]: the motion is dropped.
    Dropped(Turn),
}

impl Handout {
    pub(super) fn turn(self) -> Turn {
        match self {
            Handout::Given(turn) => turn,
            Handout::Dropped(_) => Turn::NONE,
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct Cursor {
    block: Block,
    at: Micros,
    given: Totals,
}

/// Every look block's cursor.
#[derive(Debug)]
pub(super) struct Look {
    cursors: [Option<Cursor>; MOST_BLOCKS],
}

impl Look {
    pub(super) const fn new() -> Self {
        Self { cursors: [None; MOST_BLOCKS] }
    }

    /// `block` asks for the camera at `now` with the mouse at `totals`.
    pub(super) fn take(&mut self, block: Block, now: Micros, totals: Totals) -> Handout {
        if let Some(cursor) = self.cursors.iter_mut().flatten().find(|c| c.block == block) {
            let turn = Turn::between(cursor.given, totals);
            let live = now.within_live_of(cursor.at);
            *cursor = Cursor { block, at: now, given: totals };
            return if live { Handout::Given(turn) } else { Handout::Dropped(turn) };
        }
        // A block not seen before starts where the newest live block is, so a
        // second camera coming in turns with the first; with none, at `totals`.
        let start = self
            .cursors
            .iter()
            .flatten()
            .filter(|c| now.within_live_of(c.at))
            .max_by_key(|c| c.at)
            .map_or(totals, |c| c.given);
        let slot = self
            .cursors
            .iter()
            .position(Option::is_none)
            .or_else(|| (0..MOST_BLOCKS).min_by_key(|&i| self.cursors[i].map(|c| c.at)))
            .unwrap_or(0);
        self.cursors[slot] = Some(Cursor { block, at: now, given: totals });
        Handout::Given(Turn::between(start, totals))
    }

    /// The mouse was let go: nothing gathered up to `totals` is given.
    pub(super) fn clear(&mut self, totals: Totals) {
        for cursor in self.cursors.iter_mut().flatten() {
            cursor.given = totals;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn block(address: usize) -> Block {
        Block::new(address).expect("not null")
    }

    fn at(x: i64, y: i64) -> Totals {
        Totals { x, y }
    }

    fn given(dx: i32, dy: i32) -> Handout {
        Handout::Given(Turn { dx, dy })
    }

    #[test]
    fn every_block_gets_all_the_motion_since_its_own_last_call() {
        let (a, b) = (block(0x1000), block(0x2000));
        let mut look = Look::new();
        // The first block starts at the mouse: nothing yet.
        assert_eq!(look.take(a, Micros(1_000), at(10, 0)), given(0, 0));
        // A new block starts where the newest live one is: it turns by what came after.
        assert_eq!(look.take(b, Micros(1_500), at(10, -4)), given(0, -4));
        assert_eq!(look.take(a, Micros(34_000), at(30, 2)), given(20, 2));
        // 2 ms after a's call (a shared pool's latch window missed): b still gets its share.
        assert_eq!(look.take(b, Micros(36_000), at(35, 2)), given(25, 6));
        // ...and a gets all of its own: 0 + 20 + 20 = the 40 counts since its first call.
        assert_eq!(look.take(a, Micros(67_000), at(50, 2)), given(20, 0));
    }

    #[test]
    fn a_slow_frame_keeps_its_motion_and_a_menu_drops_it() {
        let a = block(0x1000);
        let mut look = Look::new();
        look.take(a, Micros(1), at(0, 0));
        // 200 ms frame (a busy card): all of it.
        assert_eq!(look.take(a, Micros(200_001), at(40, 0)), given(40, 0));
        // Two seconds in a menu: dropped, and counted from there on.
        assert_eq!(look.take(a, Micros(2_200_001), at(90, 0)), Handout::Dropped(Turn { dx: 50, dy: 0 }));
        assert_eq!(look.take(a, Micros(2_230_001), at(95, 0)), given(5, 0));
    }

    #[test]
    fn cleared_motion_is_given_to_nobody() {
        let (a, b) = (block(0x1000), block(0x2000));
        let mut look = Look::new();
        look.take(a, Micros(1), at(0, 0));
        look.take(b, Micros(2), at(0, 0));
        look.clear(at(100, 7));
        assert_eq!(look.take(a, Micros(30_000), at(101, 7)), given(1, 0));
        assert_eq!(look.take(b, Micros(30_001), at(101, 7)), given(1, 0));
    }

    #[test]
    fn a_fifth_block_takes_the_oldest_cursor_and_nothing_overflows() {
        let mut look = Look::new();
        for (i, t) in [(1, 10), (2, 20), (3, 30), (4, 40)] {
            look.take(block(i * 0x1000), Micros(t), at(0, 0));
        }
        look.take(block(0x9000), Micros(50), at(0, 0));
        assert!(look.cursors.iter().flatten().all(|c| c.block != block(0x1000)));
        assert!(look.cursors.iter().flatten().any(|c| c.block == block(0x9000)));
        // Totals far apart clamp to the widest turn rather than wrapping.
        let mut look = Look::new();
        look.take(block(0x1000), Micros(1), at(i64::MIN, 0));
        assert_eq!(look.take(block(0x1000), Micros(2), at(i64::MAX, 0)).turn().dx, i32::MAX);
    }

    #[test]
    fn a_null_block_is_no_block() {
        assert!(Block::new(0).is_none());
        assert!(Turn::NONE.is_none());
        assert_eq!(Handout::Dropped(Turn { dx: 3, dy: 3 }).turn(), Turn::NONE);
    }
}
