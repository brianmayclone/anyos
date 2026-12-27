//! Used size of replaced elements (CSS 2, 10.3.2 to 10.7, and CSS Sizing 4,
//! section 5): images, canvases, videos and embedded pages.

use crate::css::deferred::percent_of;
use crate::style::{BoxSizing, ComputedStyle};

/// `aspect-ratio` is stored as width / height in this fixed-point scale.
pub(crate) const RATIO: i64 = 10_000;

fn scale(size: i32, numerator: i64, divisor: i64) -> i32 {
    ((size as i64 * numerator + divisor / 2) / divisor.max(1)).clamp(0, i32::MAX as i64) as i32
}

/// Height that belongs to a width by the `aspect-ratio` of a box.
pub(super) fn ratio_height(style: &ComputedStyle, width: i32) -> i32 {
    scale(width, RATIO, style.aspect_ratio as i64)
}

/// Width that belongs to a height by the `aspect-ratio` of a box.
pub(super) fn ratio_width(style: &ComputedStyle, height: i32) -> i32 {
    scale(height, style.aspect_ratio as i64, RATIO)
}

/// Which box the ratio is about (CSS Sizing 4, section 5.1).
fn ratio_of_border_box(style: &ComputedStyle) -> bool {
    style.box_sizing == BoxSizing::BorderBox && !style.aspect_ratio_auto
}

/// Outer height by the ratio. `edges` are padding and border across and down.
pub(super) fn ratio_outer_height(style: &ComputedStyle, content_width: i32, edges: (i32, i32)) -> i32 {
    if ratio_of_border_box(style) {
        ratio_height(style, content_width + edges.0).max(edges.1)
    } else {
        ratio_height(style, content_width) + edges.1
    }
}

/// Outer width by the ratio, from the height that `box-sizing` is about.
pub(super) fn ratio_outer_width(style: &ComputedStyle, height: i32, edges: (i32, i32)) -> i32 {
    if ratio_of_border_box(style) {
        return ratio_width(style, height).max(edges.0);
    }
    let content = if style.box_sizing == BoxSizing::BorderBox { height - edges.1 } else { height };
    ratio_width(style, content.max(0)) + edges.0
}

/// What the content brings along: its size (0 if unknown) and its ratio.
#[derive(Clone, Copy)]
pub(super) struct Natural {
    pub size: (i32, i32),
    pub ratio: Option<(i32, i32)>,
    /// Only the ratio is known: without other sizes it takes the width there
    /// is (CSS 2, 10.3.2).
    pub fills: bool,
}

/// The space around a replaced element.
#[derive(Clone, Copy)]
pub(super) struct Surroundings {
    /// Width percentages refer to, `None` while a parent measures itself.
    pub width: Option<i32>,
    /// Height percentages refer to, not positive if it is not definite.
    pub height: i32,
    /// Padding and border, horizontally and vertically.
    pub edges: (i32, i32),
}

/// Size of the content box.
pub(super) fn used_size(style: &ComputedStyle, natural: Natural, around: Surroundings) -> (i32, i32) {
    let border_box = matches!(style.box_sizing, BoxSizing::BorderBox);
    let content = |size: i32, edges: i32| if border_box { size - edges } else { size }.max(0);
    let across = |size: i32| content(size, around.edges.0);
    let down = |size: i32| content(size, around.edges.1);
    let share = |(px100, pct): (i32, i32), base: i32| px100 / 100 + percent_of(base, pct);
    // A percentage of something that is not known yet behaves as `auto`.
    let of_width = |calc: (i32, i32)| match around.width {
        Some(base) => Some(share(calc, base.max(0))),
        None => (calc.1 == 0).then_some(calc.0 / 100),
    };
    let of_height = |calc: (i32, i32)| (calc.1 == 0 || around.height > 0).then(|| share(calc, around.height.max(0)));
    // Limits keep percentages as negative numbers.
    let limit = |value: i32| if value < 0 { (0, -value) } else { (value.saturating_mul(100), 0) };

    let width = style.width
        .or_else(|| of_width((0, style.width_pct?)))
        .or_else(|| of_width(style.mixed.width_calc?))
        .map(across);
    let height = style.height
        .or_else(|| of_height((0, style.height_pct?)))
        .or_else(|| of_height(style.mixed.height_calc?))
        .map(down);
    let max_w = style.mixed.max_width_calc.or(style.max_width.map(limit)).and_then(of_width).map_or(i32::MAX, across);
    let max_h = style.mixed.max_height_calc.or(style.max_height.map(limit)).and_then(of_height).map_or(i32::MAX, down);
    let min_w = style.mixed.min_width_calc.or(Some(limit(style.min_width))).and_then(of_width).map_or(0, across);
    let min_h = style.mixed.min_height_calc.or(Some(limit(style.min_height))).and_then(of_height).map_or(0, down);
    let fit_w = |w: i32| w.min(max_w).max(min_w);
    let fit_h = |h: i32| h.min(max_h).max(min_h);

    let preferred = (style.aspect_ratio as i64, RATIO);
    let ratio = match natural.ratio.filter(|&(w, h)| w > 0 && h > 0) {
        Some((w, h)) if style.aspect_ratio <= 0 || style.aspect_ratio_auto => Some((w as i64, h as i64)),
        _ => Some(preferred).filter(|&(ratio, _)| ratio > 0),
    };
    let height_for = |w: i32| ratio.map(|(rw, rh)| scale(w, rh, rw));
    let width_for = |h: i32| ratio.map(|(rw, rh)| scale(h, rw, rh));

    match (width, height) {
        (Some(w), Some(h)) => (fit_w(w), fit_h(h)),
        (Some(w), None) => {
            let w = fit_w(w);
            (w, fit_h(height_for(w).unwrap_or(natural.size.1)))
        }
        (None, Some(h)) => {
            let h = fit_h(h);
            (fit_w(width_for(h).unwrap_or(natural.size.0)), h)
        }
        (None, None) => {
            let (mut w, mut h) = natural.size;
            if natural.fills {
                // A percentage keeps the default size in a parent that
                // measures itself.
                w = match around.width {
                    Some(width) => (width - style.margin_left - style.margin_right - around.edges.0).max(0),
                    None if style.width_pct.is_some() || style.mixed.width_calc.is_some() => w,
                    None => 0,
                };
                h = height_for(w).unwrap_or(h);
            }
            if style.aspect_ratio > 0 && !style.aspect_ratio_auto {
                h = height_for(w).unwrap_or(h);
            }
            // Limits keep the ratio as long as the other one allows it.
            for (w_limit, h_limit) in [(max_w, max_h), (min_w, min_h)] {
                let upper = w_limit == max_w && h_limit == max_h;
                if if upper { w > w_limit } else { w < w_limit } {
                    w = w_limit;
                    h = height_for(w).unwrap_or(h);
                }
                if if upper { h > h_limit } else { h < h_limit } {
                    h = h_limit;
                    w = width_for(h).unwrap_or(w);
                }
            }
            (fit_w(w), fit_h(h))
        }
    }
}

#[cfg(all(test, feature = "host"))]
mod tests {
    fn size(markup: &str) -> (i32, i32) {
        let mut page = crate::WebView::new_headless(400, 600);
        page.set_html_no_js(&alloc::format!("<style>body{{margin:0}}</style>{markup}"));
        let dom = page.dom().unwrap();
        let id = (0..dom.nodes.len()).find(|&id| dom.attr(id, "id") == Some("x")).unwrap();
        let (_, _, width, height) = page.node_bounds(id).unwrap();
        (width, height)
    }

    #[test]
    fn size_attributes_are_hints_that_any_rule_replaces() {
        for (attributes, css, expected) in [
            ("width=200 height=100", "", (200, 100)),
            ("width=200 height=100", "width:100%", (400, 100)),
            ("width=200 height=100", "width:100%;height:auto", (400, 200)),
            ("width=800 height=400", "max-width:100%;height:auto", (400, 200)),
            ("width=800 height=400", "max-width:100%", (400, 400)),
            ("width=50%", "aspect-ratio:2/1", (200, 100)),
        ] {
            let markup = alloc::format!("<img id=x {attributes} style='display:block;{css}'>");
            assert_eq!(size(&markup), expected, "{attributes} {css}");
        }
    }

    #[test]
    fn a_drawing_takes_attributes_percentages_and_the_ratio_of_its_view_box() {
        for (attributes, css, expected) in [
            ("", "", (300, 150)),
            ("viewBox='0 0 40 20'", "", (400, 200)),
            ("viewBox='0 0 40 20'", "max-width:100px", (100, 50)),
            ("viewBox='0 0 40 20'", "position:absolute", (400, 200)),
            ("viewBox='0 0 40 20'", "height:1em", (32, 16)),
            ("viewBox='0 0 40 20' width=50", "", (50, 25)),
            ("width=40 height=20", "width:80px;height:auto", (80, 40)),
            ("width=100% height=100%", "", (400, 60)),
            ("width=2em height=1.5rem", "", (32, 24)),
            ("width=800 height=400", "", (800, 400)),
        ] {
            let markup = alloc::format!("<div style='height:60px'><svg id=x {attributes} style='{css}'></svg></div>");
            assert_eq!(size(&markup), expected, "{attributes} {css}");
        }
        let flex = |css: &str| size(&alloc::format!(
            "<div style='display:flex;{css}'><svg id=x viewBox='0 0 40 20'></svg><i style='width:100px;flex:none'></i></div>"
        ));
        assert_eq!(flex(""), (300, 150));
        assert_eq!(flex("height:50px"), (100, 50));
        assert_eq!(flex("flex-direction:column;align-items:center"), (400, 200));
    }

    #[test]
    fn content_keywords_limit_boxes_and_flex_items() {
        let inner = "<i style='display:inline-block;width:70px'></i> <i style='display:inline-block;width:50px'></i>";
        let item = |css: &str| size(&alloc::format!(
            "<div style='display:flex;font-size:0'><b style='flex:1'></b><div id=x style='flex:0 1 0%;{css}'>{inner}</div></div>"
        )).0;
        assert_eq!(item("min-width:fit-content"), 120);
        assert_eq!(item("min-width:min-content"), 70);
        assert_eq!(item("min-width:max-content;min-width:0;overflow:hidden"), 0);
        let block = |css: &str| size(&alloc::format!("<div id=x style='font-size:0;{css}'>{inner}</div>")).0;
        assert_eq!(block("max-width:max-content"), 120);
        assert_eq!(block("width:10%;min-width:min-content"), 70);
        assert_eq!(block("max-width:max-content;max-width:none"), 400);
    }

    #[test]
    fn a_canvas_keeps_its_ratio_and_a_frame_has_none() {
        assert_eq!(size("<canvas id=x width=200 height=100 style='display:block;width:100px'></canvas>"), (100, 50));
        assert_eq!(size("<iframe id=x style='display:block;border:0;width:100px'></iframe>"), (100, 150));
    }

    #[test]
    fn a_size_container_does_not_grow_with_its_content() {
        let markup = |kind| alloc::format!(
            "<div style='display:flex'><div id=x style='container-type:{kind}'><div style='width:300px;height:10px'></div></div></div>"
        );
        assert_eq!(size(&markup("normal")).0, 300);
        assert_eq!(size(&markup("inline-size")).0, 0);
    }

    #[test]
    fn percentage_heights_follow_the_padding_box_of_a_positioned_parent() {
        for parent in ["display:flex;flex-direction:column;min-height:300px", "min-height:300px", "height:300px"] {
            assert_eq!(size(&alloc::format!(
                "<div style='position:relative;box-sizing:border-box;padding:50px 0;{parent}'>\
                 <div style='position:absolute;top:0;width:100%;height:100%'><i id=x style='display:block;height:100%'></i></div></div>"
            )).1, 300, "{parent}");
        }
    }
}
