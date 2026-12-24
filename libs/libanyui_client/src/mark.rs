/// Symbol in front of a text that reports success, a warning or a failure.
///
/// Texts keep their normal colour, only the symbol has one:
/// `label.set_mark(Mark::Error)`. An empty text shows no symbol.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
pub enum Mark {
    #[default]
    None = 0,
    Success = 1,
    Warning = 2,
    Error = 3,
    Info = 4,
    /// For buttons that remove something.
    Delete = 5,
}

impl Mark {
    /// Logical width that the symbol and its gap take in front of a text.
    pub const fn width(self, font_size: u32) -> u32 {
        if matches!(self, Mark::None) {
            0
        } else {
            font_size + (font_size + 2) / 4 + (font_size + 1) / 2
        }
    }
}
