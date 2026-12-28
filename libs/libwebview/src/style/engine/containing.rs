//! What makes an element the containing block of its absolute descendants
//! without a position of its own (CSS Transforms 1, 3; CSS Will Change, 3;
//! CSS Containment 2, 3.3 and 3.5; Filter Effects 1, 5).
use crate::{
    css::{CssValue, Declaration, Property},
    style::{ComputedStyle, OverflowVal, Position},
};

pub(super) fn apply(style: &mut ComputedStyle, decl: &Declaration) {
    let words = match &decl.value {
        CssValue::Keyword(text) => Some(text.as_str()),
        _ => None,
    };
    let names = |wanted: &[&str]| words.is_some_and(|text| {
        text.split([',', ' ']).any(|word| wanted.iter().any(|name| word.trim().eq_ignore_ascii_case(name)))
    });
    let holds = match &decl.property {
        Property::WillChange => names(&["transform", "translate", "scale", "rotate", "perspective", "filter", "position"]),
        Property::Contain => names(&["paint", "layout", "strict", "content"]),
        _ => !matches!(decl.value, CssValue::None | CssValue::Auto | CssValue::Inherit) && !names(&["none"]),
    };
    let bit = bit(&decl.property);
    let mut new = if holds { style.effects.holds | bit } else { style.effects.holds & !bit };
    if decl.property == Property::Contain && !names(&["paint", "strict", "content"]) {
        new &= !PAINT;
    }
    if style.effects.holds != new {
        style.effects.holds = new;
    }
}

/// For the keywords that apply to every property.
pub(super) fn copy(style: &mut ComputedStyle, from: &ComputedStyle, property: &Property) {
    let bit = bit(property);
    let holds = (style.effects.holds & !bit) | (from.effects.holds & bit);
    if style.effects.holds != holds {
        style.effects.holds = holds;
    }
}

/// Paint containment, which also cuts off what lies outside of the box.
const PAINT: u16 = 256;

fn bit(property: &Property) -> u16 {
    match property {
        Property::Transform => 1,
        Property::Translate => 2,
        Property::Scale => 4,
        Property::Rotate => 8,
        Property::Perspective => 16,
        Property::Filter => 32,
        Property::WillChange => 64,
        Property::Contain => 128 | PAINT,
        _ => 0,
    }
}

impl ComputedStyle {
    /// Whether the top and the bottom padding are above zero, but too small
    /// to take any space. Margins do not collapse through them.
    /// Whether the box is a scroll container (CSS Overflow 3, section 3.1).
    pub(crate) fn scrolls(&self) -> bool {
        ![self.overflow_x, self.overflow_y].iter().all(|value| matches!(value, OverflowVal::Visible | OverflowVal::Clip))
    }

    /// Whether the content is cut off on all sides, or only left and right.
    pub(crate) fn cuts_off(&self) -> (bool, bool) {
        let all = self.scrolls() || self.effects.holds & PAINT != 0 || (self.overflow_x, self.overflow_y) == (OverflowVal::Clip, OverflowVal::Clip);
        (all, !all && self.overflow_x == OverflowVal::Clip)
    }

    pub(crate) fn has_thin_padding(&self) -> [bool; 2] {
        [(self.padding_top, self.mixed.padding_top_pct), (self.padding_bottom, self.mixed.padding_bottom_pct)]
            .map(|size| size == (0, Some(0)))
    }

    /// Whether `transform` itself is set, and not one of its relatives.
    pub(crate) fn has_transform(&self) -> bool {
        self.effects.holds & bit(&Property::Transform) != 0
    }

    /// The property `scale` comes before `transform` and so also scales the
    /// lengths in there (CSS Transforms 2, 6.1).
    pub(crate) fn scales_its_transform(&self) -> bool {
        let kinds = [Property::Transform, Property::Translate, Property::Scale].map(|kind| self.effects.holds & bit(&kind) != 0);
        kinds == [true, false, true]
    }

    /// Absolute descendants are placed in the padding box of this element.
    pub(crate) fn holds_absolute(&self) -> bool {
        self.position != Position::Static || self.is_transformed_layer()
    }

    /// A transform or something that acts like one, which also makes a
    /// stacking context.
    pub(crate) fn is_transformed_layer(&self) -> bool {
        let effects = &*self.effects;
        effects.holds != 0
            || (effects.transform_tx, effects.transform_ty, effects.transform_tx_pct, effects.transform_ty_pct) != (0, 0, 0, 0)
            || (effects.transform_sx, effects.transform_sy, effects.transform_rotate) != (1000, 1000, 0)
    }
}

#[cfg(all(test, feature = "host"))]
mod tests {
    fn view(html: &str) -> crate::WebView {
        let mut view = crate::WebView::new_headless(600, 300);
        view.set_html_no_js(html);
        view
    }

    fn bounds(view: &crate::WebView, name: &str) -> (i32, i32) {
        let dom = view.dom().unwrap();
        let node = (0..dom.nodes.len()).find(|&n| dom.attr(n, "id") == Some(name)).unwrap();
        let (x, y, _, _) = view.node_bounds(node).unwrap();
        (x, y)
    }

    #[test]
    fn transforms_and_their_relatives_hold_absolute_children() {
        for (rule, held) in [
            ("transform:translateY(0)", true), ("transform:none", false), ("will-change:transform", true),
            ("will-change:opacity", false), ("filter:blur(0)", true), ("contain:paint", true), ("contain:size", false),
            ("perspective:100px", true), ("translate:0 0", true), ("rotate:none", false), ("scale:1", true),
            ("transform:scale(1);transform:initial", false), ("color:red", false),
        ] {
            let view = view(&alloc::format!("<style>body{{margin:0}} #a{{margin:40px 0 0 30px;width:200px;height:50px;border:2px solid;{rule}}}\
                #b{{position:absolute;left:3px;top:4px;width:9px;height:9px}}</style><div id=a><p><b id=b></b></p></div>"));
            assert_eq!(bounds(&view, "b"), if held { (35, 46) } else { (3, 4) }, "{rule}");
        }
    }
}
