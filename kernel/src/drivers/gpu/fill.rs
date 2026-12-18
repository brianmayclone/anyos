//! Offscreen BGRA8 fill through the active adapter's validated compute queue.
//! Keep display scanout and untrusted address spaces outside the job.
use alloc::vec::Vec;
use libgpu_abi::{grid, Grid};

pub(crate) struct Fill {
    start: usize,
    pitch: usize,
    width: usize,
    rows: usize,
}

impl Fill {
    pub fn new(pitch: u32, height: u32, [left, top, right, bottom]: [u32; 4]) -> Option<Self> {
        // Negative signed coordinates arrive as large unsigned values.
        if pitch % 4 != 0
            || left >= right
            || top >= bottom
            || right > pitch / 4
            || bottom > height
            || pitch.checked_mul(height)? as usize > grid::MAX_BYTES
        {
            return None;
        }
        Some(Self {
            start: (top * pitch + left * 4) as usize,
            pitch: pitch as usize,
            width: ((right - left) * 4) as usize,
            rows: (bottom - top) as usize,
        })
    }

    pub fn render(
        &self,
        bgra: u32,
        dispatch: impl FnOnce(Grid<'_>, &mut [u8]) -> bool,
        mut publish: impl FnMut(usize, &[u8]) -> bool,
    ) -> bool {
        // One invocation writes one pixel. Pad only the private staging
        // buffer, never the caller's row or the final destination.
        let len = self.rows * self.width;
        let groups = len.div_ceil(256 * 4);
        let code = [grid::MAGIC, 256, 2, grid::LITERAL, bgra];
        let Some(job) = Grid::parse(&code, groups as u32, grid::MAX_BYTES) else {
            return false;
        };
        let mut data = Vec::new();
        if data.try_reserve_exact(job.bytes()).is_err() {
            return false;
        }
        data.resize(job.bytes(), 0);
        if !dispatch(job, &mut data) {
            return false;
        }
        if self.width == self.pitch {
            return publish(self.start, &data[..len]);
        }
        data[..len]
            .chunks_exact(self.width)
            .enumerate()
            .all(|(i, row)| publish(self.start + i * self.pitch, row))
    }
}
