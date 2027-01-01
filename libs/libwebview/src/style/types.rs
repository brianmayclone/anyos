pub use super::font_size::FontSize;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;

use super::rare::{GridParts, StyleBackground, StyleEffects, StyleGenerated, StyleMask, StyleMixed};
use crate::dom::NodeId;
use crate::rare::Rare;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Display {
    Block,
    Inline,
    InlineBlock,
    ListItem,
    TableRow,
    TableCell,
    Flex,
    InlineFlex,
    Grid,
    InlineGrid,
    FlowRoot,
    Contents,
    None,
}

/// The role of a box in a table. The outer display type is separate.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TablePart {
    #[default]
    None,
    Table,
    Caption,
    ColumnGroup,
    Column,
    HeaderGroup,
    RowGroup,
    FooterGroup,
    Row,
    Cell,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum TextDecorationStyle {
    Solid,
    Double,
    Dotted,
    Dashed,
    Wavy,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum FontVariantVal {
    Normal,
    SmallCaps,
}

#[derive(Clone, PartialEq)]
pub struct FilterVal {
    pub blur_px: i32,
    /// Fixed point: 100 % = 10_000.
    pub opacity: i32,
    /// Changes of colour, in the order of the value.
    pub colors: Vec<ColorStep>,
    /// Any function groups the element, even one that changes nothing.
    pub active: bool,
}

impl FilterVal {
    pub const fn none() -> Self {
        FilterVal { blur_px: 0, opacity: 10000, colors: Vec::new(), active: false }
    }

    pub fn is_none(&self) -> bool {
        !self.active
    }
}

/// One colour function of a filter: a row per channel with the shares of red,
/// green and blue and a constant, in 1/65536. Every step ends within the range
/// of a channel, so steps cannot be multiplied into one.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct ColorStep(pub [[i32; 4]; 3]);

impl ColorStep {
    fn new(rows: [[f32; 4]; 3]) -> Self {
        Self(rows.map(|row| row.map(|value| {
            let value = value.clamp(-30000.0, 30000.0) * 65536.0;
            (if value < 0.0 { value - 0.5 } else { value + 0.5 }) as i32
        })))
    }

    /// The same change for every channel.
    fn channels(factor: f32, constant: f32) -> Self {
        Self::new([[factor, 0.0, 0.0, constant], [0.0, factor, 0.0, constant], [0.0, 0.0, factor, constant]])
    }

    pub fn brightness(amount: f32) -> Self {
        Self::channels(amount, 0.0)
    }

    pub fn contrast(amount: f32) -> Self {
        Self::channels(amount, 0.5 - 0.5 * amount)
    }

    pub fn invert(amount: f32) -> Self {
        Self::channels(1.0 - 2.0 * amount, amount)
    }

    pub fn saturate(amount: f32) -> Self {
        Self::new([
            [0.213 + 0.787 * amount, 0.715 - 0.715 * amount, 0.072 - 0.072 * amount, 0.0],
            [0.213 - 0.213 * amount, 0.715 + 0.285 * amount, 0.072 - 0.072 * amount, 0.0],
            [0.213 - 0.213 * amount, 0.715 - 0.715 * amount, 0.072 + 0.928 * amount, 0.0],
        ])
    }

    pub fn grayscale(amount: f32) -> Self {
        let rest = 1.0 - amount;
        Self::new([
            [0.2126 + 0.7874 * rest, 0.7152 - 0.7152 * rest, 0.0722 - 0.0722 * rest, 0.0],
            [0.2126 - 0.2126 * rest, 0.7152 + 0.2848 * rest, 0.0722 - 0.0722 * rest, 0.0],
            [0.2126 - 0.2126 * rest, 0.7152 - 0.7152 * rest, 0.0722 + 0.9278 * rest, 0.0],
        ])
    }

    pub fn sepia(amount: f32) -> Self {
        let rest = 1.0 - amount;
        Self::new([
            [0.393 + 0.607 * rest, 0.769 - 0.769 * rest, 0.189 - 0.189 * rest, 0.0],
            [0.349 - 0.349 * rest, 0.686 + 0.314 * rest, 0.168 - 0.168 * rest, 0.0],
            [0.272 - 0.272 * rest, 0.534 - 0.534 * rest, 0.131 + 0.869 * rest, 0.0],
        ])
    }

    pub fn hue_rotate(sin: f32, cos: f32) -> Self {
        Self::new([
            [0.213 + cos * 0.787 - sin * 0.213, 0.715 - cos * 0.715 - sin * 0.715, 0.072 - cos * 0.072 + sin * 0.928, 0.0],
            [0.213 - cos * 0.213 + sin * 0.143, 0.715 + cos * 0.285 + sin * 0.140, 0.072 - cos * 0.072 - sin * 0.283, 0.0],
            [0.213 - cos * 0.213 - sin * 0.787, 0.715 - cos * 0.715 + sin * 0.715, 0.072 + cos * 0.928 + sin * 0.072, 0.0],
        ])
    }

    /// Channels and result in 1/65536.
    pub fn apply(&self, color: [i32; 3]) -> [i32; 3] {
        self.0.map(|[r, g, b, constant]| {
            let sum = r as i64 * color[0] as i64 + g as i64 * color[1] as i64 + b as i64 * color[2] as i64;
            ((sum + 0x8000 >> 16) + constant as i64).clamp(0, 65536) as i32
        })
    }
}

/// Percentages need the final width or height of the reference box.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClipLength {
    Px(i32),
    Percent(i32), // fixed point: 100% = 10_000
    /// Pixels and a percentage.
    Sum(i32, i32),
}

impl ClipLength {
    pub(crate) fn resolve(self, basis: i32) -> i32 {
        match self {
            Self::Px(px) => px,
            Self::Sum(px, pct) => px.saturating_add(Self::Percent(pct).resolve(basis)),
            Self::Percent(pct) => {
                let v = i64::from(pct) * i64::from(basis);
                // Round half pixels outward: inset(50%) must hide even a
                // one-pixel-high accessibility label.
                ((v + 5000 * v.signum()) / 10000)
                    .clamp(i32::MIN as i64, i32::MAX as i64) as i32
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ClipPathVal {
    None,
    Shape(super::clip_shape::BasicShape),
    Inset {
        edges: [ClipLength; 4], // top, right, bottom, left
        radius: ClipLength,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TimingFunction {
    Linear,
    Ease,
    EaseIn,
    EaseOut,
    EaseInOut,
    /// Both points of a curve, in thousandths.
    Bezier([i16; 4]),
    Steps(u16, StepPlace),
}

/// Where the first or last step is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StepPlace {
    End,
    Start,
    None,
    Both,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TransitionDef {
    pub property: String,
    pub duration_ms: u32,
    pub timing: TimingFunction,
    pub delay_ms: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AnimationDef {
    pub name: String,
    pub duration_ms: u32,
    pub timing: TimingFunction,
    pub delay_ms: u32,
    pub iteration_count: u32,
    pub alternate: bool,
    pub reverse: bool,
    pub fill_backwards: bool,
    pub fill_forwards: bool,
}

/// A size keyword that asks for the content (CSS Sizing 3, 5.1).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ContentSize {
    Min,
    Max,
    Fit,
}

impl ContentSize {
    pub fn from_keyword(name: &str) -> Option<Self> {
        let name = name.strip_prefix("-webkit-").or_else(|| name.strip_prefix("-moz-")).unwrap_or(name);
        match name {
            "min-content" => Some(Self::Min),
            "max-content" => Some(Self::Max),
            "fit-content" => Some(Self::Fit),
            _ => None,
        }
    }
}

/// One side of a `minmax()` track size.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum TrackBreadth {
    /// Hundredths of a pixel plus hundredths of a percent.
    Length { px: i32, pct: i32 },
    /// Hundredths of the `fr` unit.
    Fr(i32),
    Auto,
    MinContent,
    MaxContent,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct TrackSize {
    pub min: TrackBreadth,
    pub max: TrackBreadth,
    /// Argument of `fit-content()`.
    pub fit: Option<TrackBreadth>,
}

/// `grid-template-columns` or `grid-template-rows`.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct TrackList {
    pub tracks: Vec<TrackSize>,
    /// Names of the lines around the tracks, one more than there are tracks.
    pub lines: Vec<Vec<String>>,
    pub repeat: Option<AutoRepeat>,
    pub subgrid: bool,
}

/// `repeat(auto-fill | auto-fit, ...)`
#[derive(Clone, PartialEq, Debug)]
pub struct AutoRepeat {
    /// Number of tracks in front.
    pub at: usize,
    /// Names of the line in front that precede the repetition.
    pub before: Vec<String>,
    pub tracks: Vec<TrackSize>,
    pub lines: Vec<Vec<String>>,
    pub fit: bool,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum GridLine {
    Auto,
    Index(i32),
    Span(i32),
    Named(String),
    /// The nth line with a name, counted from the end if negative.
    NamedNth(String, i32),
    SpanNamed(String, i32),
}

#[derive(Clone, PartialEq)]
pub struct GridArea {
    pub name: String,
    pub row_start: i32,
    pub col_start: i32,
    pub row_end: i32,
    pub col_end: i32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Position {
    Static,
    Relative,
    Absolute,
    Fixed,
    Sticky,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BoxSizing {
    ContentBox,
    BorderBox,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Visibility {
    Visible,
    Hidden,
    Collapse,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ColorSchemeVal {
    Auto,
    Light,
    Dark,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum BackgroundClipVal {
    BorderBox,
    PaddingBox,
    ContentBox,
    Text,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ScrollBehaviorVal {
    Auto,
    Smooth,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum AppearanceVal {
    Auto,
    None,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ContainerTypeVal {
    Normal,
    InlineSize,
    Size,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FloatVal {
    None,
    Left,
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClearVal {
    None,
    Left,
    Right,
    Both,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FlexDirection {
    Row,
    RowReverse,
    Column,
    ColumnReverse,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FlexWrap {
    Nowrap,
    Wrap,
    WrapReverse,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JustifyContent {
    Stretch,
    FlexStart,
    FlexEnd,
    Center,
    SpaceBetween,
    SpaceAround,
    SpaceEvenly,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AlignItems {
    FlexStart,
    FlexEnd,
    Center,
    Stretch,
    Baseline,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AlignContent {
    FlexStart,
    FlexEnd,
    Center,
    SpaceBetween,
    SpaceAround,
    SpaceEvenly,
    Stretch,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    Ltr,
    Rtl,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum WritingMode {
    HorizontalTb,
    VerticalLr,
    VerticalRl,
    SidewaysLr,
    SidewaysRl,
}

impl WritingMode {
    pub fn is_vertical(self) -> bool {
        matches!(
            self,
            WritingMode::VerticalLr
                | WritingMode::VerticalRl
                | WritingMode::SidewaysLr
                | WritingMode::SidewaysRl
        )
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum InlineAxisAlignment {
    Start,
    End,
    Left,
    Right,
    Center,
    Stretch,
    FirstBaseline,
    LastBaseline,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub struct SelectorState {
    pub hovered_node: Option<NodeId>,
    pub active_node: Option<NodeId>,
    pub focused_node: Option<NodeId>,
    pub focus_visible_node: Option<NodeId>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum OverflowVal {
    Visible,
    /// Cuts off what sticks out, but is no scroll container.
    Clip,
    Hidden,
    Scroll,
    Auto,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextTransform {
    None,
    Uppercase,
    Lowercase,
    Capitalize,
}

/// Weight from 1 to 1000.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FontWeight(pub u16);

impl FontWeight {
    pub const NORMAL: Self = Self(400);
    pub const BOLD: Self = Self(700);

    /// Whether a bold face stands in when there is no exact one.
    pub fn is_bold(self) -> bool {
        self.0 >= 600
    }

    /// `bolder` and `lighter`, https://www.w3.org/TR/css-fonts-4/#relative-weights
    pub fn relative(self, bolder: bool) -> Self {
        Self(match (self.0, bolder) {
            (..350, true) => 400,
            (350..550, true) => 700,
            (weight, true) => weight.max(900),
            (550..750, false) => 400,
            (750.., false) => 700,
            (weight, false) => weight.min(100),
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FontStyleVal {
    Normal,
    Italic,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextAlignVal {
    Left,
    Center,
    Right,
    Justify,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum TextDeco {
    None,
    Underline,
    LineThrough,
    Overline,
}

/// The line of a text with everything that shapes it.
#[derive(Clone, Copy)]
pub struct TextLine {
    pub kind: TextDeco,
    /// 0 for the colour of the text.
    pub color: u32,
    pub style: TextDecorationStyle,
    pub thickness: i32,
    pub offset: i32,
}

impl ComputedStyle {
    pub fn text_line(&self) -> TextLine {
        TextLine {
            kind: self.text_decoration,
            color: self.text_decoration_color,
            style: self.text_decoration_style,
            thickness: self.text_decoration_thickness,
            offset: self.text_underline_offset,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ListStyle {
    None,
    Disc,
    Circle,
    Square,
    DisclosureOpen,
    DisclosureClosed,
    /// A text of the page instead of a symbol.
    Text(alloc::sync::Arc<str>),
    Decimal,
    DecimalLeadingZero,
    LowerAlpha,
    UpperAlpha,
    LowerLatin,
    UpperLatin,
    LowerRoman,
    UpperRoman,
}

impl ListStyle {
    pub(crate) fn keyword(&self) -> &'static str {
        match self {
            ListStyle::None | ListStyle::Text(_) => "none",
            ListStyle::Disc => "disc",
            ListStyle::Circle => "circle",
            ListStyle::Square => "square",
            ListStyle::DisclosureOpen => "disclosure-open",
            ListStyle::DisclosureClosed => "disclosure-closed",
            ListStyle::Decimal => "decimal",
            ListStyle::DecimalLeadingZero => "decimal-leading-zero",
            ListStyle::LowerAlpha => "lower-alpha",
            ListStyle::UpperAlpha => "upper-alpha",
            ListStyle::LowerLatin => "lower-latin",
            ListStyle::UpperLatin => "upper-latin",
            ListStyle::LowerRoman => "lower-roman",
            ListStyle::UpperRoman => "upper-roman",
        }
    }

    pub(crate) fn from_keyword(word: &str) -> Option<Self> {
        Some(match word {
            "none" => ListStyle::None,
            "disc" => ListStyle::Disc,
            "circle" => ListStyle::Circle,
            "square" => ListStyle::Square,
            "disclosure-open" => ListStyle::DisclosureOpen,
            "disclosure-closed" => ListStyle::DisclosureClosed,
            "decimal" => ListStyle::Decimal,
            "decimal-leading-zero" => ListStyle::DecimalLeadingZero,
            "lower-alpha" => ListStyle::LowerAlpha,
            "upper-alpha" => ListStyle::UpperAlpha,
            "lower-latin" => ListStyle::LowerLatin,
            "upper-latin" => ListStyle::UpperLatin,
            "lower-roman" => ListStyle::LowerRoman,
            "upper-roman" => ListStyle::UpperRoman,
            _ => return None,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListStylePosition {
    Outside,
    Inside,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WhiteSpace {
    Normal,
    Pre,
    Nowrap,
    PreWrap,
    /// Spaces collapse, line breaks stay.
    PreLine,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BorderStyleVal {
    None,
    Solid,
    Dashed,
    Dotted,
    Double,
    Groove,
    Ridge,
    Inset,
    Outset,
    Hidden,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WordBreak {
    Normal,
    BreakAll,
    KeepAll,
    /// The old name for `overflow-wrap: anywhere`.
    BreakWord,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OverflowWrapVal {
    Normal,
    BreakWord,
    Anywhere,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextOverflowVal {
    Clip,
    Ellipsis,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ObjectFit {
    Fill,
    Contain,
    Cover,
    None,
    ScaleDown,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum VerticalAlign {
    Baseline,
    Top,
    Middle,
    Bottom,
    TextTop,
    TextBottom,
    Sub,
    Super,
    Length(i32),
    /// HTML cells and rows take the value of what surrounds them.
    FromRow,
}

#[derive(Clone, PartialEq)]
pub struct BoxShadowVal {
    pub offset_x: i32,
    pub offset_y: i32,
    pub blur: i32,
    pub spread: i32,
    pub color: u32,
    pub inset: bool,
}

#[derive(Clone, PartialEq)]
pub struct TextShadowVal {
    pub offset_x: i32,
    pub offset_y: i32,
    pub blur: i32,
    /// `None` stands for the colour of the text.
    pub color: Option<u32>,
}

/// Stands for `currentcolor` in borders and outlines until the colour of the
/// text is known; no page can tell this transparent colour from another.
pub(super) const TEXT_COLOR: u32 = 0x00010203;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct BorderSide {
    pub width: i32,
    pub style: BorderStyleVal,
    pub color: u32,
}

impl ComputedStyle {
    /// Before any declaration a border is `medium`, which only shows with a
    /// style (CSS Backgrounds 3, 3.3).
    pub(super) fn with_medium_borders(mut self) -> Self {
        for side in self.borders_mut() {
            if side.width == 0 {
                side.width = 3;
            }
            if side.style == BorderStyleVal::None {
                side.color = TEXT_COLOR;
            }
        }
        self
    }

    /// After all declarations: `currentcolor` is the colour that won, and the
    /// width of a border without a style is 0.
    pub(crate) fn finish_borders(&mut self) {
        let text = if self.color != 0 { self.color } else { 0xFF000000 };
        if self.border_color == TEXT_COLOR {
            self.border_color = text;
        }
        if self.effects.outline_color == TEXT_COLOR {
            crate::layout::rare::set_rare!(self, effects, outline_color, text);
        }
        for side in self.borders_mut() {
            if side.color == TEXT_COLOR {
                side.color = text;
            }
            if matches!(side.style, BorderStyleVal::None | BorderStyleVal::Hidden) {
                side.width = 0;
            }
        }
    }

    fn borders_mut(&mut self) -> [&mut BorderSide; 4] {
        [&mut self.border_top, &mut self.border_right, &mut self.border_bottom, &mut self.border_left]
    }
}

impl BorderSide {
    pub const fn none() -> Self {
        BorderSide {
            width: 0,
            style: BorderStyleVal::None,
            color: 0xFF000000,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum BackgroundImageVal {
    None,
    Url(String),
    Gradient(alloc::sync::Arc<super::Gradient>),
}

impl BackgroundImageVal {
    pub fn url(&self) -> Option<&str> {
        match self {
            Self::Url(url) if !url.is_empty() => Some(url),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackgroundSizeVal {
    Auto,
    Cover,
    Contain,
    Explicit(i32, i32),
    /// At least one percentage of the positioning area.
    Relative(LayerLength, LayerLength),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LayerLength {
    Auto,
    Px(i32),
    /// Hundredths of a percent.
    Percent(i32),
}

/// One image of a background.
#[derive(Clone, PartialEq)]
pub struct ImageLayer {
    pub image: BackgroundImageVal,
    pub size: BackgroundSizeVal,
    pub repeat: BackgroundRepeatVal,
    pub clip: BackgroundClipVal,
    pub origin: BackgroundClipVal,
    pub x: LayerPosition,
    pub y: LayerPosition,
}

/// A percentage or a length, plus pixels as in `right 10px`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct LayerPosition {
    pub value: i32,
    pub percent: bool,
    pub offset: i32,
}

/// Where a font size comes from. Sizes that go back to a keyword are smaller
/// in a monospace font (CSS Fonts 4, section 2.5, as in all browsers).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum FontSizeBasis {
    Keyword,
    Length,
    /// The keyword stands on this very element.
    OwnKeyword,
}

/// The values after the first one of each list for layered backgrounds.
#[derive(Clone, PartialEq, Default)]
pub struct LayerTails {
    pub images: Vec<BackgroundImageVal>,
    pub sizes: Vec<BackgroundSizeVal>,
    pub repeats: Vec<BackgroundRepeatVal>,
    pub clips: Vec<BackgroundClipVal>,
    pub origins: Vec<BackgroundClipVal>,
    pub xs: Vec<LayerPosition>,
    pub ys: Vec<LayerPosition>,
}

/// How a mask joins the masks below it (CSS Masking 1, section 7.9).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum MaskComposite {
    #[default]
    Add,
    Subtract,
    Intersect,
    Exclude,
}

impl MaskComposite {
    /// Coverage from 0 to 255 of a mask over what lies below it.
    pub(crate) fn join(self, top: u32, below: u32) -> u32 {
        let part = |a: u32, b: u32| (a * b + 127) / 255;
        match self {
            Self::Add => top + part(below, 255 - top),
            Self::Subtract => part(top, 255 - below),
            Self::Intersect => part(top, below),
            Self::Exclude => part(top, 255 - below) + part(below, 255 - top),
        }.min(255)
    }
}

impl LayerTails {
    /// The layers below the first one. Shorter lists start over.
    fn below(&self, first: &ImageLayer) -> impl Iterator<Item = ImageLayer> + '_ {
        fn pick<T: Clone>(first: &T, tail: &[T], index: usize) -> T {
            match index % (tail.len() + 1) {
                0 => first.clone(),
                at => tail[at - 1].clone(),
            }
        }
        let first = first.clone();
        (1..=self.images.len()).map(move |index| ImageLayer {
            image: self.images[index - 1].clone(),
            size: pick(&first.size, &self.sizes, index),
            repeat: pick(&first.repeat, &self.repeats, index),
            clip: pick(&first.clip, &self.clips, index),
            origin: pick(&first.origin, &self.origins, index),
            x: pick(&first.x, &self.xs, index),
            y: pick(&first.y, &self.ys, index),
        })
    }
}

impl ComputedStyle {
    /// The masks below the first one, each with the way the one above joins it.
    pub(crate) fn lower_masks(&self) -> Vec<(MaskComposite, ImageLayer)> {
        let Some(tails) = &self.mask.mask_rest else { return Vec::new() };
        let mask = &self.mask;
        let first = ImageLayer {
            image: mask.mask_image.clone(),
            size: mask.mask_size,
            repeat: mask.mask_repeat,
            clip: mask.mask_clip,
            origin: mask.mask_origin,
            x: LayerPosition { value: mask.mask_position_x, percent: mask.mask_position_x_is_percent, offset: mask.mask_offset[0] },
            y: LayerPosition { value: mask.mask_position_y, percent: mask.mask_position_y_is_percent, offset: mask.mask_offset[1] },
        };
        tails.below(&first).enumerate().map(|(above, layer)| {
            let ways = &mask.mask_composite;
            (if ways.is_empty() { MaskComposite::Add } else { ways[above % ways.len()] }, layer)
        }).collect()
    }

    pub(crate) fn first_background_layer(&self) -> ImageLayer {
        ImageLayer {
            image: self.backdrop.background_image.clone(),
            size: self.backdrop.background_size,
            repeat: self.backdrop.background_repeat,
            clip: self.backdrop.background_clip,
            origin: self.backdrop.background_origin,
            x: LayerPosition {
                value: self.backdrop.background_position_x,
                percent: self.backdrop.background_position_x_is_percent,
                offset: self.backdrop.background_offset[0],
            },
            y: LayerPosition {
                value: self.backdrop.background_position_y,
                percent: self.backdrop.background_position_y_is_percent,
                offset: self.backdrop.background_offset[1],
            },
        }
    }

    pub(crate) fn background_color_clip(&self) -> BackgroundClipVal {
        match &self.backdrop.background_rest {
            Some(tails) => tails.below(&self.first_background_layer()).last().map_or(self.backdrop.background_clip, |layer| layer.clip),
            None => self.backdrop.background_clip,
        }
    }

    pub(crate) fn lower_background_layers(&self) -> Vec<ImageLayer> {
        let Some(tails) = &self.backdrop.background_rest else { return Vec::new() };
        tails.below(&self.first_background_layer()).filter(|layer| layer.image != BackgroundImageVal::None).collect()
    }

    pub(crate) fn has_images(&self) -> bool {
        self.backdrop.background_rest.is_some() || self.backdrop.background_image.url().is_some() || self.mask.mask_image.url().is_some()
            || self.mask.mask_rest.is_some()
            || self.effects.border_image.as_ref().is_some_and(|image| image.source.url().is_some())
            || self.generated.content_url.is_some()
    }

    /// Addresses of all images the background, the mask and a replacement by
    /// `content` need, with the size to decode them at.
    pub fn image_urls(&self, bounds: Option<(i32, i32)>) -> impl Iterator<Item = (&str, Option<(i32, i32)>)> {
        let url = BackgroundImageVal::url;
        // Lower layers and masks can use the image at another size.
        let single = self.backdrop.background_rest.is_none();
        url(&self.backdrop.background_image).map(|src| (src, self.backdrop.background_size.decode_target(bounds).filter(|_| single))).into_iter()
            .chain(self.backdrop.background_rest.iter().flat_map(|tails| &tails.images).filter_map(url).map(|src| (src, None)))
            .chain(url(&self.mask.mask_image).map(|src| (src, None)))
            .chain(self.mask.mask_rest.iter().flat_map(|tails| &tails.images).filter_map(url).map(|src| (src, None)))
            .chain(self.effects.border_image.iter().filter_map(move |image| url(&image.source)).map(|src| (src, None)))
            .chain(self.generated.content_url.as_deref().map(|src| (src, None)))
    }
}

impl BackgroundSizeVal {
    /// The positioning area can be a tiny window into a sprite. In that
    /// case downsampling to the clip size destroys the sprite coordinates.
    pub fn decode_target(self, bounds: Option<(i32, i32)>) -> Option<(i32, i32)> {
        match self {
            Self::Explicit(w, h) if w > 0 && h > 0 => Some((w, h)),
            Self::Contain | Self::Cover => bounds.filter(|&(w, h)| w > 0 && h > 0),
            Self::Auto | Self::Explicit(..) | Self::Relative(..) => None,
        }
    }

    /// Without percentages, for a positioning area of this size.
    pub(crate) fn resolved(self, width: i32, height: i32) -> Self {
        let Self::Relative(w, h) = self else { return self };
        let px = |length, area: i32| match length {
            LayerLength::Auto => -1,
            LayerLength::Px(px) => px,
            LayerLength::Percent(part) => ((area as i64 * part as i64 + 5000) / 10000) as i32,
        };
        Self::Explicit(px(w, width), px(h, height))
    }
}

#[test]
fn background_decode_respects_sprite_size_and_intrinsic_coordinates() {
    let clip = Some((16, 16));
    assert_eq!(BackgroundSizeVal::Explicit(224, 16).decode_target(clip), Some((224, 16)));
    assert_eq!(BackgroundSizeVal::Auto.decode_target(clip), None);
    assert_eq!(BackgroundSizeVal::Contain.decode_target(clip), clip);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackgroundRepeatVal {
    Repeat,
    RepeatX,
    RepeatY,
    NoRepeat,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PointerEventsVal {
    Auto,
    None,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UserSelectVal {
    Auto,
    None,
    Text,
    All,
}

#[derive(Clone, PartialEq)]
pub struct ComputedStyle {
    pub display: Display,
    pub table_part: TablePart,
    pub color: u32,
    pub background_color: u32,
    pub background_color_is_current: bool,
    /// Distinguish an author's transparent background from initial transparency.
    pub background_color_specified: bool,
    pub accent_color: u32,
    pub font_size: FontSize,
    pub font_size_basis: FontSizeBasis,
    pub font_weight: FontWeight,
    /// Width of the letters in percent.
    pub font_stretch: u8,
    pub font_style: FontStyleVal,
    pub direction: Direction,
    pub writing_mode: WritingMode,
    pub text_align: TextAlignVal,
    /// Not the initial value. Header cells center their text otherwise.
    pub text_align_set: bool,
    pub text_decoration: TextDeco,
    pub line_height: i32,
    /// Unitless line-height (hundredths) inherits as a factor. Lengths
    /// and percentages inherit the computed pixel value instead.
    pub line_height_factor: Option<i32>,
    pub margin_top: i32,
    /// The winning top margin came from the user-agent sheet.
    pub(crate) ua_margin_top: bool,
    pub margin_right: i32,
    pub margin_bottom: i32,
    pub margin_left: i32,
    pub margin_top_auto: bool,
    pub margin_left_auto: bool,
    pub margin_bottom_auto: bool,
    pub margin_right_auto: bool,
    pub padding_top: i32,
    pub padding_right: i32,
    pub padding_bottom: i32,
    pub padding_left: i32,
    pub border_color: u32,
    pub border_radius: i32,
    pub width: Option<i32>,
    pub height: Option<i32>,
    pub max_width: Option<i32>,
    pub min_width: i32,
    pub min_width_auto: bool,
    /// `min-width` and `max-width` that depend on the content.
    pub min_width_content: Option<ContentSize>,
    pub max_width_content: Option<ContentSize>,
    pub max_height: Option<i32>,
    pub min_height: i32,
    /// Flex column items distinguish the automatic minimum from an authored zero.
    pub min_height_auto: bool,
    pub list_style: ListStyle,
    pub list_style_position: ListStylePosition,
    /// Whether the caption of a table goes below it.
    pub caption_below: bool,
    pub white_space: WhiteSpace,
    pub position: Position,
    pub inherit_position: bool,
    /// These do not come from the parent.
    pub own_color: bool,
    pub own_visibility: bool,
    pub top: Option<i32>,
    pub right_offset: Option<i32>,
    pub bottom_offset: Option<i32>,
    pub left_offset: Option<i32>,
    pub z_index: i32,
    pub z_index_auto: bool,
    pub flex_direction: FlexDirection,
    pub flex_wrap: FlexWrap,
    pub justify_content: JustifyContent,
    pub align_items: AlignItems,
    pub align_self: Option<AlignItems>,
    pub align_self_is_normal: bool,
    pub justify_self: Option<AlignItems>,
    pub justify_self_is_normal: bool,
    pub justify_self_inline: Option<InlineAxisAlignment>,
    pub flex_grow: i32,
    pub flex_shrink: i32,
    pub flex_basis: Option<i32>,
    pub flex_basis_pct: Option<i32>,
    pub row_gap: i32,
    pub column_gap: i32,
    pub align_content: AlignContent,
    pub align_content_is_normal: bool,
    pub order: i32,
    pub justify_items: AlignItems,
    pub justify_items_specified: bool,
    pub justify_items_inline: Option<InlineAxisAlignment>,
    pub box_sizing: BoxSizing,
    pub border_collapse: bool,
    pub border_spacing_x: i32,
    pub border_spacing_y: i32,
    pub table_layout_fixed: bool,
    pub float: FloatVal,
    pub clear: ClearVal,
    pub opacity: i32,
    pub visibility: Visibility,
    pub text_transform: TextTransform,
    pub color_scheme: ColorSchemeVal,
    pub appearance: AppearanceVal,
    pub container_type: ContainerTypeVal,
    pub container_names: Vec<String>,
    pub overflow_x: OverflowVal,
    pub overflow_y: OverflowVal,
    pub scroll_behavior: ScrollBehaviorVal,
    /// `overflow-anchor: none`
    pub no_scroll_anchor: bool,
    pub width_pct: Option<i32>,
    pub height_pct: Option<i32>,
    pub width_max_content: bool,
    pub width_min_content: bool,
    pub width_fit_content: bool,
    /// `min-content`, `max-content` or `fit-content`, which are the same for
    /// a height: unlike `auto` it is not stretched.
    pub height_by_content: bool,
    pub font_family: Option<Arc<str>>,
    pub letter_spacing: i32,
    pub word_spacing: i32,
    pub text_indent: i32,
    /// Additional share of the width of the block, in hundredths of a percent.
    pub text_indent_pct: i32,
    pub vertical_align: VerticalAlign,
    pub word_break: WordBreak,
    pub overflow_wrap: OverflowWrapVal,
    /// `text-wrap-style: balance`
    pub balances_lines: bool,
    pub text_overflow: TextOverflowVal,
    pub line_clamp: Option<usize>,
    pub legacy_clamp: bool,
    pub legacy_box: bool,
    pub legacy_vertical: bool,
    pub border_top: BorderSide,
    pub border_right: BorderSide,
    pub border_bottom: BorderSide,
    pub border_left: BorderSide,
    pub border_top_left_radius: i32,
    pub border_top_right_radius: i32,
    pub border_bottom_right_radius: i32,
    pub border_bottom_left_radius: i32,
    pub text_shadows: Vec<TextShadowVal>,
    /// Width / height, see `layout::replaced::RATIO`. 0 without one.
    pub aspect_ratio: i32,
    /// `auto` given as well: the ratio of the content goes first.
    pub aspect_ratio_auto: bool,
    pub text_decoration_color: u32,
    pub text_decoration_style: TextDecorationStyle,
    pub text_decoration_thickness: i32,
    pub text_underline_offset: i32,
    pub font_variant: FontVariantVal,
    pub tab_size: i32,
    pub pointer_events: PointerEventsVal,
    pub user_select: UserSelectVal,

    pub grid: Rare<GridParts>,
    pub mask: Rare<StyleMask>,
    pub backdrop: Rare<StyleBackground>,
    pub effects: Rare<StyleEffects>,
    pub generated: Rare<StyleGenerated>,
    pub mixed: Rare<StyleMixed>,
    pub columns: Rare<super::rare::ColumnParts>,
}

#[derive(Clone, PartialEq)]
pub struct PseudoStyles {
    /// Only generated pseudo-elements need style storage. Keep missing
    /// entries pointer-sized and share immutable styles between layouts.
    pub before: Vec<Option<alloc::sync::Arc<ComputedStyle>>>,
    pub after: Vec<Option<alloc::sync::Arc<ComputedStyle>>>,
    /// Those with content but without a box, for scripts. The flag tells
    /// `::after`.
    pub(crate) hidden: alloc::collections::BTreeMap<(usize, bool), alloc::sync::Arc<ComputedStyle>>,
    /// Styles of backdrops, placeholders and markers, see `parts`.
    pub(crate) parts: alloc::collections::BTreeMap<usize, alloc::sync::Arc<ComputedStyle>>,
    /// Styles of first letters.
    pub(crate) letters: crate::layout::letter::Letters,
    /// Layout consults this next to the styles. Empty outside of a pass.
    pub(crate) reuse: crate::layout::ReuseSlot,
    /// Floats on their way to the blocks beside them.
    pub(crate) around: crate::layout::Around,
    /// Where the children of a box differ from those in the document.
    pub(crate) flat: crate::layout::flat::FlatTree,
}

impl PseudoStyles {
    /// The children of a node as layout sees them.
    pub(crate) fn children<'a>(&'a self, dom: &'a crate::dom::Dom, id: usize) -> &'a [usize] {
        self.flat.children(dom, id)
    }

    pub(crate) fn store(&mut self, id: usize, after: bool, made: Option<alloc::sync::Arc<ComputedStyle>>) {
        match made {
            Some(style) if style.display == Display::None => {
                self.hidden.insert((id, after), style);
            }
            made if after => self.after[id] = made,
            made => self.before[id] = made,
        }
    }

    pub fn empty(count: usize) -> Self {
        Self {
            reuse: Default::default(),
            around: Default::default(),
            flat: Default::default(),
            hidden: Default::default(),
            letters: Default::default(),
            parts: Default::default(),
            before: alloc::vec![None; count],
            after: alloc::vec![None; count],
        }
    }
}

impl ComputedStyle {
    /// Whether a form control still has the border and background of the
    /// default stylesheet. Only then does it get the look of the browser.
    pub fn keeps_native_look(&self) -> bool {
        let sides = [&self.border_top, &self.border_right, &self.border_bottom, &self.border_left];
        let default_side = |side: &BorderSide| side.color == 0xFF767676 && match side.style {
            BorderStyleVal::Inset | BorderStyleVal::Outset => side.width == 2,
            BorderStyleVal::Solid => side.width == 1,
            _ => false,
        };
        self.appearance != AppearanceVal::None
            && sides.iter().all(|side| default_side(side))
            && matches!(self.background_color, 0xFFFFFFFF | 0xFFEFEFEF | 0xFF3B3B3B | 0xFF6B6B6B)
            && matches!(self.backdrop.background_image, BackgroundImageVal::None)
            && self.border_radius == 0 && self.border_top_left_radius == 0 && self.border_top_right_radius == 0
            && self.border_bottom_left_radius == 0 && self.border_bottom_right_radius == 0
    }
}

impl ComputedStyle {
    /// Weight and width of the letters, as fonts are filed by them.
    pub(crate) fn font_cut(&self) -> u32 {
        crate::fonts::cut_of(u32::from(self.font_weight.0), u32::from(self.font_stretch))
    }

    /// A percentage counts as nothing while its basis depends on the content.
    pub(crate) fn used_column_gap(&self, width: i32) -> i32 {
        used_gap(self.column_gap, self.columns.gap_pct, width)
    }

    pub(crate) fn used_row_gap(&self, height: Option<i32>) -> i32 {
        used_gap(self.row_gap, self.columns.row_gap_pct, height.unwrap_or(0))
    }
}

fn used_gap(px: i32, share: i32, basis: i32) -> i32 {
    if share == 0 {
        return px;
    }
    (px + (i64::from(basis.max(0)) * i64::from(share) / 10000) as i32).max(0)
}
