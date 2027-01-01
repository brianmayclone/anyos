#[derive(Clone)]
pub struct Stylesheet {
    pub(crate) user_agent: bool,
    /// Node index, then import indices, terminated by MAX so imports sort
    /// before the importing sheet. Unattached sheets keep insertion order.
    pub source_order: Vec<usize>,
    /// Set if the owner is not the first entry of `source_order`: the shadow
    /// root that adopted the sheet, or None for the document.
    pub(crate) owned_by: Option<Option<usize>>,
    /// The text of a linked sheet that scripts may read, see
    /// `WebView::sheet_is_readable`.
    pub text: Option<alloc::sync::Arc<str>>,
    /// What scripts made of `text`. The rules are those of this text.
    pub(crate) edited: Option<String>,
    pub rules: Vec<Rule>,
    pub layer_order: Vec<String>,
    pub media_rules: Vec<MediaRule>,
    pub keyframes: Vec<KeyframeSet>,
    pub imports: Vec<String>,
    pub font_faces: Vec<FontFaceRule>,
    pub(crate) properties: Vec<PropertyRule>,
}

/// A custom property with a type (CSS Properties and Values API 1).
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct PropertyRule {
    pub name: String,
    /// Any syntax but `*`: relative lengths count where the value is set.
    pub typed: bool,
    pub inherits: bool,
    pub initial: Option<String>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum FontDisplay {
    Auto,
    Block,
    Swap,
    Fallback,
    Optional,
}

#[derive(Clone)]
pub struct FontFaceRule {
    pub family: String,
    pub src_url: String,
    /// The weight, and above 16 bits a width in percent that is not 100.
    pub weight: u32,
    /// The first and the last weight, which differ for variable fonts.
    pub(crate) weights: (u32, u32),
    /// The same for the width.
    pub(crate) widths: (u32, u32),
    pub italic: bool,
    pub display: FontDisplay,
    /// The first and last characters of `unicode-range`, empty for all.
    pub(crate) ranges: Vec<(u32, u32)>,
}

#[derive(Clone)]
pub struct KeyframeSet {
    pub name: String,
    pub stops: Vec<KeyframeStop>,
}

#[derive(Clone)]
pub struct KeyframeStop {
    /// In thousandths.
    pub offset: i32,
    pub declarations: Vec<Declaration>,
}

#[derive(Clone)]
pub struct MediaRule {
    /// Number of ordinary rules preceding this block in the same sheet.
    pub insert_at: usize,
    pub query: MediaQuery,
    pub rules: Vec<Rule>,
}

/// `@container` rules around a style rule.
#[derive(Clone)]
pub struct ContainerQuery {
    pub name: Option<String>,
    pub condition: MediaExpr,
    /// The next enclosing `@container` rule, which can ask another container.
    pub outer: Option<Box<ContainerQuery>>,
}

#[derive(Clone)]
pub struct MediaQuery(pub(crate) MediaExpr);

/// Output device for a single evaluation. A sheet can serve both layouts.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Medium {
    Screen,
    Print,
}

#[derive(Clone)]
pub enum MediaExpr {
    Medium(Medium),
    Known(bool),
    Unknown,
    Not(Box<MediaExpr>),
    All(Vec<MediaExpr>),
    Any(Vec<MediaExpr>),
    Size(MediaSize, MediaCompare, f32),
    Resolution(MediaCompare, f32),
    Scheme { dark: bool },
    /// `style(--name)` or `style(--name: value)` in a container query.
    Style { name: String, value: Option<String> },
}

#[derive(Clone, Copy)]
pub enum MediaSize {
    Width,
    Height,
    Ratio,
}

#[derive(Clone, Copy)]
pub enum MediaCompare {
    Less,
    AtMost,
    Equal,
    AtLeast,
    More,
}

#[derive(Clone)]
pub struct Rule {
    // Parsed selectors and declarations stay immutable when the cascade
    // resolves layer order and filters media rules for each viewport.
    pub selectors: alloc::sync::Arc<[Selector]>,
    pub declarations: alloc::sync::Arc<[Declaration]>,
    pub layer_name: Option<String>,
    pub layer_index: Option<usize>,
    pub container_query: Option<ContainerQuery>,
}

#[derive(Clone)]
pub enum Selector {
    Simple(SimpleSelector),
    Descendant(Box<Selector>, SimpleSelector),
    Child(Box<Selector>, SimpleSelector),
    AdjacentSibling(Box<Selector>, SimpleSelector),
    GeneralSibling(Box<Selector>, SimpleSelector),
    Universal,
}

#[derive(Clone)]
pub struct SimpleSelector {
    pub tag: Option<Tag>,
    pub custom_tag: Option<String>,
    pub id: Option<String>,
    pub classes: Vec<String>,
    pub attrs: Vec<AttrSelector>,
    pub pseudo_classes: Vec<PseudoClass>,
    pub pseudo_element: Option<PseudoElement>,
}

#[derive(Clone)]
pub struct AttrSelector {
    pub name: String,
    pub op: AttrOp,
    pub value: Option<String>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum AttrOp {
    Exists,
    Exact,
    Contains,
    Prefix,
    Suffix,
    Substring,
    DashMatch,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum PseudoElement {
    Before,
    After,
    FirstLetter,
    /// Behind a modal dialog.
    Backdrop,
    /// The hint in an empty text field.
    Placeholder,
    /// The bullet or number of a list item.
    Marker,
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Combinator {
    Descendant,
    Child,
    AdjacentSibling,
    GeneralSibling,
}

/// Steps from the :has() subject to a matching element, in source order.
pub type RelativeSelector = Vec<(Combinator, SimpleSelector)>;

/// `:nth-child()` and its relatives: positions A*n+B, counted from one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Nth {
    pub a: i32,
    pub b: i32,
    pub from_end: bool,
    pub of_type: bool,
}

impl Nth {
    /// `name` is lowercase. None if it is not one of these pseudo-classes or
    /// the argument is not a valid An+B.
    pub fn parse(name: &str, argument: &str) -> Option<Self> {
        let (from_end, of_type) = match name {
            "nth-child" => (false, false),
            "nth-last-child" => (true, false),
            "nth-of-type" => (false, true),
            "nth-last-of-type" => (true, true),
            _ => return None,
        };
        let text = argument.trim().to_ascii_lowercase();
        let number = |text: &str| -> Option<i32> {
            let digits = text.strip_prefix(['+', '-']).unwrap_or(text);
            let valid = !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit());
            let value: i64 = valid.then(|| digits.parse().unwrap_or(i64::from(i32::MAX)))?;
            let value = value.min(i64::from(i32::MAX)) as i32;
            Some(if text.starts_with('-') { -value } else { value })
        };
        let (a, b) = match text.as_str() {
            "odd" => (2, 1),
            "even" => (2, 0),
            text => match text.split_once('n') {
                None => (0, number(text)?),
                Some((step, offset)) => {
                    let step = match step {
                        "" | "+" => 1,
                        "-" => -1,
                        step => number(step)?,
                    };
                    let offset = offset.trim();
                    let offset = if offset.is_empty() {
                        0
                    } else {
                        // Spaces may surround the sign, which is required.
                        let digits = offset.strip_prefix(['+', '-'])?.trim_start();
                        let value = digits.bytes().next()?.is_ascii_digit().then(|| number(digits))??;
                        if offset.starts_with('-') { -value } else { value }
                    };
                    (step, offset)
                }
            },
        };
        Some(Self { a, b, from_end, of_type })
    }

    pub fn matches(&self, position: u32) -> bool {
        let distance = i64::from(position) - i64::from(self.b);
        let step = i64::from(self.a);
        if step == 0 { distance == 0 } else { distance % step == 0 && distance / step >= 0 }
    }

    /// Largest position that has to be told apart from all later ones.
    pub fn horizon(&self) -> u64 {
        if self.a > 1 { u64::MAX } else { self.b.max(1) as u64 }
    }
}

#[derive(Clone)]
pub enum PseudoClass {
    Hover,
    Active,
    Focus,
    Link,
    Visited,
    FirstChild,
    LastChild,
    Nth(Nth),
    OnlyChild,
    OnlyOfType,
    FirstOfType,
    LastOfType,
    Not(Vec<Selector>),
    Is(Vec<Selector>),
    Where(Vec<Selector>),
    /// `:host(…)`: the host, if it matches in its own tree.
    HostMatches(Vec<Selector>),
    /// `::slotted(…)`. The rest of the compound describes the slot.
    Slotted(Vec<Selector>),
    /// `::part(…)` with its names. What stands before it describes the host,
    /// what follows the element within.
    Part(Vec<String>),
    Has(Vec<RelativeSelector>),
    /// `:lang(…)` with its languages.
    Lang(Vec<String>),
    Empty,
    Checked,
    Disabled,
    Enabled,
    Root,
    Host,
    FocusVisible,
    FocusWithin,
    PlaceholderShown,
    Modal,
    PopoverOpen,
    /// Built-in, or a custom element whose definition has arrived.
    Defined,
    Required,
    Optional,
    ReadOnly,
    ReadWrite,
    Valid,
    Invalid,
    InRange,
    OutOfRange,
    Default,
    Indeterminate,
    Unsupported,
}

#[derive(Clone)]
pub struct Declaration {
    pub property: Property,
    pub value: CssValue,
    pub important: bool,
}

/// Properties that only drawings have, besides `fill` and `stroke`. The first
/// one is a color, the others keep their text for the SVG parser.
pub const SVG_LOOKS: [&str; 11] = [
    "stop-color", "stop-opacity", "fill-opacity", "fill-rule", "stroke-opacity", "stroke-width", "stroke-linecap",
    "stroke-linejoin", "stroke-miterlimit", "stroke-dasharray", "stroke-dashoffset",
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Property {
    Display,
    Color,
    SvgFill,
    SvgStroke,
    /// Another property of drawings, by its place in `SVG_LOOKS`.
    SvgLook(u8),
    BackgroundColor,
    Background,
    FontSize,
    FontWeight,
    FontStretch,
    FontStyle,
    Direction,
    WritingMode,
    TextAlign,
    TextDecoration,
    TextIndent,
    LineHeight,
    VerticalAlign,
    InlineSize,
    BlockSize,
    Width,
    Height,
    MaxWidth,
    MinWidth,
    MaxHeight,
    MinHeight,
    Margin,
    MarginTop,
    MarginRight,
    MarginBottom,
    MarginLeft,
    Padding,
    PaddingTop,
    PaddingRight,
    PaddingBottom,
    PaddingLeft,
    Border,
    BorderTop,
    BorderRight,
    BorderBottom,
    BorderLeft,
    BorderColor,
    BorderWidth,
    BorderStyle,
    BorderRadius,
    ListStyle,
    ListStyleType,
    ListStylePosition,
    CaptionSide,
    WhiteSpace,
    Overflow,
    OverflowX,
    OverflowY,
    Position,
    Top,
    Right,
    Bottom,
    Left,
    ZIndex,
    FlexDirection,
    FlexWrap,
    FlexFlow,
    JustifyContent,
    AlignItems,
    AlignSelf,
    JustifySelf,
    PlaceItems,
    PlaceSelf,
    PlaceContent,
    AlignContent,
    FlexGrow,
    FlexShrink,
    FlexBasis,
    Flex,
    Gap,
    RowGap,
    ColumnGap,
    Order,
    Columns,
    ColumnCount,
    ColumnWidth,
    ColumnFill,
    ColumnSpan,
    ColumnRule,
    ColumnRuleWidth,
    ColumnRuleStyle,
    ColumnRuleColor,
    BreakBefore,
    BreakAfter,
    BreakInside,
    BoxSizing,
    Float,
    Clear,
    Opacity,
    Visibility,
    TextTransform,
    Cursor,
    FontFamily,
    LetterSpacing,
    WordSpacing,
    WordBreak,
    OverflowWrap,
    TextWrapMode,
    TextWrapStyle,
    TextOverflow,
    LineClamp,
    WebkitLineClamp,
    WebkitBoxOrient,
    BorderTopWidth,
    BorderRightWidth,
    BorderBottomWidth,
    BorderLeftWidth,
    BorderTopColor,
    BorderRightColor,
    BorderBottomColor,
    BorderLeftColor,
    BorderTopStyle,
    BorderRightStyle,
    BorderBottomStyle,
    BorderLeftStyle,
    BorderTopLeftRadius,
    BorderTopRightRadius,
    BorderBottomRightRadius,
    BorderBottomLeftRadius,
    Outline,
    OutlineColor,
    OutlineStyle,
    OutlineWidth,
    OutlineOffset,
    BoxShadow,
    TextShadow,
    BackgroundImage,
    BackgroundOrigin,
    BackgroundPosition,
    BackgroundPositionX,
    BackgroundPositionY,
    BackgroundRepeat,
    BackgroundSize,
    Transform,
    Translate,
    Scale,
    Rotate,
    TransformOrigin,
    Perspective,
    WillChange,
    Contain,
    Content,
    ObjectFit,
    Filter,
    AspectRatio,
    Inset,
    ClipPath,
    Clip,
    TextDecorationColor,
    TextDecorationStyle,
    TextDecorationThickness,
    TextUnderlineOffset,
    FontVariant,
    TabSize,
    CounterReset,
    CounterIncrement,
    BorderCollapse,
    BorderSpacing,
    TableLayout,
    Transition,
    TransitionProperty,
    TransitionDuration,
    TransitionTimingFunction,
    TransitionDelay,
    Animation,
    AnimationName,
    AnimationDuration,
    AnimationTimingFunction,
    AnimationDelay,
    AnimationIterationCount,
    AnimationDirection,
    AnimationFillMode,
    AnimationPlayState,
    GridTemplateColumns,
    GridTemplateRows,
    GridTemplateAreas,
    GridTemplate,
    GridAutoColumns,
    GridAutoRows,
    GridAutoFlow,
    Grid,
    JustifyItems,
    GridColumn,
    GridColumnStart,
    GridColumnEnd,
    GridRow,
    GridRowStart,
    GridRowEnd,
    GridArea,
    Mask,
    MaskImage,
    MaskPosition,
    MaskRepeat,
    MaskSize,
    MaskClip,
    MaskOrigin,
    MaskComposite,
    BorderImage,
    BorderImageSource,
    BorderImageSlice,
    BorderImageWidth,
    BorderImageOutset,
    BorderImageRepeat,
    PointerEvents,
    UserSelect,
    BackdropFilter,
    PaddingInline,
    PaddingBlock,
    MarginInline,
    MarginBlock,
    InsetInline,
    InsetBlock,
    BorderInline,
    TextDecorationLine,
    BorderBlock,
    BorderInlineWidth,
    BorderBlockWidth,
    BorderInlineStyle,
    BorderBlockStyle,
    BorderInlineColor,
    BorderBlockColor,
    Appearance,
    AccentColor,
    BackgroundClip,
    ColorScheme,
    ContainerType,
    ContainerName,
    ScrollBehavior,
    OverflowAnchor,
    Resize,
    ObjectPosition,
    /// Every property but font size and writing mode, which come first.
    All,
    /// A `font` shorthand with variables, for the font size only.
    Font,
    /// The same shorthand for everything else.
    FontDetails,
    CustomProperty(String),
}

#[derive(Clone, PartialEq)]
pub enum CssValue {
    Keyword(String),
    Color(u32),
    Length(i32, Unit),
    Percentage(i32),
    Number(i32),
    Auto,
    None,
    Inherit,
    Var(String, Option<Box<CssValue>>),
    Calc(i32, i32),
    /// Resolve against the live viewport during the cascade, including on resize.
    ViewportMath(String),
    CurrentColor,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Unit {
    Px,
    Em,
    Rem,
    In,
    Cm,
    Mm,
    Pt,
    Pc,
    Q,
    Percent,
    Fr,
    Vw,
    Vh,
    Vmin,
    Vmax,
}

impl Selector {
    pub fn specificity(&self) -> (u32, u32, u32) {
        match self {
            Selector::Universal => (0, 0, 0),
            Selector::Simple(s) => s.specificity(),
            Selector::Descendant(ancestor, leaf)
            | Selector::Child(ancestor, leaf)
            | Selector::AdjacentSibling(ancestor, leaf)
            | Selector::GeneralSibling(ancestor, leaf) => {
                let (a1, b1, c1) = ancestor.specificity();
                let (a2, b2, c2) = leaf.specificity();
                (a1 + a2, b1 + b2, c1 + c2)
            }
        }
    }

    pub fn pseudo_element(&self) -> Option<PseudoElement> {
        match self {
            Selector::Simple(s) => s.pseudo_element,
            Selector::Descendant(_, leaf)
            | Selector::Child(_, leaf)
            | Selector::AdjacentSibling(_, leaf)
            | Selector::GeneralSibling(_, leaf) => leaf.pseudo_element,
            Selector::Universal => None,
        }
    }
}

impl SimpleSelector {
    fn specificity(&self) -> (u32, u32, u32) {
        let ids = if self.id.is_some() { 1 } else { 0 };
        let classes = self.classes.len() as u32 + self.attrs.len() as u32;
        let tags = if self.tag.is_some() { 1 } else { 0 }
            + if self.pseudo_element.is_some() { 1 } else { 0 };
        let mut result = (ids, classes, tags);
        for pseudo in &self.pseudo_classes {
            let weight = match pseudo {
                PseudoClass::Where(_) => (0, 0, 0),
                PseudoClass::Is(list) | PseudoClass::Not(list) => {
                    list.iter().map(Selector::specificity).max().unwrap_or_default()
                }
                PseudoClass::Has(list) => list.iter().map(|chain| {
                    chain.iter().fold((0, 0, 0), |(a, b, c), (_, step)| {
                        let (x, y, z) = step.specificity();
                        (a + x, b + y, c + z)
                    })
                }).max().unwrap_or_default(),
                PseudoClass::HostMatches(list) | PseudoClass::Slotted(list) => {
                    let (a, b, c) = list.iter().map(Selector::specificity).max().unwrap_or_default();
                    let host = matches!(pseudo, PseudoClass::HostMatches(_)) as u32;
                    (a, b + host, c + 1 - host)
                }
                PseudoClass::Part(_) => (0, 0, 1),
                _ => (0, 1, 0),
            };
            result.0 += weight.0;
            result.1 += weight.1;
            result.2 += weight.2;
        }
        result
    }
}

impl Stylesheet {
    /// The node whose tree this sheet applies to, None for the document.
    pub(crate) fn owner(&self) -> Option<usize> {
        self.owned_by.unwrap_or_else(|| self.source_order.first().copied())
    }
}
