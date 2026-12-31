//! Number formats that have a number instead of a text (ECMA-376, 18.8.30).

/// `m/d/yyyy` is number 14: a short date in the order that is usual where the user is.
const BUILT_IN: &[(u32, &str)] = &[
    (0, "General"),
    (1, "0"),
    (2, "0.00"),
    (3, "#,##0"),
    (4, "#,##0.00"),
    (9, "0%"),
    (10, "0.00%"),
    (11, "0.00E+00"),
    (12, "# ?/?"),
    (13, "# ??/??"),
    (14, "m/d/yyyy"),
    (15, "d-mmm-yy"),
    (16, "d-mmm"),
    (17, "mmm-yy"),
    (18, "h:mm AM/PM"),
    (19, "h:mm:ss AM/PM"),
    (20, "h:mm"),
    (21, "h:mm:ss"),
    (22, "m/d/yyyy h:mm"),
    (37, "#,##0_);(#,##0)"),
    (38, "#,##0_);[Red](#,##0)"),
    (39, "#,##0.00_);(#,##0.00)"),
    (40, "#,##0.00_);[Red](#,##0.00)"),
    (41, "_(* #,##0_);_(* (#,##0);_(* \"-\"_);_(@_)"),
    (42, "_($* #,##0_);_($* (#,##0);_($* \"-\"_);_(@_)"),
    (43, "_(* #,##0.00_);_(* (#,##0.00);_(* \"-\"??_);_(@_)"),
    (44, "_($* #,##0.00_);_($* (#,##0.00);_($* \"-\"??_);_(@_)"),
    (45, "mm:ss"),
    (46, "[h]:mm:ss"),
    (47, "mm:ss.0"),
    (48, "##0.0E+0"),
    (49, "@"),
];

pub fn built_in(id: u32) -> Option<&'static str> {
    BUILT_IN.iter().find(|(number, _)| *number == id).map(|(_, code)| *code)
}

/// The number of a format whose text means the same in every country. Currency and
/// accounting formats do not: their numbers show the money of the reader.
pub fn number(code: &str) -> Option<u32> {
    BUILT_IN.iter().find(|(number, text)| *text == code && !(37..=44).contains(number)).map(|(number, _)| *number)
}

/// Sizes of paper in points by their number (ECMA-376, 18.3.1.63).
const PAPER: &[(u32, (f64, f64))] = &[
    (1, (612.0, 792.0)),
    (3, (792.0, 1224.0)),
    (5, (612.0, 1008.0)),
    (7, (522.0, 756.0)),
    (8, (841.89, 1190.55)),
    (9, (595.28, 841.89)),
    (11, (419.53, 595.28)),
    (12, (708.66, 1000.63)),
    (13, (498.90, 708.66)),
];

pub fn paper(number: u32) -> Option<(f64, f64)> {
    PAPER.iter().find(|(n, _)| *n == number).map(|(_, size)| *size)
}

pub fn paper_number(size: (f64, f64)) -> Option<u32> {
    let near = |a: f64, b: f64| (a - b).abs() < 1.5;
    PAPER.iter().find(|(_, (w, h))| near(*w, size.0) && near(*h, size.1)).map(|(n, _)| *n)
}
