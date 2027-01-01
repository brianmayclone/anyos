//! Where the tiles of a grid stand, in logical units.

pub const WIDTH: u32 = 168;
/// Height of the picture, the name follows below.
pub const PICTURE: u32 = 105;
pub const NAME_GAP: u32 = 6;
pub const NAME: u32 = 18;
const HEIGHT: u32 = PICTURE + NAME_GAP + NAME;
const GAP: u32 = 22;
/// Room for the focus ring and the shadow of a dragged tile.
const EDGE: u32 = 6;
const COLUMNS: u32 = 4;

#[derive(Clone, Copy)]
pub struct Places {
    columns: usize,
    left: i32,
}

impl Places {
    /// The columns that fit, in the middle of the width.
    pub fn new(width: u32) -> Self {
        let columns = ((width.saturating_sub(2 * EDGE) + GAP) / (WIDTH + GAP)).clamp(1, COLUMNS);
        let used = columns * (WIDTH + GAP) - GAP;
        Self { columns: columns as usize, left: (width as i32 - used as i32).max(0) / 2 }
    }

    pub fn height(&self, cells: usize) -> u32 {
        let rows = cells.div_ceil(self.columns) as u32;
        rows * (HEIGHT + GAP) - GAP.min(rows * GAP) + 2 * EDGE
    }

    pub fn cell(&self, cell: usize) -> (i32, i32) {
        let (column, row) = (cell % self.columns, cell / self.columns);
        (self.left + (column as u32 * (WIDTH + GAP)) as i32, (EDGE + row as u32 * (HEIGHT + GAP)) as i32)
    }

    pub fn hit(&self, x: i32, y: i32, cells: usize) -> Option<usize> {
        (0..cells).find(|&cell| {
            let (left, top) = self.cell(cell);
            (left..left + WIDTH as i32).contains(&x) && (top..top + HEIGHT as i32).contains(&y)
        })
    }

    /// The cell whose middle is closest, for a tile that is dropped anywhere.
    pub fn nearest(&self, x: i32, y: i32, cells: usize) -> usize {
        (0..cells).min_by_key(|&cell| {
            let (left, top) = self.cell(cell);
            let (dx, dy) = ((left + WIDTH as i32 / 2 - x) as i64, (top + HEIGHT as i32 / 2 - y) as i64);
            dx * dx + dy * dy
        }).unwrap_or(0)
    }

    /// The cell above or below. A short last row is reached at its end.
    pub fn beside(&self, cell: usize, down: bool, cells: usize) -> usize {
        if !down {
            return cell.checked_sub(self.columns).unwrap_or(cell);
        }
        let last_row = (cells - 1) / self.columns;
        if cell / self.columns == last_row { cell } else { (cell + self.columns).min(cells - 1) }
    }
}
