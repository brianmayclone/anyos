//! What a file format cannot hold.
use crate::sheet::SheetId;

/// Said to the user before saving, or after opening. The program has the text for each `key` in
/// the language of the user.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Loss {
    /// Such as `chart`, `comment` or `macros`
    pub key: &'static str,
    /// `None`: concerns the whole workbook
    pub sheet: Option<SheetId>,
}
