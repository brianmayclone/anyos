//! Some cells of a sheet as one picture, for a table inside a document.
use crate::{frame::{Frame, Letters}, paint::{paint, Extras, Source}, pages::{extent, PAPER}, view::View, Axis};
use alloc::{borrow::Cow, vec, vec::Vec};
use libsheet::{style::Styles, Area, At, Sheet};

/// Twice as fine as a usual display.
const PERCENT: u32 = 200;
/// The longest side in pixels, 15 inches. What is behind it would not fit on a page.
const MOST: i64 = 3000;

pub struct Part {
    view: View,
    /// The cells that are shown
    pub area: Area,
}

impl Part {
    /// `None` shows everything that is filled. Cells that do not fit are left out.
    pub fn new(sheet: &Sheet, styles: &Styles, area: Option<Area>, letters: &dyn Letters) -> Part {
        let mut view = View::new(sheet, styles, PERCENT, false, letters);
        view.frozen = (0, 0);
        let area = area.or_else(|| filled(sheet, styles, letters)).unwrap_or(Area::new(At::new(0, 0), At::new(4, 2)));
        let last = |axis: &Axis, first: u32, last: u32| {
            let end = axis.at(axis.start(first) + MOST);
            // The one at the limit is not whole
            if end > last { last } else { end.saturating_sub(1).max(first) }
        };
        let end = At::new(last(&view.down, area.first.row, area.last.row), last(&view.across, area.first.column, area.last.column));
        let area = Area { first: area.first, last: end };
        let long = |axis: &Axis, first: u32, last: u32| (axis.start(last + 1) - axis.start(first)).clamp(1, MOST) as i32;
        view.scroll = (view.across.start(area.first.column), view.down.start(area.first.row));
        view.size = (long(&view.across, area.first.column, area.last.column), long(&view.down, area.first.row, area.last.row));
        Part { view, area }
    }
    /// Width and height in pixels.
    pub fn size(&self) -> (i32, i32) {
        self.view.size
    }
    /// The same in EMU.
    pub fn emu(&self) -> (u32, u32) {
        (self.view.emu(self.view.size.0), self.view.emu(self.view.size.1))
    }
    /// Pixels as 0xRRGGBB. `shown` has the charts and pictures of the sheet.
    pub fn paint(&self, sheet: &Sheet, styles: &Styles, source: &dyn Source, shown: &Extras, letters: &dyn Letters) -> Vec<u32> {
        let (width, height) = self.view.size;
        let mut sheet = Cow::Borrowed(sheet);
        if sheet.filter.is_some() {
            // Nobody can press its buttons in a document
            sheet.to_mut().filter = None;
        }
        let mut pixels = vec![PAPER.paper; width as usize * height as usize];
        paint(&mut Frame::new(&mut pixels, width, height, letters), &self.view, &sheet, styles, source, &PAPER, shown);
        pixels
    }
}

/// The cells with content, colours, lines, charts and pictures.
pub fn filled(sheet: &Sheet, styles: &Styles, letters: &dyn Letters) -> Option<Area> {
    extent(sheet, &View::new(sheet, styles, 100, false, letters), styles, letters)
}
