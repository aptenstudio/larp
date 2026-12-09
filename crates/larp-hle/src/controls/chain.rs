//! A section chain: the sections asked for a key, front first. larp's own
//! (truekeys builds a list per lookup); fixed size, so the per-frame step
//! allocates nothing.

/// The sections asked for a key, in order (indexes into `Config::sections`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Chain {
    at: [u16; Chain::MAX],
    n: usize,
}

impl Chain {
    pub const MAX: usize = 16;

    pub fn as_slice(&self) -> &[u16] {
        &self.at[..self.n]
    }

    pub(super) fn contains(&self, i: usize) -> bool {
        self.as_slice().iter().any(|&c| usize::from(c) == i)
    }

    pub(super) fn push(&mut self, i: usize) {
        if self.n < Self::MAX {
            self.at[self.n] = i as u16;
            self.n += 1;
        }
    }

    /// `i` first (moved there if it was further down); the last drops out when full.
    pub fn put_front(&mut self, i: usize) {
        if let Some(p) = self.as_slice().iter().position(|&c| usize::from(c) == i) {
            self.at.copy_within(p + 1..self.n, p);
            self.n -= 1;
        }
        let n = self.n.min(Self::MAX - 1);
        self.at.copy_within(0..n, 1);
        self.at[0] = i as u16;
        self.n = n + 1;
    }
}
