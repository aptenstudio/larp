//! The blocks of the title's memory one menu frame read (`super::Walk`).

use super::Ui;

/// Size of a block read at once (aligned: never across a page, so it reads
/// exactly when any field in it does).
pub const BLOCK: usize = 256;
const BLOCKS: usize = 32;

/// The blocks one frame read (each checked read is a system call; a walk
/// reads the same objects' fields again and again). Direct-mapped. Only the
/// walk's reads come from here; what is checked right before a write
/// (`item_still_there`) is read again.
pub struct Blocks {
    at: [usize; BLOCKS],
    data: [[u8; BLOCK]; BLOCKS],
}

impl Blocks {
    pub fn new() -> Blocks {
        Blocks {
            at: [usize::MAX; BLOCKS],
            data: [[0; BLOCK]; BLOCKS],
        }
    }

    /// `out` from the block at `base` (read if not yet), `off` bytes in;
    /// false when the block can't be read whole.
    pub fn read<U: Ui>(&mut self, ui: &U, base: usize, off: usize, out: &mut [u8]) -> bool {
        let i = base / BLOCK % BLOCKS;
        if self.at[i] != base {
            if !ui.read(base, &mut self.data[i]) {
                self.at[i] = usize::MAX;
                return false;
            }
            self.at[i] = base;
        }
        out.copy_from_slice(&self.data[i][off..off + out.len()]);
        true
    }
}
