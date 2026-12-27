//! Values of the cascade that getComputedStyle() reports.

use crate::style::*;
use alloc::{format, string::String, sync::Arc, vec::Vec};
use libjs::{value::JsObject, JsValue};

/// A compact copy. The styles themselves belong to the page and may change
/// while a script runs in its worker.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct QueryStyle {
    position: Position,
    /// `top`, `right`, `bottom` and `left`, None for `auto`.
    offsets: [Mixed; 4],
    holds_absolute: bool,
    visibility: Visibility,
    pointer_events_none: bool,
    opacity: u8,
    color: u32,
    background: u32,
    font_size: FontSize,
    line_height: Option<i32>,
    weight: FontWeight,
    stretch: u8,
    slant: FontStyleVal,
    align: TextAlignVal,
    transform: TextTransform,
    white_space: WhiteSpace,
    sizing: BoxSizing,
    float: FloatVal,
    clear: ClearVal,
    overflow: [OverflowVal; 2],
    smooth_scroll: bool,
    z_index: Option<i32>,
    margin: [i32; 4],
    padding: [i32; 4],
    border_width: [i32; 4],
    border_style: [BorderStyleVal; 4],
    border_color: [u32; 4],
    family: Option<Arc<str>>,
    /// Most elements keep the initial values of these.
    more: Option<Arc<More>>,
}

mod effects;
pub(super) mod matrix;
pub(super) mod offsets;

/// A length of the cascade: pixels and percent, each times 100.
type Mixed = Option<(i32, i32)>;

/// Values that only few elements set.
#[derive(Clone, Debug, PartialEq, Eq)]
struct More {
    flex_direction: FlexDirection,
    flex_wrap: FlexWrap,
    flex_share: [i32; 2],
    flex_basis: Mixed,
    justify_content: JustifyContent,
    align_items: AlignItems,
    align_self: Option<AlignItems>,
    align_content: AlignContent,
    gap: [(i32, i32); 2],
    order: i32,
    grid_flow: (bool, bool),
    /// Hundredths of a pixel.
    spacing: [i32; 2],
    indent: (i32, i32),
    /// Smallest and largest width and height.
    limits: [Mixed; 4],
    radius: [i32; 4],
    object_fit: ObjectFit,
    ellipsis: TextOverflowVal,
    word_break: WordBreak,
    overflow_wrap: OverflowWrapVal,
    list: (ListStyle, ListStylePosition),
    direction: Direction,
    select: UserSelectVal,
    outline: (i32, BorderStyleVal, u32),
    clip_path: ClipPathVal,
    matrix: Option<matrix::Parts>,
    transitions: Vec<TransitionDef>,
    animations: Vec<AnimationDef>,
}

/// Names without spaces lose their quotes.
fn family_list(list: &str) -> String {
    let mut out = String::new();
    for name in list.split(',') {
        let name = name.trim().trim_matches(['"', '\'']).trim();
        let plain = name.starts_with(|c: char| c.is_alphabetic() || matches!(c, '-' | '_') || !c.is_ascii())
            && name.chars().all(|c| c.is_alphanumeric() || matches!(c, '-' | '_'));
        out.push_str(if out.is_empty() { "" } else { ", " });
        let quote = if plain { "" } else { "\"" };
        out.push_str(&format!("{quote}{name}{quote}"));
    }
    out
}

impl More {
    const INITIAL: Self = Self {
        flex_direction: FlexDirection::Row,
        flex_wrap: FlexWrap::Nowrap,
        flex_share: [0, 100],
        flex_basis: None,
        justify_content: JustifyContent::FlexStart,
        align_items: AlignItems::Stretch,
        align_self: None,
        align_content: AlignContent::Stretch,
        gap: [(0, 0); 2],
        order: 0,
        grid_flow: (false, false),
        spacing: [0; 2],
        indent: (0, 0),
        limits: [None; 4],
        radius: [0; 4],
        object_fit: ObjectFit::Fill,
        ellipsis: TextOverflowVal::Clip,
        word_break: WordBreak::Normal,
        overflow_wrap: OverflowWrapVal::Normal,
        list: (ListStyle::Disc, ListStylePosition::Outside),
        direction: Direction::Ltr,
        select: UserSelectVal::Auto,
        outline: (3, BorderStyleVal::None, 0),
        clip_path: ClipPathVal::None,
        matrix: None,
        transitions: Vec::new(),
        animations: Vec::new(),
    };

    fn new(style: &ComputedStyle) -> Self {
        // Limits below zero are percentages.
        let length = |value: i32| if value < 0 { (0, -value) } else { (value * 100, 0) };
        let px = |value: i32| (value != 0).then(|| length(value));
        let most = |value: Option<i32>| value.map(length);
        Self {
            flex_direction: style.flex_direction,
            flex_wrap: style.flex_wrap,
            flex_share: [style.flex_grow, style.flex_shrink],
            flex_basis: style.mixed.flex_basis_calc
                .or(style.flex_basis_pct.map(|share| (0, share)))
                .or(most(style.flex_basis)),
            justify_content: match style.justify_content {
                JustifyContent::Stretch => JustifyContent::FlexStart,
                other => other,
            },
            align_items: style.align_items,
            align_self: style.align_self.filter(|_| !style.align_self_is_normal),
            align_content: if style.align_content_is_normal { AlignContent::Stretch } else { style.align_content },
            gap: [(style.row_gap * 100, style.columns.row_gap_pct), (style.column_gap * 100, style.columns.gap_pct)],
            order: style.order,
            grid_flow: (style.grid.grid_auto_flow_column, style.grid.grid_auto_flow_dense),
            spacing: [style.letter_spacing, style.word_spacing],
            indent: (style.text_indent.saturating_mul(100), style.text_indent_pct),
            limits: [
                style.mixed.min_width_calc.or(px(style.min_width)),
                style.mixed.min_height_calc.or(px(style.min_height)),
                style.mixed.max_width_calc.or(most(style.max_width)),
                style.mixed.max_height_calc.or(most(style.max_height)),
            ],
            radius: [
                style.border_top_left_radius, style.border_top_right_radius,
                style.border_bottom_right_radius, style.border_bottom_left_radius,
            ],
            object_fit: style.effects.object_fit,
            ellipsis: style.text_overflow,
            word_break: style.word_break,
            overflow_wrap: style.overflow_wrap,
            list: (style.list_style.clone(), style.list_style_position),
            direction: style.direction,
            select: style.user_select,
            outline: match style.effects.outline_style {
                BorderStyleVal::None => Self::INITIAL.outline,
                line => (style.effects.outline_width, line, style.effects.outline_color),
            },
            clip_path: style.effects.clip_path.clone(),
            matrix: matrix::Parts::of(style),
            transitions: style.effects.transitions.iter().filter(|known| !known.property.is_empty()).cloned().collect(),
            animations: style.effects.animations.iter().filter(|known| !known.name.is_empty()).cloned().collect(),
        }
    }

    fn expose(&self, set: &mut impl FnMut(&str, String)) {
        effects::expose(&self.transitions, &self.animations, set);
        set("clipPath", self.clip_path.text());
        let align = |value| match value {
            AlignItems::FlexStart => "flex-start",
            AlignItems::FlexEnd => "flex-end",
            AlignItems::Center => "center",
            AlignItems::Stretch => "normal",
            AlignItems::Baseline => "baseline",
        };
        let break_word = match self.overflow_wrap {
            OverflowWrapVal::Normal => "normal",
            OverflowWrapVal::BreakWord => "break-word",
            OverflowWrapVal::Anywhere => "anywhere",
        };
        let mut word = |key: &str, value: &str| set(key, String::from(value));
        word("flexDirection", match self.flex_direction {
            FlexDirection::Row => "row",
            FlexDirection::RowReverse => "row-reverse",
            FlexDirection::Column => "column",
            FlexDirection::ColumnReverse => "column-reverse",
        });
        word("flexWrap", match self.flex_wrap {
            FlexWrap::Nowrap => "nowrap",
            FlexWrap::Wrap => "wrap",
            FlexWrap::WrapReverse => "wrap-reverse",
        });
        word("justifyContent", match self.justify_content {
            // The engine does not keep apart "normal" and "flex-start".
            JustifyContent::Stretch | JustifyContent::FlexStart => "normal",
            JustifyContent::FlexEnd => "flex-end",
            JustifyContent::Center => "center",
            JustifyContent::SpaceBetween => "space-between",
            JustifyContent::SpaceAround => "space-around",
            JustifyContent::SpaceEvenly => "space-evenly",
        });
        word("alignItems", align(self.align_items));
        word("alignSelf", self.align_self.map_or("auto", |value| if value == AlignItems::Stretch { "stretch" } else { align(value) }));
        word("alignContent", match self.align_content {
            AlignContent::Stretch => "normal",
            AlignContent::FlexStart => "flex-start",
            AlignContent::FlexEnd => "flex-end",
            AlignContent::Center => "center",
            AlignContent::SpaceBetween => "space-between",
            AlignContent::SpaceAround => "space-around",
            AlignContent::SpaceEvenly => "space-evenly",
        });
        word("gridAutoFlow", match self.grid_flow {
            (false, false) => "row",
            (false, true) => "row dense",
            (true, false) => "column",
            (true, true) => "column dense",
        });
        word("objectFit", match self.object_fit {
            ObjectFit::Fill => "fill",
            ObjectFit::Contain => "contain",
            ObjectFit::Cover => "cover",
            ObjectFit::None => "none",
            ObjectFit::ScaleDown => "scale-down",
        });
        word("textOverflow", if self.ellipsis == TextOverflowVal::Ellipsis { "ellipsis" } else { "clip" });
        word("wordBreak", match self.word_break {
            WordBreak::Normal => "normal",
            WordBreak::BreakAll => "break-all",
            WordBreak::KeepAll => "keep-all",
            WordBreak::BreakWord => "break-word",
        });
        word("overflowWrap", break_word);
        word("wordWrap", break_word);
        match &self.list.0 {
            ListStyle::Text(text) => word("listStyleType", &alloc::format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))),
            kind => word("listStyleType", kind.keyword()),
        }
        word("listStylePosition", if self.list.1 == ListStylePosition::Inside { "inside" } else { "outside" });
        word("direction", if self.direction == Direction::Rtl { "rtl" } else { "ltr" });
        word("userSelect", match self.select {
            UserSelectVal::Auto => "auto",
            UserSelectVal::None => "none",
            UserSelectVal::Text => "text",
            UserSelectVal::All => "all",
        });
        word("outlineStyle", line_name(self.outline.1));
        set("outlineWidth", format!("{}px", self.outline.0));
        if self.outline.1 != BorderStyleVal::None {
            set("outlineColor", color(self.outline.2));
        }
        let [grow, shrink] = self.flex_share.map(hundredths);
        let basis = self.flex_basis.map_or(String::from("auto"), mixed);
        set("flex", format!("{grow} {shrink} {basis}"));
        set("flexGrow", grow);
        set("flexShrink", shrink);
        set("flexBasis", basis);
        set("order", format!("{}", self.order));
        let [row, column] = self.gap.map(|gap| if gap == (0, 0) { String::from("normal") } else { mixed(gap) });
        set("gap", if row == column { row.clone() } else { format!("{row} {column}") });
        set("rowGap", row);
        set("columnGap", column);
        for (key, value) in ["letterSpacing", "wordSpacing"].iter().zip(self.spacing) {
            let normal = value == 0 && *key == "letterSpacing";
            set(key, if normal { String::from("normal") } else { format!("{}px", hundredths(value)) });
        }
        set("textIndent", mixed(self.indent));
        for (at, key) in ["minWidth", "minHeight", "maxWidth", "maxHeight"].iter().enumerate() {
            set(key, self.limits[at].map_or(String::from(if at < 2 { "0px" } else { "none" }), mixed));
        }
        // Negative radii are shares of the box.
        if self.radius.iter().all(|&radius| radius >= 0) {
            let corners = self.radius.map(|radius| format!("{radius}px"));
            for (corner, value) in ["TopLeft", "TopRight", "BottomRight", "BottomLeft"].iter().zip(&corners) {
                set(&format!("border{corner}Radius"), value.clone());
            }
            set("borderRadius", shorthand(&corners));
        }
    }
}

/// A number the engine keeps in hundredths.
fn hundredths(value: i32) -> String {
    let (sign, value) = (if value < 0 { "-" } else { "" }, value.unsigned_abs());
    match (value / 100, value % 100) {
        (whole, 0) => format!("{sign}{whole}"),
        (whole, rest) if rest % 10 == 0 => format!("{sign}{whole}.{}", rest / 10),
        (whole, rest) => format!("{sign}{whole}.{rest:02}"),
    }
}

fn mixed((px, share): (i32, i32)) -> String {
    match (px, share) {
        (px, 0) => format!("{}px", hundredths(px)),
        (0, share) => format!("{}%", hundredths(share)),
        (px, share) => format!("calc({}% {} {}px)", hundredths(share), if px < 0 { '-' } else { '+' }, hundredths(px.saturating_abs())),
    }
}

/// Values of the four sides or corners in their shortest form.
fn shorthand([first, second, third, fourth]: &[String; 4]) -> String {
    match () {
        _ if fourth != second => format!("{first} {second} {third} {fourth}"),
        _ if first != third => format!("{first} {second} {third}"),
        _ if first != second => format!("{first} {second}"),
        _ => first.clone(),
    }
}

/// Sizes of all tracks, in the notation of `grid-template-columns`.
pub(super) fn track_list(sizes: &[i32]) -> String {
    let mut text = String::new();
    for size in sizes {
        text.push_str(if text.is_empty() { "" } else { " " });
        text.push_str(&format!("{size}px"));
    }
    if text.is_empty() { String::from("none") } else { text }
}

fn line_name(style: BorderStyleVal) -> &'static str {
    match style {
        BorderStyleVal::None => "none",
        BorderStyleVal::Hidden => "hidden",
        BorderStyleVal::Solid => "solid",
        BorderStyleVal::Dashed => "dashed",
        BorderStyleVal::Dotted => "dotted",
        BorderStyleVal::Double => "double",
        BorderStyleVal::Groove => "groove",
        BorderStyleVal::Ridge => "ridge",
        BorderStyleVal::Inset => "inset",
        BorderStyleVal::Outset => "outset",
    }
}

/// CSSOM, 6.7.2: serialize an sRGB component value.
pub(super) fn color(value: u32) -> String {
    let [alpha, r, g, b] = value.to_be_bytes();
    if alpha == 255 {
        return format!("rgb({r}, {g}, {b})");
    }
    // Two decimals if they lead back to the same byte, otherwise three.
    let share = |scale: u32| (u32::from(alpha) * scale + 127) / 255;
    let short = share(100);
    let (digits, width) = if (short * 255 + 50) / 100 == u32::from(alpha) { (short, 2) } else { (share(1000), 3) };
    let text = format!("0.{digits:0width$}");
    let text = if alpha == 0 { "0" } else { text.trim_end_matches('0') };
    format!("rgba({r}, {g}, {b}, {text})")
}

impl QueryStyle {
    pub(super) fn new(style: &ComputedStyle) -> Self {
        let sides = [&style.border_top, &style.border_right, &style.border_bottom, &style.border_left];
        Self {
            position: style.position,
            offsets: [
                (style.mixed.top_calc, style.top), (style.mixed.right_calc, style.right_offset),
                (style.mixed.bottom_calc, style.bottom_offset), (style.mixed.left_calc, style.left_offset),
            ].map(|(calc, px)| calc.or(px.map(|px| (px.saturating_mul(100), 0)))),
            holds_absolute: style.holds_absolute(),
            visibility: style.visibility,
            pointer_events_none: style.pointer_events == PointerEventsVal::None,
            opacity: style.opacity.clamp(0, 255) as u8,
            color: style.color,
            background: if style.background_color_is_current { style.color } else { style.background_color },
            font_size: style.font_size,
            line_height: (style.line_height_factor != Some(crate::style::line_heights::NORMAL)).then_some(style.line_height),
            weight: style.font_weight,
            stretch: style.font_stretch,
            slant: style.font_style,
            align: style.text_align,
            transform: style.text_transform,
            white_space: style.white_space,
            sizing: style.box_sizing,
            float: style.float,
            clear: style.clear,
            // One axis cannot scroll next to one that shows everything
            // (CSS Overflow 3, section 3.1).
            overflow: [style.overflow_x, style.overflow_y].map(|value| match value {
                OverflowVal::Visible if style.scrolls() => OverflowVal::Auto,
                OverflowVal::Clip if style.scrolls() => OverflowVal::Hidden,
                value => value,
            }),
            smooth_scroll: style.scroll_behavior == crate::style::ScrollBehaviorVal::Smooth,
            z_index: (!style.z_index_auto).then_some(style.z_index),
            margin: [style.margin_top, style.margin_right, style.margin_bottom, style.margin_left],
            padding: [style.padding_top, style.padding_right, style.padding_bottom, style.padding_left],
            border_width: sides.map(|side| if matches!(side.style, BorderStyleVal::None | BorderStyleVal::Hidden) { 0 } else { side.width }),
            border_style: sides.map(|side| side.style),
            border_color: sides.map(|side| side.color),
            family: style.font_family.clone(),
            more: Some(More::new(style)).filter(|more| *more != More::INITIAL).map(Arc::new),
        }
    }

    pub(super) fn holds_absolute(&self) -> bool {
        self.holds_absolute
    }

    /// What decides how the text of an element reads.
    pub(super) fn text_rules(&self) -> (Visibility, WhiteSpace, TextTransform) {
        (self.visibility, self.white_space, self.transform)
    }

    pub(super) fn shows_overflow(&self) -> bool {
        self.overflow.iter().all(|value| matches!(value, OverflowVal::Visible | OverflowVal::Clip))
    }

    pub(super) fn scrolls_smoothly(&self) -> bool {
        self.smooth_scroll
    }

    pub(super) fn position(&self) -> Position {
        self.position
    }

    /// Widths of the left and the top border.
    pub(super) fn border_start(&self) -> (i32, i32) {
        (self.border_width[3], self.border_width[0])
    }

    /// Left and top padding, and what padding and borders take from the width
    /// and from the height.
    pub(super) fn insets(&self) -> [i32; 4] {
        let ([top, right, bottom, left], border) = (self.padding, self.border_width);
        [left, top, left + right + border[1] + border[3], top + bottom + border[0] + border[2]]
    }

    /// Margins and paddings of a box report what the layout made of them
    /// (CSSOM, 9: resolved values).
    pub(super) fn take_used(&mut self, bx: &crate::LayoutBox) {
        self.margin = [bx.margin.top, bx.margin.right, bx.margin.bottom, bx.margin.left];
        self.padding = [bx.padding.top, bx.padding.right, bx.padding.bottom, bx.padding.left];
    }

    /// The box is still the same.
    pub(super) fn keep_used(&mut self, last: &Self) {
        (self.margin, self.padding) = (last.margin, last.padding);
    }

    /// Back to the values of the style, as the box is gone.
    pub(super) fn forget_used(&mut self, style: &ComputedStyle) {
        self.margin = [style.margin_top, style.margin_right, style.margin_bottom, style.margin_left];
        self.padding = [style.padding_top, style.padding_right, style.padding_bottom, style.padding_left];
    }

    /// Floats, positioned boxes and the root are block-level (CSS Display 3, 2.7).
    pub(super) fn is_blockified(&self) -> bool {
        matches!(self.position, Position::Absolute | Position::Fixed) || self.float != FloatVal::None
    }

    pub(super) fn expose(&self, mut set: impl FnMut(&str, String)) {
        let mut word = |key: &str, value: &str| set(key, String::from(value));
        word("position", match self.position {
            Position::Static => "static",
            Position::Relative => "relative",
            Position::Absolute => "absolute",
            Position::Fixed => "fixed",
            Position::Sticky => "sticky",
        });
        word("visibility", match self.visibility {
            Visibility::Visible => "visible",
            Visibility::Hidden => "hidden",
            Visibility::Collapse => "collapse",
        });
        for (side, value) in offsets::SIDES.iter().zip(self.offsets) {
            word(side, &value.map_or(String::from("auto"), mixed));
        }
        word("pointerEvents", if self.pointer_events_none { "none" } else { "auto" });
        if let Some(family) = &self.family {
            word("fontFamily", &family_list(family));
        }
        word("fontWeight", &alloc::format!("{}", self.weight.0));
        word("fontStretch", &alloc::format!("{}%", self.stretch));
        word("fontStyle", if self.slant == FontStyleVal::Italic { "italic" } else { "normal" });
        // The engine does not keep apart "start" and "left".
        match self.align {
            TextAlignVal::Left => {}
            TextAlignVal::Center => word("textAlign", "center"),
            TextAlignVal::Right => word("textAlign", "right"),
            TextAlignVal::Justify => word("textAlign", "justify"),
        }
        word("textTransform", match self.transform {
            TextTransform::None => "none",
            TextTransform::Uppercase => "uppercase",
            TextTransform::Lowercase => "lowercase",
            TextTransform::Capitalize => "capitalize",
        });
        word("whiteSpace", match self.white_space {
            WhiteSpace::Normal => "normal",
            WhiteSpace::Pre => "pre",
            WhiteSpace::Nowrap => "nowrap",
            WhiteSpace::PreWrap => "pre-wrap",
            WhiteSpace::PreLine => "pre-line",
        });
        word("boxSizing", if self.sizing == BoxSizing::BorderBox { "border-box" } else { "content-box" });
        let float = match self.float {
            FloatVal::None => "none",
            FloatVal::Left => "left",
            FloatVal::Right => "right",
        };
        word("float", float);
        word("cssFloat", float);
        word("clear", match self.clear {
            ClearVal::None => "none",
            ClearVal::Left => "left",
            ClearVal::Right => "right",
            ClearVal::Both => "both",
        });
        let [x, y] = self.overflow.map(|value| match value {
            OverflowVal::Visible => "visible",
            OverflowVal::Clip => "clip",
            OverflowVal::Hidden => "hidden",
            OverflowVal::Scroll => "scroll",
            OverflowVal::Auto => "auto",
        });
        word("overflowX", x);
        word("overflowY", y);
        set("overflow", if x == y { String::from(x) } else { format!("{x} {y}") });
        // Recover the engine's hundredths from its 8-bit paint value.
        set("opacity", match (u32::from(self.opacity) * 100 + 127) / 255 {
            0 => String::from("0"),
            100 => String::from("1"),
            n if n % 10 == 0 => format!("0.{}", n / 10),
            n => format!("0.{n:02}"),
        });
        set("color", color(self.color));
        set("backgroundColor", color(self.background));
        set("fontSize", hundredths(self.font_size.in_hundredths()) + "px");
        set("lineHeight", self.line_height.map_or(String::from("normal"), |px| format!("{px}px")));
        set("zIndex", self.z_index.map_or(String::from("auto"), |z| format!("{z}")));
        set("outlineColor", color(self.color));
        self.more.as_deref().unwrap_or(&More::INITIAL).expose(&mut set);
        let styles = self.border_style.map(line_name);
        let px = |values: [i32; 4]| values.map(|value| format!("{value}px"));
        let mut sides = |before: &str, after: &str, values: [String; 4]| {
            for (side, value) in ["Top", "Right", "Bottom", "Left"].iter().zip(&values) {
                set(&format!("{before}{side}{after}"), value.clone());
            }
            set(&format!("{before}{after}"), shorthand(&values));
        };
        sides("margin", "", px(self.margin));
        sides("padding", "", px(self.padding));
        sides("border", "Width", px(self.border_width));
        sides("border", "Style", styles.map(String::from));
        sides("border", "Color", self.border_color.map(color));
    }
}

#[test]
fn computed_values_of_grids_and_flexible_boxes() {
    let mut page = crate::WebView::new_headless(600, 400);
    page.set_html_no_js("<style>body{margin:0}#g{display:grid;width:500px;grid-template-columns:repeat(auto-fill,minmax(90px,1fr));gap:10px 20px;\
        max-width:80%;letter-spacing:2px}#f{display:flex;flex-flow:column wrap;justify-content:center;align-items:flex-end}\
        #i{flex:2 1 30%;min-width:12px;order:3;border-radius:4px 8px;object-fit:cover;overflow-wrap:anywhere}</style>\
        <div id=g><p style='height:30px;margin:0'>a</p></div><div id=f><b id=i>x</b></div>");
    page.execute_js(&[String::from(r#"
        const g = id => getComputedStyle(document.getElementById(id));
        window.seen = [g('g').gridTemplateColumns, g('g').gridTemplateRows, g('g').rowGap, g('g').gap, g('g').maxWidth, g('g').letterSpacing,
            g('f').flexDirection, g('f').flexWrap, g('f').justifyContent, g('f').alignItems, g('f').gridTemplateColumns, g('f').gap,
            g('i').flex, g('i').minWidth, g('i').order, g('i').borderRadius, g('i').objectFit, g('i').overflowWrap, g('i').maxHeight].join('|');
    "#)]);
    let seen = page.js_runtime.eval_with_dom("window.seen", page.dom_val.as_ref().unwrap());
    assert_eq!(seen.to_js_string(), "105px 105px 105px 105px|30px|10px|10px 20px|80%|2px|column|wrap|center|flex-end|none|normal|\
        2 1 30%|12px|3|4px 8px|cover|anywhere|none");
}

#[test]
fn computed_values_come_from_the_cascade() {
    let mut page = crate::WebView::new_headless(500, 400);
    page.set_html_no_js("<style>:root{--c:#065fd4}div{color:var(--c);font-size:20px;padding:1px 2px}\
        div b{background:rgba(1,2,3,.5);text-transform:uppercase;margin-left:7px}\
        i{color:rgb(from red g r b / 50%);border:3px solid green;overflow:hidden}</style><div id=d><b id=b>x</b></div><i id=i>y</i>");
    page.execute_js(&[String::from(r#"
        const g = id => getComputedStyle(document.getElementById(id));
        const a = [g('d').color, g('d').fontSize, g('b').color, g('d').padding, g('b').backgroundColor,
            g('b').textTransform, g('b').marginLeft, g('b').fontWeight, g('i').color, g('i').borderTopWidth,
            g('i').borderColor, g('i').overflow, g('d').getPropertyValue('font-size')];
        document.getElementById('d').style.color = 'red'; a.push(g('d').color);
        window.seen = a.join('|');
    "#)]);
    let seen = page.js_runtime.eval_with_dom("window.seen", page.dom_val.as_ref().unwrap());
    assert_eq!(seen.to_js_string(), "rgb(6, 95, 212)|20px|rgb(6, 95, 212)|1px 2px|rgba(1, 2, 3, 0.5)|uppercase|7px|700|\
        rgba(0, 255, 0, 0.5)|3px|rgb(0, 128, 0)|hidden|20px|rgb(255, 0, 0)");
}

#[test]
fn computed_values_of_generated_content() {
    let mut page = crate::WebView::new_headless(500, 400);
    page.set_html_no_js("<style>body::before{content:'mobile';display:none}@media(min-width:400px){body::before{content:'wide'}}\
        #a{color:red;font-size:20px}#a::before{content:'\"x';color:blue;position:absolute;width:12px}#a::after{content:'y';font-weight:700}\
        #a.on::after{content:none}</style><p id=a>text</p><p id=b>text</p>");
    page.execute_js(&[String::from(r#"
        const a = document.getElementById('a'), g = (e, p) => getComputedStyle(e, p);
        const seen = [g(document.body, ':before').content, g(document.body, '::before').display,
            g(a, '::before').content, g(a, '::before').color, g(a, '::before').display, g(a, '::before').width,
            g(a, '::before').getPropertyValue('position'), g(a, '::after').color, g(a, '::after').fontWeight,
            g(b, '::before').content, g(b, '::after').display, g(a, null).color, g(a, '').fontSize];
        a.className = 'on'; seen.push(g(a, '::after').content, g(a, '::before').content);
        window.seen = seen.join('|');
    "#)]);
    let seen = page.js_runtime.eval_with_dom("window.seen", page.dom_val.as_ref().unwrap());
    assert_eq!(seen.to_js_string(), "\"wide\"|none|\"\\\"x\"|rgb(0, 0, 255)|block|12px|absolute|rgb(255, 0, 0)|700|\
        none|inline|rgb(255, 0, 0)|20px|none|\"\\\"x\"");
}

#[test]
fn detached_elements_have_no_computed_values() {
    let mut page = crate::WebView::new_headless(500, 400);
    page.set_html_no_js("<style>div{color:red}</style><p id=a></p>");
    page.execute_js(&[String::from(r#"
        const d = document.createElement('div'), s = getComputedStyle(d), a = document.getElementById('a');
        const seen = [s.color === '', s.display === '', s.getPropertyValue('width') === ''];
        a.appendChild(d); seen.push(getComputedStyle(d).color);
        a.remove(); seen.push(getComputedStyle(a).display === '', getComputedStyle(d).color === '');
        window.seen = seen.join('|');
    "#)]);
    let seen = page.js_runtime.eval_with_dom("window.seen", page.dom_val.as_ref().unwrap());
    assert_eq!(seen.to_js_string(), "true|true|true|rgb(255, 0, 0)|true|true");
}

/// Finished objects of the styles asked for last. Pages look at many equal
/// elements, and each object has over a hundred entries.
#[derive(Clone, Default)]
pub(super) struct Prepared(alloc::rc::Rc<core::cell::RefCell<Vec<(QueryStyle, [JsObject; 2])>>>);

impl Prepared {
    const KEPT: usize = 24;

    /// The values of the style. With `defaults` also those the engine does
    /// not compute, except for what depends on the layout.
    pub(super) fn object(&self, style: &QueryStyle, defaults: bool) -> JsObject {
        let mut kept = self.0.borrow_mut();
        let at = kept.iter().position(|(known, _)| known == style).unwrap_or_else(|| {
            let mut plain = JsObject::new();
            style.expose(|key, value| plain.set(key.into(), JsValue::String(value.into())));
            let mut full = plain.clone();
            for &(key, value) in DEFAULTS {
                if !full.has_own(key) {
                    full.set(key.into(), JsValue::String(String::from(value).into()));
                }
            }
            if kept.len() == Self::KEPT {
                kept.remove(0);
            }
            kept.push((style.clone(), [plain, full]));
            kept.len() - 1
        });
        kept[at].1[usize::from(defaults)].clone()
    }
}

/// What commonly queried properties say if nothing sets them.
pub(super) const DEFAULTS: &[(&str, &str)] = &[
    ("visibility", "visible"),
    ("opacity", "1"),
    ("position", "static"),
    ("overflow", "visible"),
    ("pointerEvents", "auto"),
    ("userSelect", "auto"),
    ("float", "none"),
    ("clear", "none"),
    ("boxSizing", "content-box"),
    ("zIndex", "auto"),
    ("cursor", "auto"),
    ("textAlign", "start"),
    ("textDecoration", "none"),
    ("textTransform", "none"),
    ("whiteSpace", "normal"),
    ("wordBreak", "normal"),
    ("overflowWrap", "normal"),
    ("lineHeight", "normal"),
    ("fontStyle", "normal"),
    ("fontWeight", "400"),
    ("fontStretch", "100%"),
    ("fontSize", "16px"),
    ("fontFamily", "serif"),
    ("color", "rgb(0, 0, 0)"),
    ("backgroundColor", "rgba(0, 0, 0, 0)"),
    ("margin", "0px"),
    ("marginTop", "0px"),
    ("marginRight", "0px"),
    ("marginBottom", "0px"),
    ("marginLeft", "0px"),
    ("padding", "0px"),
    ("paddingTop", "0px"),
    ("paddingRight", "0px"),
    ("paddingBottom", "0px"),
    ("paddingLeft", "0px"),
    ("borderStyle", "none"),
    ("borderWidth", "0px"),
    ("borderColor", "rgb(0, 0, 0)"),
    ("maxWidth", "none"),
    ("maxHeight", "none"),
    ("minWidth", "0px"),
    ("minHeight", "0px"),
    ("top", "auto"),
    ("right", "auto"),
    ("bottom", "auto"),
    ("left", "auto"),
    ("transform", "none"),
    ("verticalAlign", "baseline"),
];

/// The same for those a layout decides about.
pub(super) const LAYOUT_DEFAULTS: &[(&str, &str)] = &[("display", "block"), ("width", "auto"), ("height", "auto")];
