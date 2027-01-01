//! One sheet: its cells and everything that belongs to its look. Lengths are
//! whole numbers of 1/914400 inch (EMU), one point is 12700.
use crate::{chart::{Chart, Corner}, formula::Formula, place::{Area, At, COLUMNS, ROWS}, style::StyleId, style::Colour, value::Value};
use alloc::{boxed::Box, collections::BTreeMap, string::String, sync::Arc, vec::Vec};

/// Stays the same when sheets are renamed or moved.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SheetId(pub u32);

#[derive(Clone, Debug, Default)]
pub struct Cell {
    /// The result, if the cell has a formula
    pub value: Value,
    pub formula: Option<Box<Formula>>,
    pub style: StyleId,
    pub(crate) state: State,
}

/// Whether the result is right.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum State {
    #[default]
    Right,
    Old,
    /// Being calculated, waits for others
    Busy,
    /// Part of a circle that other programs repeat. It keeps its last result
    Kept,
}

impl State {
    pub(crate) fn is_due(self) -> bool {
        matches!(self, State::Old | State::Busy)
    }
}

impl Cell {
    /// Leaves only the digits that its format shows.
    pub(crate) fn round(&mut self, styles: &crate::style::Styles) {
        if let Value::Number(number) = &mut self.value {
            *number = libnumfmt::as_shown(*number, &styles.get(self.style).format);
        }
    }
    /// The result comes from the file or from before the last changes, because this program
    /// cannot calculate the formula.
    pub fn is_old(&self) -> bool {
        self.state == State::Kept || self.formula.as_ref().is_some_and(|f| f.frozen)
    }
    pub fn is_blank(&self) -> bool {
        self.value.is_empty() && self.formula.is_none()
    }
}

#[derive(Clone, Debug, Default)]
pub struct Row {
    /// By column, sorted
    pub(crate) cells: Vec<(u32, Cell)>,
    /// `None`: as high as the text needs
    pub height: Option<u32>,
    pub hidden: bool,
    /// Hidden by the filter, not by the user
    pub filtered: bool,
    /// Look of cells that do not exist
    pub style: Option<StyleId>,
    /// Depth of the outline, 0 to 7
    pub level: u8,
}

impl Row {
    pub fn cells(&self) -> &[(u32, Cell)] {
        &self.cells
    }
    pub fn get(&self, column: u32) -> Option<&Cell> {
        self.cells.binary_search_by_key(&column, |c| c.0).ok().map(|at| &self.cells[at].1)
    }
    /// The cells of some columns.
    pub fn between(&self, first: u32, last: u32) -> &[(u32, Cell)] {
        let from = self.cells.partition_point(|c| c.0 < first);
        let to = self.cells.partition_point(|c| c.0 <= last);
        &self.cells[from..to.max(from)]
    }
    pub(crate) fn cells_mut(&mut self) -> &mut [(u32, Cell)] {
        &mut self.cells
    }
    /// Gives the cells new columns, in the same order. `None` takes them away.
    pub(crate) fn move_cells(&mut self, there: &dyn Fn(u32) -> Option<u32>) {
        self.cells = core::mem::take(&mut self.cells).into_iter().filter_map(|(c, cell)| Some((there(c)?, cell))).collect();
    }
    pub(crate) fn entry(&mut self, column: u32) -> &mut Cell {
        // Files come from left to right
        let at = match self.cells.last() {
            Some(last) if last.0 < column => Err(self.cells.len()),
            None => Err(0),
            _ => self.cells.binary_search_by_key(&column, |c| c.0),
        };
        let at = at.unwrap_or_else(|at| {
            self.cells.insert(at, (column, Cell::default()));
            at
        });
        &mut self.cells[at].1
    }
    fn is_plain(&self) -> bool {
        self.cells.is_empty() && self.height.is_none() && !self.hidden && !self.filtered && self.style.is_none() && self.level == 0
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Column {
    /// `None`: the usual width
    pub width: Option<u32>,
    pub hidden: bool,
    pub style: Option<StyleId>,
    pub level: u8,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Test {
    /// Only these texts as shown in the cells, and empty cells if the flag is set
    OneOf(Vec<Arc<str>>, bool),
    /// One or two conditions, `true`: both must be met
    Compare(Vec<(Compare, Value)>, bool),
    /// The largest or smallest, as a number of rows or in percent
    Top { count: u32, largest: bool, percent: bool },
    Average { above: bool },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Compare {
    Equal,
    Not,
    Less,
    LessEqual,
    Greater,
    GreaterEqual,
    Begins,
    Ends,
    Contains,
    Lacks,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Filter {
    /// With the row of titles
    pub area: Area,
    /// Column inside the area, and what its cells must meet
    pub tests: BTreeMap<u32, Test>,
}

/// Formats that follow the values.
#[derive(Clone, Debug)]
pub struct Rule {
    pub areas: Vec<Area>,
    pub when: When,
    /// Only the set parts change the look of the cell
    pub look: Look,
    /// Lower numbers count first
    pub order: i32,
    pub stop: bool,
}

#[derive(Clone, Debug)]
pub enum When {
    /// `Between` and `Outside` have two formulas, the others one
    Is(Relation, Vec<Formula>),
    /// Written for the top left cell of the first area
    Formula(Formula),
    Text(Compare, Arc<str>),
    Top { count: u32, largest: bool, percent: bool },
    Average { above: bool },
    Twice,
    Once,
    /// Two or three colours, from the lowest to the highest value
    Scale(Vec<(Stop, Colour)>),
    Bar { low: Stop, high: Stop, colour: Colour },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Relation {
    Equal,
    Not,
    Less,
    LessEqual,
    Greater,
    GreaterEqual,
    Between,
    Outside,
}

#[derive(Clone, Debug)]
pub enum Stop {
    Lowest,
    Highest,
    Number(f64),
    Percent(f64),
    Percentile(f64),
    Formula(Formula),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Look {
    pub bold: Option<bool>,
    pub italic: Option<bool>,
    pub underline: Option<bool>,
    pub strike: Option<bool>,
    pub colour: Option<Colour>,
    pub fill: Option<Colour>,
    pub borders: Option<crate::style::Borders>,
    pub format: Option<Arc<str>>,
}

/// What may be typed into cells.
#[derive(Clone, Debug)]
pub struct Validation {
    pub areas: Vec<Area>,
    pub allow: Allow,
    pub empty_too: bool,
    /// `true` refuses, `false` only warns
    pub strict: bool,
    pub hint: Option<(String, String)>,
    pub refusal: Option<(String, String)>,
}

#[derive(Clone, Debug)]
pub enum Allow {
    List(Vec<Arc<str>>),
    ListFrom(Formula),
    Whole(Relation, Vec<Formula>),
    Decimal(Relation, Vec<Formula>),
    Date(Relation, Vec<Formula>),
    Time(Relation, Vec<Formula>),
    Length(Relation, Vec<Formula>),
    Formula(Formula),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Paper {
    /// Points, upright
    pub size: (f64, f64),
    pub landscape: bool,
    /// Left, top, right, bottom in points
    pub margins: [f64; 4],
    /// In percent, when the sheet is not fitted
    pub scale: u16,
    /// Pages across and down, 0 is as many as needed
    pub fit: Option<(u16, u16)>,
    pub area: Option<Area>,
    pub repeat_rows: Option<(u32, u32)>,
    pub repeat_columns: Option<(u32, u32)>,
    pub grid: bool,
    pub headings: bool,
    /// Left, middle, right, with codes such as `&P` of XLSX files
    pub header: [String; 3],
    pub footer: [String; 3],
}

impl Default for Paper {
    fn default() -> Self {
        Paper {
            size: (595.28, 841.89),
            landscape: false,
            margins: [50.4, 54.0, 50.4, 54.0],
            scale: 100,
            fit: None,
            area: None,
            repeat_rows: None,
            repeat_columns: None,
            grid: false,
            headings: false,
            header: Default::default(),
            footer: Default::default(),
        }
    }
}

/// Something of a file that anyCal does not know. The same format writes it back,
/// each other one names it as a loss.
#[derive(Clone, Debug, PartialEq)]
pub struct Kept {
    /// `xlsx`, `ods`
    pub format: &'static str,
    /// Name inside the file, only its reader and writer understand it
    pub name: String,
    pub data: Arc<[u8]>,
}

#[derive(Clone, Debug)]
pub struct Sheet {
    id: SheetId,
    pub(crate) name: String,
    rows: BTreeMap<u32, Row>,
    /// Columns that differ from the usual ones
    pub columns: BTreeMap<u32, Column>,
    /// Look of all columns from this one to the end
    pub rest: Option<(u32, Column)>,
    pub usual_width: u32,
    pub usual_height: u32,
    pub merged: Vec<Area>,
    /// Rows and columns that stay in place when scrolling
    pub frozen: (u32, u32),
    pub hidden: bool,
    /// Can only be shown again by a program
    pub very_hidden: bool,
    pub tab: Option<Colour>,
    pub grid: bool,
    pub zoom: u16,
    pub right_to_left: bool,
    pub filter: Option<Filter>,
    pub rules: Vec<Rule>,
    pub validations: Vec<Validation>,
    pub charts: Vec<Chart>,
    pub pictures: Vec<crate::picture::Picture>,
    pub pivots: Vec<crate::pivot::Placed>,
    /// Author and text
    pub notes: BTreeMap<At, (String, String)>,
    pub links: BTreeMap<At, String>,
    /// Texts with several looks: from which byte on which font counts. A new value ends it
    pub runs: BTreeMap<At, Vec<(u32, crate::style::Font)>>,
    pub paper: Paper,
    pub protected: bool,
    /// The selected cells, for the file
    pub selected: Area,
    pub kept: Vec<Kept>,
}

impl Sheet {
    pub(crate) fn new(id: SheetId, name: String) -> Self {
        Sheet {
            id,
            name,
            rows: BTreeMap::new(),
            columns: BTreeMap::new(),
            rest: None,
            usual_width: 609_600,
            usual_height: 190_500,
            merged: Vec::new(),
            frozen: (0, 0),
            hidden: false,
            very_hidden: false,
            tab: None,
            grid: true,
            zoom: 100,
            right_to_left: false,
            filter: None,
            rules: Vec::new(),
            validations: Vec::new(),
            charts: Vec::new(),
            pictures: Vec::new(),
            pivots: Vec::new(),
            notes: BTreeMap::new(),
            links: BTreeMap::new(),
            runs: BTreeMap::new(),
            paper: Paper::default(),
            protected: false,
            selected: Area::cell(At::new(0, 0)),
            kept: Vec::new(),
        }
    }
    pub fn id(&self) -> SheetId {
        self.id
    }
    pub fn name(&self) -> &str {
        &self.name
    }
    pub fn cell(&self, at: At) -> Option<&Cell> {
        self.rows.get(&at.row)?.get(at.column)
    }
    pub fn value(&self, at: At) -> &Value {
        const EMPTY: &Value = &Value::Empty;
        self.cell(at).map_or(EMPTY, |c| &c.value)
    }
    /// For readers of files and the core. Everything else changes cells through the workbook, which
    /// calculates again and can undo it.
    pub fn cell_mut(&mut self, at: At) -> &mut Cell {
        debug_assert!(at.inside());
        self.rows.entry(at.row).or_default().entry(at.column)
    }
    pub(crate) fn existing(&mut self, at: At) -> Option<&mut Cell> {
        let row = self.rows.get_mut(&at.row)?;
        let place = row.cells.binary_search_by_key(&at.column, |c| c.0).ok()?;
        Some(&mut row.cells[place].1)
    }
    pub(crate) fn take(&mut self, at: At) -> Option<Cell> {
        let row = self.rows.get_mut(&at.row)?;
        let place = row.cells.binary_search_by_key(&at.column, |c| c.0).ok()?;
        let cell = row.cells.remove(place).1;
        if row.is_plain() {
            self.rows.remove(&at.row);
        }
        Some(cell)
    }
    /// Everything but the cells, to put it back later.
    pub(crate) fn frame(&self) -> Sheet {
        let rows = self.rows.iter().filter_map(|(n, r)| Some(r.bare()).filter(|r| !r.is_plain()).map(|r| (*n, r))).collect();
        Sheet {
            id: self.id,
            name: self.name.clone(),
            rows,
            columns: self.columns.clone(),
            rest: self.rest.clone(),
            merged: self.merged.clone(),
            filter: self.filter.clone(),
            rules: self.rules.clone(),
            validations: self.validations.clone(),
            charts: self.charts.clone(),
            pictures: self.pictures.clone(),
            pivots: self.pivots.clone(),
            notes: self.notes.clone(),
            links: self.links.clone(),
            runs: self.runs.clone(),
            paper: self.paper.clone(),
            kept: self.kept.clone(),
            ..*self
        }
    }
    /// Takes everything but the cells from a [`Sheet::frame`]. Returns the rows that are
    /// hidden or shown by that.
    pub(crate) fn put_frame(&mut self, frame: Sheet) -> Option<Area> {
        let hidden = |s: &Sheet| s.rows.iter().filter(|r| r.1.hidden || r.1.filtered).map(|r| *r.0).collect::<alloc::collections::BTreeSet<u32>>();
        let (before, after) = (hidden(self), hidden(&frame));
        let mut rows = core::mem::take(&mut self.rows);
        *self = frame;
        rows.iter_mut().for_each(|(_, r)| *r = Row { cells: core::mem::take(&mut r.cells), ..Row::default() });
        rows.retain(|_, r| !r.cells.is_empty());
        for (n, bare) in core::mem::take(&mut self.rows) {
            let row = rows.entry(n).or_default();
            *row = Row { cells: core::mem::take(&mut row.cells), ..bare };
        }
        self.rows = rows;
        let changed = || before.symmetric_difference(&after).copied();
        Some(Area::new(At::new(changed().min()?, 0), At::new(changed().max()?, crate::place::COLUMNS - 1)))
    }
    pub fn row(&self, row: u32) -> Option<&Row> {
        self.rows.get(&row)
    }
    pub fn row_mut(&mut self, row: u32) -> &mut Row {
        self.rows.entry(row).or_default()
    }
    /// All rows that differ from an empty one.
    pub fn rows(&self) -> impl DoubleEndedIterator<Item = (u32, &Row)> {
        self.rows.iter().map(|(&n, r)| (n, r))
    }
    pub(crate) fn rows_mut(&mut self) -> &mut BTreeMap<u32, Row> {
        &mut self.rows
    }
    /// The cells that exist inside an area, row by row.
    pub fn cells(&self, area: Area) -> impl Iterator<Item = (At, &Cell)> {
        self.rows
            .range(area.first.row..=area.last.row)
            .flat_map(move |(&row, r)| r.between(area.first.column, area.last.column).iter().map(move |(column, cell)| (At::new(row, *column), cell)))
    }
    pub fn column(&self, column: u32) -> Option<&Column> {
        self.columns.get(&column).or_else(|| self.rest.as_ref().filter(|r| column >= r.0).map(|r| &r.1))
    }
    /// The style that counts for a cell, also for one that does not exist.
    pub fn style(&self, at: At) -> StyleId {
        let row = self.rows.get(&at.row);
        if let Some(cell) = row.and_then(|r| r.get(at.column)) {
            return cell.style;
        }
        row.and_then(|r| r.style).or_else(|| self.column(at.column).and_then(|c| c.style)).unwrap_or_default()
    }
    /// 0 when hidden.
    pub fn width(&self, column: u32) -> u32 {
        match self.column(column) {
            Some(c) if c.hidden => 0,
            Some(c) => c.width.unwrap_or(self.usual_width),
            None => self.usual_width,
        }
    }
    /// What is seen of a row, in EMU.
    pub fn height(&self, row: u32) -> u32 {
        self.rows.get(&row).map_or(self.usual_height, |r| self.height_of(r))
    }
    fn height_of(&self, row: &Row) -> u32 {
        if row.hidden || row.filtered { 0 } else { row.height.unwrap_or(self.usual_height) }
    }
    /// How far a place is from the corner of the sheet, in EMU.
    fn far(&self, corner: &Corner) -> (u64, u64) {
        let across = (0..corner.at.column).map(|c| self.width(c) as u64).sum::<u64>();
        let known = self.rows.range(..corner.at.row);
        let (count, sum) = known.fold((0, 0), |(count, sum), (_, r)| (count + 1, sum + self.height_of(r) as u64));
        let down = sum + (corner.at.row as u64 - count) * self.usual_height as u64;
        (across + corner.right.min(self.width(corner.at.column)) as u64, down + corner.down.min(self.height(corner.at.row)) as u64)
    }
    /// How far one place is right of and below another one, in EMU.
    pub fn distance(&self, first: &Corner, last: &Corner) -> (u32, u32) {
        let (a, b) = (self.far(first), self.far(last));
        let one = |a: u64, b: u64| b.saturating_sub(a).min(u32::MAX as u64) as u32;
        (one(a.0, b.0), one(a.1, b.1))
    }
    /// The place that is so far to the right and below, in EMU.
    pub fn moved(&self, from: &Corner, by: (u32, u32)) -> Corner {
        let mut at = from.at;
        let (mut right, mut down) = (by.0.saturating_add(from.right), by.1.saturating_add(from.down));
        while at.column + 1 < COLUMNS && right >= self.width(at.column).max(1) {
            right -= self.width(at.column);
            at.column += 1;
        }
        // Rows that nobody changed are all alike, a sheet has a million of them
        let mut known = self.rows.range(at.row..);
        while at.row + 1 < ROWS {
            let next = known.next();
            let gap = next.map_or(ROWS - 1, |(row, _)| *row) - at.row;
            let fit = down.checked_div(self.usual_height).unwrap_or(if down > 0 { gap } else { 0 }).min(gap);
            at.row += fit;
            down -= fit * self.usual_height;
            let Some((_, row)) = next.filter(|_| fit == gap && at.row + 1 < ROWS) else { break };
            let height = self.height_of(row);
            if down < height.max(1) {
                break;
            }
            down -= height;
            at.row += 1;
        }
        Corner { at, right, down }
    }
    /// The smallest area with every cell that holds something. `None` for an empty sheet.
    pub fn used(&self) -> Option<Area> {
        let mut used: Option<Area> = None;
        for (&row, r) in &self.rows {
            let mut filled = r.cells.iter().filter(|c| !c.1.is_blank()).map(|c| c.0);
            if let Some(first) = filled.next() {
                let here = Area::new(At::new(row, first), At::new(row, filled.last().unwrap_or(first)));
                used = Some(used.map_or(here, |u| u.with(&here)));
            }
        }
        used
    }
    pub fn merged_at(&self, at: At) -> Option<Area> {
        self.merged.iter().copied().find(|m| m.contains(at))
    }
}
