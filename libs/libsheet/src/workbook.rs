//! A whole workbook and the ways to fill it.
use crate::{calc::Links, formula::{self, Formula, Grammar}, place::{Area, At}, sheet::{Kept, Sheet, SheetId}, style::{StyleId, Styles}, value::Value};
use alloc::{boxed::Box, string::String, vec::Vec};

/// A name for cells or a formula, such as `VAT`.
#[derive(Clone, Debug)]
pub struct Name {
    pub name: String,
    /// Only known in this sheet
    pub sheet: Option<SheetId>,
    pub formula: Formula,
    pub hidden: bool,
}

/// Formulas that wait for themselves are repeated until they hardly change any more.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Repeats {
    pub most: u32,
    /// Smaller changes end it
    pub change: f64,
}
impl Default for Repeats {
    fn default() -> Self {
        Repeats { most: 100, change: 0.001 }
    }
}

#[derive(Clone, Debug)]
pub struct Workbook {
    pub(crate) sheets: Vec<Sheet>,
    next: u32,
    pub styles: Styles,
    pub names: Vec<Name>,
    /// Days are counted from 1904 instead of 1899
    pub from_1904: bool,
    /// Circles of formulas are wanted. Their results stay as they were, see [`crate::sheet::Cell::is_old`]
    pub repeats: Option<Repeats>,
    /// Calculates with the numbers that are shown, not with their hidden digits
    pub as_shown: bool,
    /// Place of the visible sheet
    pub active: usize,
    pub kept: Vec<Kept>,
    pub(crate) links: Links,
    /// The current time as a number of a sheet. The program sets it before it calculates.
    pub now: f64,
    /// A reader has calculated everything, before the program could set the time and the language
    early: bool,
    /// For RAND. The program sets it once.
    pub seed: u64,
    /// For texts that become numbers and the other way. The program sets it to the language of the user.
    pub locale: &'static libnumfmt::Locale,
}

impl Default for Workbook {
    fn default() -> Self {
        Self::new()
    }
}

impl Workbook {
    /// Without a sheet.
    pub fn new() -> Self {
        Workbook {
            sheets: Vec::new(),
            next: 1,
            styles: Styles::default(),
            names: Vec::new(),
            from_1904: false,
            repeats: None,
            as_shown: false,
            active: 0,
            kept: Vec::new(),
            links: Links::default(),
            now: 0.0,
            early: false,
            seed: 1,
            locale: libnumfmt::Locale::of("en"),
        }
    }
    pub fn sheets(&self) -> &[Sheet] {
        &self.sheets
    }
    pub fn sheet(&self, id: SheetId) -> Option<&Sheet> {
        self.sheets.iter().find(|s| s.id() == id)
    }
    pub fn sheet_mut(&mut self, id: SheetId) -> Option<&mut Sheet> {
        self.sheets.iter_mut().find(|s| s.id() == id)
    }
    /// Upper and lower case are the same in names of sheets.
    pub fn sheet_named(&self, name: &str) -> Option<&Sheet> {
        self.sheets.iter().find(|s| same_name(&s.name, name))
    }
    /// Changes the order without anything else. For readers.
    pub fn sheets_mut(&mut self) -> &mut [Sheet] {
        &mut self.sheets
    }
    /// Whether a sheet may have this name. Another sheet with it is not checked.
    pub fn name_fits(name: &str) -> bool {
        !name.is_empty() && name.encode_utf16().count() <= 31 && !name.contains(['[', ']', ':', '*', '?', '/', '\\']) && !name.starts_with('\'') && !name.ends_with('\'')
    }
    /// Adds a sheet at the end. `None` if the name is not allowed or taken.
    pub fn add_sheet(&mut self, name: &str) -> Option<SheetId> {
        if !Self::name_fits(name) || self.sheet_named(name).is_some() {
            return None;
        }
        let id = SheetId(self.next);
        self.next += 1;
        self.sheets.push(Sheet::new(id, String::from(name)));
        Some(id)
    }

    /// Puts a value into a cell without calculating. For readers.
    pub fn load_value(&mut self, sheet: SheetId, at: At, value: Value, style: StyleId) {
        if let Some(sheet) = self.sheet_mut(sheet).filter(|_| at.inside()) {
            let cell = sheet.cell_mut(at);
            (cell.value, cell.style) = (value, style);
        }
    }
    /// Puts a formula with its stored result into a cell. All sheets must exist before, so
    /// that the formula finds them. A formula that cannot be read or calculated keeps
    /// its text and the stored result. For readers.
    pub fn load_formula(&mut self, sheet: SheetId, at: At, text: &str, grammar: Grammar, stored: Value, style: StyleId) {
        let formula = formula::read_or_keep(self, sheet, text, grammar);
        self.load_tree(sheet, at, formula, stored, style);
    }
    /// The same with a formula that was read before, for example a shared one that was
    /// [`Formula::copied`] to its next cell.
    pub fn load_tree(&mut self, sheet: SheetId, at: At, formula: Formula, stored: Value, style: StyleId) {
        if let Some(sheet) = self.sheet_mut(sheet).filter(|_| at.inside()) {
            *sheet.cell_mut(at) = crate::sheet::Cell { value: stored, formula: Some(Box::new(formula)), style, ..Default::default() };
        }
    }
    /// An array formula: one formula whose result fills an area. For readers.
    pub fn load_array(&mut self, sheet: SheetId, area: Area, text: &str, grammar: Grammar, stored: Value, style: StyleId) {
        let mut formula = formula::read_or_keep(self, sheet, text, grammar);
        formula.array = Some(area);
        self.load_tree(sheet, area.first, formula, stored, style);
    }
    /// Must be called once after the last `load_…`. Learns what depends on what. Stored results
    /// stay, except those that change with time. `everything` calculates all formulas, for
    /// files that have no results. A program calls it again after it has set the time and the
    /// language. What a reader had to calculate without them is then calculated again.
    pub fn loaded(&mut self, everything: bool) {
        self.round_typed();
        self.link_all();
        let early = core::mem::replace(&mut self.early, everything);
        if everything || early {
            self.calculate_all();
        } else {
            self.calculate_volatile();
        }
    }
}

/// Upper and lower case do not matter in names.
pub fn same_name(one: &str, other: &str) -> bool {
    one == other || one.chars().flat_map(char::to_lowercase).eq(other.chars().flat_map(char::to_lowercase))
}
