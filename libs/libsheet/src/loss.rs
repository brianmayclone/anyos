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

/// The key for something that another file had and nobody could take over, by its name in
/// [`Kept`](crate::sheet::Kept). What has no key of its own is a `part`.
pub fn key(name: &str) -> &'static str {
    const KEYS: [&str; 13] =
        ["changes", "chart", "condition", "data-table", "drawing", "filter", "formula", "link", "macros", "pivotTable", "sheet", "style", "validation"];
    // Names of XLSX files
    let name = match name {
        "conditionalFormatting" => "condition",
        "dataValidations" => "validation",
        "externalReferences" => "link",
        "foreign-sheet" => "sheet",
        "pivotCaches" => "pivotTable",
        name => name,
    };
    KEYS.into_iter().find(|key| *key == name).unwrap_or("part")
}
