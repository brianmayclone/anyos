//! Positions are logical, measured in cells from the top right of the
//! usable desktop. Keep the saved slot when a smaller display forces reflow.
use alloc::{string::String, vec::Vec};
pub const WIDTH: u32 = 108;
pub const HEIGHT: u32 = 102;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Slot(u32, u32);

#[derive(Clone, Copy, Eq, PartialEq)]
pub struct Grid {
    right: u32,
    top: u32,
    cols: u32,
    rows: u32,
}

impl Grid {
    pub fn new((x, y, w, h): (u32, u32, u32, u32)) -> Self {
        let inset = 10;
        Self {
            right: (x + w).saturating_sub(inset),
            top: y + inset,
            cols: (w.saturating_sub(inset * 2) / WIDTH).max(1),
            rows: (h.saturating_sub(inset * 2) / HEIGHT).max(1),
        }
    }
    pub fn at(self, x: i32, y: i32) -> Slot {
        let col = self.right.saturating_sub(x.max(0) as u32) / WIDTH;
        let row = (y.max(0) as u32).saturating_sub(self.top) / HEIGHT;
        Slot(col.min(self.cols - 1), row.min(self.rows - 1))
    }
    pub fn origin(self, slot: Slot) -> (i32, i32) {
        (
            self.right.saturating_sub((slot.0 + 1) * WIDTH) as i32,
            (self.top + slot.1 * HEIGHT) as i32,
        )
    }
    pub fn arrange(self, paths: &[&str], prefs: &Positions) -> Vec<Option<Slot>> {
        let mut result = alloc::vec![None;paths.len()];
        // Give the most recently moved icon priority after a conflict.
        for (path, slot) in prefs.0.iter().rev() {
            if slot.0 < self.cols && slot.1 < self.rows && !result.contains(&Some(*slot)) {
                if let Some(idx) = paths.iter().position(|&p| p == path) {
                    result[idx] = Some(*slot);
                }
            }
        }
        let fixed: Vec<_> = result.iter().filter_map(|s| *s).collect();
        let mut free = (0..self.cols)
            .flat_map(|x| (0..self.rows).map(move |y| Slot(x, y)))
            .filter(|slot| !fixed.contains(slot));
        for next in &mut result {
            if next.is_none() {
                *next = free.next();
            }
        }
        result
    }
}

#[derive(Default)]
pub struct Positions(Vec<(String, Slot)>);
impl Positions {
    pub fn place(&mut self, path: &str, slot: Slot) {
        self.0.retain(|(p, s)| p != path && *s != slot);
        self.0.push((String::from(path), slot));
    }
    // ConfD tokenizes requests on whitespace. Hex keeps arbitrary UTF-8
    // filenames and tabs intact through the line protocol and database.
    pub fn load(text: &str) -> Self {
        let mut entries = Self::default();
        for line in text.lines() {
            let mut fields = line.splitn(3, ',');
            let Some(x) = fields.next().and_then(|v| v.parse().ok()) else {
                continue;
            };
            let Some(y) = fields.next().and_then(|v| v.parse().ok()) else {
                continue;
            };
            let Some(path) = fields
                .next()
                .filter(|s| s.is_ascii() && s.len() % 2 == 0 && s.len() <= 510)
            else {
                continue;
            };
            let bytes: Result<Vec<_>, _> = (0..path.len())
                .step_by(2)
                .map(|i| u8::from_str_radix(&path[i..i + 2], 16))
                .collect();
            if let Some(path) = bytes
                .ok()
                .and_then(|b| String::from_utf8(b).ok())
                .filter(|p| p.starts_with('/'))
            {
                entries.place(&path, Slot(x, y));
            }
        }
        entries
    }
    pub fn save(&self) -> String {
        use core::fmt::Write;
        let mut text = String::new();
        // Keep the most recent placements within the request limit, even
        // after many disconnected drives or renamed files.
        for (path, slot) in self.0.iter().rev() {
            if text.len() + 2 * path.len() + 32 > 60000 {
                break;
            }
            let _ = write!(text, "{},{},", slot.0, slot.1);
            for b in path.bytes() {
                let _ = write!(text, "{:02x}", b);
            }
            text.push('\n');
        }
        text
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn positions_survive_mount_loss_and_resolution_change() {
        let mut state = Positions::default();
        let wide = Grid::new((0, 24, 1280, 920));
        let slot = wide.at(500, 500);
        state.place("/Volumes/disk2", slot);
        let state = Positions::load(&state.save());
        let paths = ["/", "/Volumes/disk2", "/Desktop/report"];
        let narrow = Grid::new((0, 24, 640, 390));
        assert_ne!(narrow.arrange(&paths, &state)[1], Some(slot));
        assert_eq!(wide.arrange(&paths, &state)[1], Some(slot));
        assert_eq!(
            wide.arrange(&["/", "/Desktop/report"], &state)[1],
            Some(Slot(0, 1))
        );
        assert_eq!(wide.origin(Slot(0, 0)), (1162, 34));
    }
    #[test]
    fn unicode_roundtrip() {
        let mut state = Positions::default();
        state.place("/Desktop/März 2026 𐌰.txt", Slot(1, 3));
        assert_eq!(Positions::load(&state.save()).0, state.0);
    }
    #[test]
    fn collisions_and_overflow_never_overlap() {
        let grid = Grid::new((0, 24, 140, 240));
        let state = Positions::load("invalid\n0,0,2f\n0,0,2f646f63\n");
        assert_eq!(
            grid.arrange(&["/", "/doc", "/other"], &state),
            [Some(Slot(0, 1)), Some(Slot(0, 0)), None]
        );
    }
}
