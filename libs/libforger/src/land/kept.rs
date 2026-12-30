//! Chunks that stay as an older game made them, because people changed
//! something there or somebody or something of theirs is near. Everywhere else
//! the ground closes over narrow holes, see `land/dell.rs`.

use alloc::collections::BTreeSet;
use alloc::vec::Vec;

/// Chunks around whatever people changed.
const NEAR: i32 = 1;
/// Chunks around people and what is theirs.
const HOME: i32 = 4;
/// Chunks around somebody below the ground, who needs the way out.
const CAVE: i32 = 12;
/// Longest row, and most chunks of a world that came through the network.
const ROW: i32 = 4096;
const MOST: usize = 1 << 21;
/// No chunk is farther away.
const FAR: u32 = 1 << 16;

/// Rows of chunks: the first one and how many follow along x.
pub type Rows = Vec<[i32; 3]>;

#[derive(Clone, Default)]
pub struct Kept(BTreeSet<(i32, i32)>, u32);

impl Kept {
    pub fn holds(&self, cx: i32, cz: i32) -> bool {
        self.0.contains(&(cz, cx))
    }

    fn around(&mut self, [x, z]: [i32; 2], far: i32) {
        let near = |v: i32| (v >> 4) - far..=(v >> 4) + far;
        self.0.extend(near(z).flat_map(|cz| near(x).map(move |cx| (cz, cx))));
    }

    /// The chunks of a square from this one on, each a row of its own.
    pub fn within(&self, [x, z]: [i32; 2], side: i32) -> Rows {
        (z..z + side).flat_map(|cz| self.0.range((cz, x)..(cz, x + side)).map(|&(cz, cx)| [cx, cz, 1])).collect()
    }

    /// Columns of what people changed.
    pub fn changed(&mut self, columns: impl Iterator<Item = [i32; 2]>) {
        let mut last = None;
        for c in columns {
            // Most of them follow one another in the same chunk.
            if last.replace(c.map(|v| v >> 4)) != last {
                self.around(c, NEAR);
            }
        }
    }

    /// Where somebody is or has something.
    pub fn lived(&mut self, at: [i32; 2], below: bool) {
        self.around(at, if below { CAVE } else { HOME });
    }

    pub fn rows(&self) -> Rows {
        let mut rows: Rows = Vec::new();
        for &(cz, cx) in &self.0 {
            match rows.last_mut() {
                Some([x, z, n]) if *z == cz && *x + *n == cx && *n < ROW => *n += 1,
                _ => rows.push([cx, cz, 1]),
            }
        }
        rows
    }

    /// Leaves out what cannot be.
    pub fn of(rows: &[[i32; 3]]) -> Self {
        let mut all = Self::default();
        for &[x, z, n] in rows {
            if x.unsigned_abs() <= FAR && z.unsigned_abs() <= FAR && (1..=ROW).contains(&n) && all.0.len() < MOST {
                all.0.extend((x..x + n).map(|x| (z, x)));
            }
        }
        all.1 = all.0.iter().fold(all.0.len() as u32, |sum, &(z, x)| (sum ^ z as u32 ^ (x as u32).rotate_left(16)).wrapping_mul(0x9E37_79B1).rotate_left(7));
        all
    }

    /// A number that differs with the chunks, for those that came as rows.
    pub fn mark(&self) -> u32 {
        self.1
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_give_the_same_chunks_again() {
        let mut kept = Kept::default();
        kept.changed([[5, 5], [6, 5], [-900, 40]].into_iter());
        kept.lived([300, -300], false);
        kept.lived([-5000, 12], true);
        let rows = kept.rows();
        assert!(rows.len() < 60);
        let again = Kept::of(&rows);
        assert_eq!(again.0, kept.0);
        assert!(again.holds(-1, 1) && again.holds(-57, 2) && again.holds(18 + 4, -19) && again.holds(-313 - 12, 12) && !again.holds(8, 8));
        assert!(Kept::of(&[[0, 0, -4], [i32::MAX, 0, 9], [i32::MIN, 3, 9], [0, 0, i32::MAX]]).0.is_empty());
    }

    #[test]
    fn the_mark_differs_with_the_chunk_in_the_middle_of_the_world() {
        let all = |columns: &[[i32; 2]]| {
            let mut kept = Kept::default();
            kept.changed(columns.iter().copied());
            Kept::of(&kept.rows())
        };
        let (without, with) = (all(&[[32, 16], [16, 32]]), all(&[[32, 16], [16, 32], [16, 16]]));
        assert!(!without.holds(0, 0) && with.holds(0, 0) && with.0.len() == without.0.len() + 1);
        assert_ne!(without.mark(), with.mark());
        assert_eq!(with.mark(), all(&[[16, 16], [16, 32], [32, 16]]).mark());
        assert_eq!(all(&[]).mark(), Kept::default().mark());
    }
}
