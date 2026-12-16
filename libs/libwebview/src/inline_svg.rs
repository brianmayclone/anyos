//! Inline SVG preparation shared by Surf and its host test tool.
use crate::WebView;
use alloc::string::String;

/// Only explicit currentColor references take their color from the HTML
/// context. Leave descendants without paint attributes untouched so the
/// SVG parser can inherit group strokes and fills, including fill="none".
pub fn apply_svg_inherited_color(mut svg: String, color: Option<u32>) -> String {
    let rgb = color.unwrap_or_default() & 0x00ff_ffff;
    let hex = alloc::format!("#{:06x}", rgb);
    if svg.contains("currentColor") {
        svg = svg.replace("currentColor", &hex);
    }
    if svg.contains("currentcolor") {
        svg = svg.replace("currentcolor", &hex);
    }
    substitute_css_vars(svg, &hex)
}

/// For a scalable graphic, use the actual CSS viewport as the raster
/// target. A small or fractional viewBox describes coordinates, not
/// the desired raster resolution. Do not feed placeholder sizes into
/// the initial intrinsic layout of unsized images.
pub fn raster_target(view: &WebView, id: usize) -> Option<(u32, u32)> {
    let dom = view.dom()?;
    dom.attr(id, "viewbox")
        .or_else(|| dom.attr(id, "viewBox"))?;
    let style = view.resolved_style_ref(id)?;
    if style.width.is_none()
        && style.height.is_none()
        && style.width_pct.is_none()
        && style.height_pct.is_none()
    {
        return None;
    }
    let (_, _, w, h) = view.node_bounds(id)?;
    if w <= 0 || h <= 0 {
        return None;
    }
    Some((w as u32, h as u32))
}

/// Replace `var(--name [, fallback])` occurrences with `replacement`.
///
/// libsvg has no notion of CSS custom properties, so any `fill="var(...)"`
/// or `stroke="var(...)"` attribute would otherwise leave the shape with an
/// unresolvable paint and render nothing. The fallback inside the `var()` is
/// ignored — we always substitute the caller's preferred colour, since we
/// have no CSS engine to evaluate the fallback expression here either.
fn substitute_css_vars(svg: String, replacement: &str) -> String {
    if !svg.contains("var(") && !svg.contains("VAR(") {
        return svg;
    }
    let mut out = String::with_capacity(svg.len());
    let bytes = svg.as_bytes();
    let mut i = 0usize;
    let mut copy_from = 0usize;
    while i + 4 <= bytes.len() {
        if (bytes[i] == b'v' || bytes[i] == b'V')
            && (bytes[i + 1] == b'a' || bytes[i + 1] == b'A')
            && (bytes[i + 2] == b'r' || bytes[i + 2] == b'R')
            && bytes[i + 3] == b'('
        {
            // Find matching ')' honouring nested parens (e.g. `var(--x, var(--y))`).
            let mut depth = 1i32;
            let mut j = i + 4;
            while j < bytes.len() {
                match bytes[j] {
                    b'(' => depth += 1,
                    b')' => {
                        depth -= 1;
                        if depth == 0 {
                            break;
                        }
                    }
                    _ => {}
                }
                j += 1;
            }
            if j < bytes.len() {
                out.push_str(&svg[copy_from..i]);
                out.push_str(replacement);
                i = j + 1;
                copy_from = i;
                continue;
            }
        }
        i += 1;
    }
    out.push_str(&svg[copy_from..]);
    out
}

#[cfg(all(test, feature = "host"))]
mod tests {
    use super::*;
    #[test]
    fn leaves_group_paint_inheritance_intact() {
        let input =
            r#"<svg><g stroke="currentColor" fill="none"><ellipse rx="2" ry="1"/></g></svg>"#;
        assert_eq!(
            apply_svg_inherited_color(input.into(), Some(0xff0080cc)),
            input.replace("currentColor", "#0080cc")
        );
    }

    #[test]
    fn uses_css_box_for_small_viewbox() {
        let mut view = WebView::new_headless(400, 200);
        view.set_html_no_js(
            r#"<body><svg viewBox="-4 -2 8 4" style="width:160px;height:80px">
            <rect x="-4" y="-2" width="8" height="4"/>
        </svg></body>"#,
        );
        let dom = view.dom().unwrap();
        let id = (0..dom.nodes.len())
            .find(|&n| dom.tag(n) == Some(crate::dom::Tag::Svg))
            .unwrap();
        assert_eq!(raster_target(&view, id), Some((160, 80)));
    }
}
