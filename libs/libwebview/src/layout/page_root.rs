//! Heights of the root element and the body, the two boxes that every page
//! has. The box of the root element is not part of the layout tree.

use super::{block, percent_of};
use crate::style::{BoxSizing, ComputedStyle, OverflowVal};

/// Border box height that the style asks for, and one that `natural` leads
/// to within the limits of the style. `around` is the height of the containing
/// block if that is known without the content (CSS Sizing 3, section 5).
fn heights(style: &ComputedStyle, around: Option<i32>, edges: i32, natural: i32) -> (Option<i32>, i32) {
    let share = |pct: i32| around.map(|whole| percent_of(whole, pct));
    let sum = |(px, pct): (i32, i32)| if pct == 0 { Some(px / 100) } else { Some(px / 100 + share(pct)?) };
    // Percentages of limits are stored as negative numbers.
    let limit = |v: i32| if v < 0 { share(v.saturating_neg()) } else { Some(v) };
    let outer = |px: i32| if style.box_sizing == BoxSizing::BorderBox { px.max(edges) } else { px.max(0).saturating_add(edges) };

    let most = style.mixed.max_height_calc.and_then(sum).or_else(|| style.max_height.and_then(limit)).map(outer);
    let least = style.mixed.min_height_calc.map_or_else(|| limit(style.min_height), sum).map_or(edges, outer);
    let within = |size: i32| most.map_or(size, |most| size.min(most)).max(least);

    let asked = style.height.or_else(|| style.height_pct.and_then(share))
        .or_else(|| style.mixed.height_calc.and_then(sum)).filter(|_| !style.height_by_content);
    (asked.map(|px| within(outer(px))), within(natural))
}

fn vertical_edges(style: &ComputedStyle, width: i32) -> i32 {
    let padding = block::resolve_box_padding(style, width);
    padding.top + padding.bottom + style.border_top.width + style.border_bottom.width
}

/// Border box height of the root element around content that ends at `natural`.
pub(crate) fn html_height(style: &ComputedStyle, viewport: (i32, i32), natural: i32) -> i32 {
    let (asked, free) = heights(style, Some(viewport.1), vertical_edges(style, viewport.0), natural);
    asked.unwrap_or(free)
}

pub(super) struct BodyHeight<'a> {
    style: &'a ComputedStyle,
    /// Content height of the root element, if it does not follow the content.
    around: Option<i32>,
    edges: i32,
    scrolls: bool,
}

impl<'a> BodyHeight<'a> {
    pub fn new(html: Option<&ComputedStyle>, style: &'a ComputedStyle, viewport: (i32, i32), edges: i32, doctype: bool) -> Self {
        let clips = |style: &ComputedStyle| {
            !matches!(style.overflow_x, OverflowVal::Visible) || !matches!(style.overflow_y, OverflowVal::Visible)
        };
        let around = html.and_then(|html| {
            let edges = vertical_edges(html, viewport.0);
            heights(html, Some(viewport.1), edges, 0).0.map(|height| height - edges)
        });
        BodyHeight {
            style,
            // Pages without a doctype count on the height of the window.
            around: around.or_else(|| (!doctype || html.is_none()).then_some(viewport.1)).filter(|&height| height > 0),
            edges,
            scrolls: html.is_some_and(clips) && clips(style),
        }
    }

    /// Content height if it does not depend on the content, otherwise 0.
    pub fn definite(&self) -> i32 {
        heights(self.style, self.around, self.edges, 0).0.map_or(0, |height| height - self.edges)
    }

    /// Border box height around content of the border box height `natural`.
    pub fn outer(&self, natural: i32) -> i32 {
        let (asked, free) = heights(self.style, self.around, self.edges, natural);
        match asked {
            // The body is a scroll area of its own here. The window scrolls in
            // its place, so the body goes on growing.
            Some(height) if self.scrolls => height.max(natural),
            Some(height) => height,
            None => free,
        }
    }
}

#[cfg(all(test, feature = "host"))]
mod tests {
    fn places(css: &str, height: i32) -> alloc::string::String {
        let mut page = crate::WebView::new_headless(800, 600);
        page.set_html_no_js(&alloc::format!("<!doctype html><style>*{{margin:0}}{css}
            #a{{position:absolute;bottom:0;height:10px}}</style><body><div id=m style='height:{height}px'></div><div id=a></div>"));
        let dom = page.dom().unwrap();
        let foot = (0..dom.nodes.len()).find(|&n| dom.attr(n, "id") == Some("a")).unwrap();
        let of = |n| page.node_bounds(n).unwrap();
        alloc::format!("{} {}", of(dom.find_body().unwrap()).3, of(foot).1 + 10)
    }

    #[test]
    fn the_body_has_the_height_that_its_style_asks_for() {
        for (css, height, expected) in [
            // Height of the body, and where a box at the bottom ends.
            ("body{position:relative}", 100, "100 100"),
            ("html,body{height:100%}body{position:relative}", 100, "600 600"),
            ("html,body{height:100%}body{position:relative}", 900, "600 600"),
            ("html,body{height:100%}body{position:relative;padding:20px}", 900, "640 640"),
            ("html,body{height:100%}body{position:relative;padding:20px;box-sizing:border-box}", 900, "600 600"),
            ("body{height:100%;position:relative}", 100, "100 100"),
            ("body{min-height:100vh;position:relative}", 100, "600 600"),
            ("body{min-height:100vh;position:relative}", 900, "900 900"),
            ("html{height:100%}body{min-height:100%;position:relative}", 100, "600 600"),
            ("body{min-height:calc(100vh - 40px);position:relative}", 100, "560 560"),
            ("body{height:200px;position:relative}", 900, "200 200"),
            ("body{max-height:150px;position:relative}", 900, "150 150"),
            // The box belongs to the root element.
            ("html{min-height:100%;position:relative}body{margin-bottom:60px}", 100, "100 600"),
            ("html{min-height:100%;position:relative}body{margin-bottom:60px}", 900, "900 960"),
            // The window scrolls for the body.
            ("html,body{height:100%;overflow-x:hidden}body{position:relative}", 900, "900 900"),
        ] {
            assert_eq!(places(css, height), expected, "{css} {height}");
        }
    }
}
