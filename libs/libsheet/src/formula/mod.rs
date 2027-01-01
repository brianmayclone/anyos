//! Formulas: kept as a tree, read and written in the language of a file or a user.
mod lex;
pub mod names;
mod read;
pub(crate) mod shift;
mod write;

use crate::{place::{Area, At, Point, COLUMNS, ROWS}, sheet::SheetId, value::{Error, Value}, workbook::Workbook};
use alloc::{boxed::Box, string::String, sync::Arc, vec::Vec};
pub use names::Function;
pub use read::Wrong;

/// How formulas are written. Inside, they have no language.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Grammar {
    pub words: Words,
    pub decimal: char,
    /// Between arguments
    pub separator: char,
    pub file: File,
}

/// Names of functions, errors, TRUE and FALSE.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Words {
    English,
    German,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum File {
    /// For people, `Sheet1!A1`
    None,
    /// The same, with `_xlfn.` before newer functions
    Xlsx,
    /// OpenFormula, `[Sheet1.A1]`
    Ods,
}

impl Grammar {
    pub const ENGLISH: Grammar = Grammar { words: Words::English, decimal: '.', separator: ',', file: File::None };
    pub const GERMAN: Grammar = Grammar { words: Words::German, decimal: ',', separator: ';', file: File::None };
    /// Text of `<f>` in XLSX files, without `=`
    pub const XLSX: Grammar = Grammar { file: File::Xlsx, ..Grammar::ENGLISH };
    /// `table:formula` in ODS files after `of:=`
    pub const ODS: Grammar = Grammar { separator: ';', file: File::Ods, ..Grammar::ENGLISH };

    /// Between the columns and rows of an array.
    pub(crate) fn array(self) -> (char, char) {
        match (self.file, self.separator, self.decimal) {
            (File::Ods, ..) => (';', '|'),
            (_, ',', _) => (',', ';'),
            (_, _, '.') => ('\\', ';'),
            _ => ('.', ';'),
        }
    }
    /// For the language of the user. Names of functions are translated to German only,
    /// other languages write them in English with their own decimal separator.
    pub fn of_language(language: &str) -> Grammar {
        match language {
            "de" => Grammar::GERMAN,
            "gsw" => Grammar { decimal: '.', ..Grammar::GERMAN },
            "en" => Grammar::ENGLISH,
            _ => Grammar { words: Words::English, ..Grammar::GERMAN },
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Operator {
    Add,
    Subtract,
    Multiply,
    Divide,
    Power,
    Join,
    Equal,
    Not,
    Less,
    LessEqual,
    Greater,
    GreaterEqual,
    /// Cells that belong to both, written as a space
    Common,
    /// Several areas as one reference
    Union,
    /// From one corner to the other, where a function gives one of them: `A1:INDEX(B1:B9,3)`
    Range,
}

/// One part of a formula. `None` as a sheet means the sheet of the formula.
#[derive(Clone, Debug, PartialEq)]
pub enum Expr {
    Number(f64),
    Text(Arc<str>),
    Bool(bool),
    Error(Error),
    /// An argument that was left out, as in `IF(A1,,2)`
    Missing,
    Cell(Option<SheetId>, Point),
    /// Corners as written, the first need not be top left
    Area(Option<SheetId>, Point, Point),
    /// Whole columns or rows such as `B:C`
    Columns(Option<SheetId>, Point, Point),
    Rows(Option<SheetId>, Point, Point),
    /// A name of the workbook, or of one sheet
    Name(Option<SheetId>, Arc<str>),
    /// Rows, columns and the values row by row
    Array(u32, u32, Arc<[Value]>),
    Call(Function, Vec<Expr>),
    /// A function that anyCal does not know, named as in XLSX files
    Unknown(Arc<str>, Vec<Expr>),
    Minus(Box<Expr>),
    Plus(Box<Expr>),
    Percent(Box<Expr>),
    Two(Operator, Box<Expr>, Box<Expr>),
    /// Kept so that formulas come back as they were typed
    Paren(Box<Expr>),
}

impl Expr {
    pub fn children(&self) -> &[Expr] {
        match self {
            Expr::Call(_, list) | Expr::Unknown(_, list) => list,
            Expr::Minus(one) | Expr::Plus(one) | Expr::Percent(one) | Expr::Paren(one) => core::slice::from_ref(one),
            _ => &[],
        }
    }
    /// Visits every part, parents first.
    pub fn each(&self, visit: &mut dyn FnMut(&Expr)) {
        visit(self);
        if let Expr::Two(_, one, other) = self {
            one.each(visit);
            other.each(visit);
        }
        for child in self.children() {
            child.each(visit);
        }
    }
    /// The same to change parts. A part that was replaced is visited no further.
    pub fn each_mut(&mut self, change: &mut dyn FnMut(&mut Expr) -> bool) {
        if change(self) {
            return;
        }
        match self {
            Expr::Two(_, one, other) => {
                one.each_mut(change);
                other.each_mut(change);
            }
            Expr::Call(_, list) | Expr::Unknown(_, list) => list.iter_mut().for_each(|c| c.each_mut(change)),
            Expr::Minus(one) | Expr::Plus(one) | Expr::Percent(one) | Expr::Paren(one) => one.each_mut(change),
            _ => {}
        }
    }
    /// The cells that a reference names, if it is one.
    pub fn area(&self) -> Option<(Option<SheetId>, Area)> {
        Some(match self {
            Expr::Cell(sheet, point) => (*sheet, Area::cell(point.at)),
            Expr::Area(sheet, one, other) => (*sheet, Area::new(one.at, other.at)),
            // Their points only name the column or the row, the area reaches to the edges.
            Expr::Columns(sheet, one, other) => (*sheet, Area::new(At::new(0, one.at.column), At::new(ROWS - 1, other.at.column))),
            Expr::Rows(sheet, one, other) => (*sheet, Area::new(At::new(one.at.row, 0), At::new(other.at.row, COLUMNS - 1))),
            Expr::Paren(one) => return one.area(),
            _ => return None,
        })
    }
    /// A copy whose free references moved with the cell.
    pub fn copied(&self, rows: i64, columns: i64) -> Expr {
        let mut copy = self.clone();
        copy.each_mut(&mut |e| {
            let moved = match e {
                Expr::Cell(sheet, point) => point.copied(rows, columns).map(|p| Expr::Cell(*sheet, p)),
                Expr::Area(sheet, one, other) => one.copied(rows, columns).zip(other.copied(rows, columns)).map(|(a, b)| Expr::Area(*sheet, a, b)),
                Expr::Columns(sheet, one, other) => one.copied(0, columns).zip(other.copied(0, columns)).map(|(a, b)| Expr::Columns(*sheet, a, b)),
                Expr::Rows(sheet, one, other) => one.copied(rows, 0).zip(other.copied(rows, 0)).map(|(a, b)| Expr::Rows(*sheet, a, b)),
                _ => return false,
            };
            *e = moved.unwrap_or(Expr::Error(Error::Ref));
            true
        });
        copy
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Body {
    Tree(Expr),
    /// anyCal cannot read it. It goes back into the file as it is.
    Raw(Arc<str>, Grammar),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Formula {
    pub body: Body,
    /// The area that an array formula fills. It belongs to the first cell of the area.
    pub array: Option<Area>,
    /// Not calculated: the stored result of the file stays, with a mark in the window
    pub frozen: bool,
}

impl Formula {
    pub fn new(tree: Expr) -> Self {
        Formula { body: Body::Tree(tree), array: None, frozen: false }
    }
    pub fn tree(&self) -> Option<&Expr> {
        match &self.body {
            Body::Tree(tree) => Some(tree),
            Body::Raw(..) => None,
        }
    }
    /// Whether areas stand where only one value fits, inside a function that takes many:
    /// `SUM(A1:A3*2)`. Such a formula has to be an array formula to be right, and is
    /// one in files as well.
    pub fn wants_array(&self) -> bool {
        self.tree().is_some_and(|tree| crate::functions::wants_array(tree, false))
    }
    /// The text without `=`.
    pub fn text(&self, book: &Workbook, grammar: Grammar) -> String {
        match &self.body {
            Body::Tree(tree) => write::write(book, tree, grammar),
            Body::Raw(text, _) => String::from(&**text),
        }
    }
    /// For the next cell of a shared formula, and for copying.
    pub fn copied(&self, rows: i64, columns: i64) -> Formula {
        let body = match &self.body {
            Body::Tree(tree) => Body::Tree(tree.copied(rows, columns)),
            raw => raw.clone(),
        };
        let array = self.array.and_then(|a| Some(Area { first: a.first.moved(rows, columns)?, last: a.last.moved(rows, columns)? }));
        Formula { body, array, frozen: self.frozen }
    }
}

/// Reads a formula without `=`. `sheet` is where it stands.
pub fn read(book: &Workbook, sheet: SheetId, text: &str, grammar: Grammar) -> Result<Formula, Wrong> {
    read::read(book, sheet, text, grammar).map(Formula::new)
}

/// For files: never fails, what is unknown is frozen.
pub fn read_or_keep(book: &Workbook, sheet: SheetId, text: &str, grammar: Grammar) -> Formula {
    match read::read(book, sheet, text, grammar) {
        Ok(tree) => {
            let mut frozen = false;
            tree.each(&mut |e| frozen |= matches!(e, Expr::Unknown(..)));
            Formula { body: Body::Tree(tree), array: None, frozen }
        }
        Err(_) => Formula { body: Body::Raw(Arc::from(text), grammar), array: None, frozen: true },
    }
}

/// Reads `Sheet1!A1:B2` or `A1`, for the field with the name of the cell and for charts.
pub fn read_area(book: &Workbook, sheet: SheetId, text: &str, grammar: Grammar) -> Option<(SheetId, Area)> {
    let (found, area) = read::read(book, sheet, text, grammar).ok()?.area()?;
    Some((found.unwrap_or(sheet), area))
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whole_columns_and_rows_reach_to_the_edges() {
        let mut book = Workbook::new();
        let sheet = book.add_sheet("A").unwrap();
        for text in ["B:C", "2:4", "A1:B2", "D5"] {
            let (_, area) = read_area(&book, sheet, text, Grammar::XLSX).unwrap();
            assert_eq!(Some(area), Area::parse(text), "{text}");
        }
    }
}
