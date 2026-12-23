//! Values of the cascade that getComputedStyle() reports.

use crate::style::*;
use alloc::{format, string::String};

/// A compact copy. The styles themselves belong to the page and may change
/// while a script runs in its worker.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct QueryStyle {
    position: Position,
    visibility: Visibility,
    pointer_events_none: bool,
    opacity: u8,
    color: u32,
    background: u32,
    font_size: i32,
    line_height: i32,
    weight: FontWeight,
    slant: FontStyleVal,
    align: TextAlignVal,
    transform: TextTransform,
    white_space: WhiteSpace,
    sizing: BoxSizing,
    float: FloatVal,
    clear: ClearVal,
    overflow: [OverflowVal; 2],
    z_index: Option<i32>,
    margin: [i32; 4],
    padding: [i32; 4],
    border_width: [i32; 4],
    border_style: [BorderStyleVal; 4],
    border_color: [u32; 4],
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
            visibility: style.visibility,
            pointer_events_none: style.pointer_events == PointerEventsVal::None,
            opacity: style.opacity.clamp(0, 255) as u8,
            color: style.color,
            background: if style.background_color_is_current { style.color } else { style.background_color },
            font_size: style.font_size,
            line_height: style.line_height,
            weight: style.font_weight,
            slant: style.font_style,
            align: style.text_align,
            transform: style.text_transform,
            white_space: style.white_space,
            sizing: style.box_sizing,
            float: style.float,
            clear: style.clear,
            overflow: [style.overflow_x, style.overflow_y],
            z_index: (!style.z_index_auto).then_some(style.z_index),
            margin: [style.margin_top, style.margin_right, style.margin_bottom, style.margin_left],
            padding: [style.padding_top, style.padding_right, style.padding_bottom, style.padding_left],
            border_width: sides.map(|side| if matches!(side.style, BorderStyleVal::None | BorderStyleVal::Hidden) { 0 } else { side.width }),
            border_style: sides.map(|side| side.style),
            border_color: sides.map(|side| side.color),
        }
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
        word("pointerEvents", if self.pointer_events_none { "none" } else { "auto" });
        word("fontWeight", &alloc::format!("{}", self.weight.0));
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
        set("fontSize", format!("{}px", self.font_size));
        if self.line_height > 0 {
            set("lineHeight", format!("{}px", self.line_height));
        }
        set("zIndex", self.z_index.map_or(String::from("auto"), |z| format!("{z}")));
        let styles = self.border_style.map(|style| match style {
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
        });
        let px = |values: [i32; 4]| values.map(|value| format!("{value}px"));
        let mut sides = |before: &str, after: &str, values: [String; 4]| {
            for (side, value) in ["Top", "Right", "Bottom", "Left"].iter().zip(&values) {
                set(&format!("{before}{side}{after}"), value.clone());
            }
            let [top, right, bottom, left] = &values;
            let text = match () {
                _ if left != right => format!("{top} {right} {bottom} {left}"),
                _ if top != bottom => format!("{top} {right} {bottom}"),
                _ if top != right => format!("{top} {right}"),
                _ => top.clone(),
            };
            set(&format!("{before}{after}"), text);
        };
        sides("margin", "", px(self.margin));
        sides("padding", "", px(self.padding));
        sides("border", "Width", px(self.border_width));
        sides("border", "Style", styles.map(String::from));
        sides("border", "Color", self.border_color.map(color));
    }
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
