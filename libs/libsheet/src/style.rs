//! How cells look. A cell only holds the number of its style, equal styles are kept once.
use alloc::{collections::BTreeMap, sync::Arc, vec::Vec};

/// Red, green and blue, for example 0xFF8800. The colour of a theme is already
/// worked out in `rgb`; `theme` keeps where it came from, for the file.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Colour {
    pub rgb: u32,
    pub theme: Option<Theme>,
}

/// Number in the theme and how much lighter or darker, in 1/10000 from -10000 to 10000.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Theme {
    pub number: u8,
    pub tint: i16,
}

impl Colour {
    pub const fn rgb(rgb: u32) -> Self {
        Colour { rgb, theme: None }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Underline {
    #[default]
    None,
    Single,
    Double,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Font {
    /// Empty: the font of the program
    pub name: Arc<str>,
    /// In 1/100 points
    pub size: u32,
    pub bold: bool,
    pub italic: bool,
    pub strike: bool,
    pub underline: Underline,
    /// `None`: black on paper, the colour of text on the display
    pub colour: Option<Colour>,
}

impl Default for Font {
    fn default() -> Self {
        Font { name: Arc::from(""), size: 1100, bold: false, italic: false, strike: false, underline: Underline::None, colour: None }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Stroke {
    Hair,
    Thin,
    Medium,
    Thick,
    Dotted,
    Dashed,
    Double,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Border {
    pub stroke: Stroke,
    pub colour: Option<Colour>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Borders {
    pub left: Option<Border>,
    pub right: Option<Border>,
    pub top: Option<Border>,
    pub bottom: Option<Border>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Across {
    /// Numbers right, texts left, the rest in the middle
    #[default]
    General,
    Left,
    Centre,
    Right,
    Justify,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Down {
    Top,
    Middle,
    #[default]
    Bottom,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Align {
    pub across: Across,
    pub down: Down,
    pub wrap: bool,
    /// Steps of about three letters
    pub indent: u8,
    /// Degrees from -90 to 90, upwards is positive
    pub turn: i8,
    pub shrink: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Style {
    pub font: Font,
    pub fill: Option<Colour>,
    pub borders: Borders,
    pub align: Align,
    /// Always in the English form of XLSX files, for example `#,##0.00`
    pub format: Arc<str>,
    /// Only counts when the sheet is protected
    pub locked: bool,
    pub hide_formula: bool,
}

impl Default for Style {
    fn default() -> Self {
        Style { font: Font::default(), fill: None, borders: Borders::default(), align: Align::default(), format: Arc::from("General"), locked: true, hide_formula: false }
    }
}

/// Number of a style in [`Styles`]. 0 is the look of an empty workbook.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct StyleId(pub u32);

#[derive(Clone, Debug)]
pub struct Styles {
    list: Vec<Arc<Style>>,
    find: BTreeMap<Arc<Style>, StyleId>,
}

impl Default for Styles {
    fn default() -> Self {
        let mut styles = Styles { list: Vec::new(), find: BTreeMap::new() };
        styles.id(Style::default());
        styles
    }
}

impl Styles {
    pub fn id(&mut self, style: Style) -> StyleId {
        if let Some(&id) = self.find.get(&style) {
            return id;
        }
        let (id, style) = (StyleId(self.list.len() as u32), Arc::new(style));
        self.list.push(style.clone());
        self.find.insert(style, id);
        id
    }
    pub fn get(&self, id: StyleId) -> &Style {
        self.list.get(id.0 as usize).unwrap_or(&self.list[0])
    }
    /// The number of the same style after a change.
    pub fn changed(&mut self, id: StyleId, change: impl FnOnce(&mut Style)) -> StyleId {
        let mut style = self.get(id).clone();
        change(&mut style);
        self.id(style)
    }
    /// All styles, the place in the list is the number.
    pub fn all(&self) -> impl Iterator<Item = &Style> {
        self.list.iter().map(|s| &**s)
    }
    /// Replaces the look that cells without a style have. For readers, before the first cell.
    pub fn set_default(&mut self, style: Style) {
        let style = Arc::new(style);
        self.find.retain(|_, id| id.0 != 0);
        self.list[0] = style.clone();
        self.find.entry(style).or_insert(StyleId(0));
    }
}
