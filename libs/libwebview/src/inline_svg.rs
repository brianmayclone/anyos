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

/// A document may place the target of an SVG use element in a sibling
/// SVG root. Each rasterizer sees only a single root, so give it a local
/// symbol for each referenced root before decoding. Build the index only
/// if the document uses fragment references.
pub struct LocalSvgRoots<'a> {
    dom: &'a crate::dom::Dom,
    roots: Option<alloc::collections::BTreeMap<&'a str, usize>>,
}

impl<'a> LocalSvgRoots<'a> {
    pub fn new(dom: &'a crate::dom::Dom) -> Self {
        Self { dom, roots: None }
    }

    pub fn prepare(&mut self, node: usize, mut inner: String) -> String {
        use crate::dom::{NodeType, Tag};
        if !inner.contains("<use") {
            return inner;
        }
        let dom = self.dom;
        let mut imported = alloc::collections::BTreeSet::new();
        const LIMIT: usize = 256 * 1024;
        let mut defs = String::new();
        let mut pos = 0;
        'uses: while let Some(at) = inner[pos..].find("<use") {
            pos += at + 4;
            if !inner.as_bytes().get(pos).is_some_and(u8::is_ascii_whitespace) {
                continue;
            }
            // Reuse the attribute parser for quoted values and whitespace.
            let (attrs, _) = crate::html::parse_attrs(inner.as_bytes(), &mut pos);
            let Some(id) = attrs.iter()
                .find(|(k, _)| k == "href" || k == "xlink:href")
                .and_then(|(_, value)| value.strip_prefix('#'))
                .filter(|s| !s.is_empty())
            else { continue };
            let roots = self.roots.get_or_insert_with(|| {
                let mut roots = alloc::collections::BTreeMap::new();
                for i in 0..dom.nodes.len() {
                    if dom.tag(i) == Some(Tag::Svg) {
                        if let Some(key) = dom.attr(i, "id") {
                            roots.entry(key).or_insert(i);
                        }
                    }
                }
                roots
            });
            let Some(&target) = roots.get(id) else { continue };
            if node == target || !imported.insert(target) {
                continue;
            }
            // Only import the original raw SVG body. Do not follow a second
            // reference or assemble recursive definitions.
            let [child] = dom.get(target).children.as_slice() else { continue };
            let NodeType::Text(body) = &dom.get(*child).node_type else { continue };
            let start = defs.len();
            let base = "<symbol></symbol>".len().saturating_add(body.len());
            if base > LIMIT - start || body.contains("<use") {
                continue;
            }
            let mut remaining = LIMIT - start - base;
            defs.push_str("<symbol");
            for key in ["id", "fill", "stroke", "style", "viewBox"] {
                if let Some(v) = dom.attr(target, key) {
                    // Charge the space, name, equals sign and both quotes.
                    let Some(rest) = remaining.checked_sub(key.len() + 4) else {
                        defs.truncate(start);
                        continue 'uses;
                    };
                    remaining = rest;
                    defs.push(' ');
                    defs.push_str(key);
                    defs.push_str("=\"");
                    for ch in v.chars() {
                        let mut buf = [0; 4];
                        let encoded = match ch {
                            '"' => "&quot;",
                            '&' => "&amp;",
                            '<' => "&lt;",
                            '>' => "&gt;",
                            _ => ch.encode_utf8(&mut buf),
                        };
                        let Some(rest) = remaining.checked_sub(encoded.len()) else {
                            defs.truncate(start);
                            continue 'uses;
                        };
                        remaining = rest;
                        defs.push_str(encoded);
                    }
                    defs.push('"');
                }
            }
            defs.push('>');
            defs.push_str(body);
            defs.push_str("</symbol>");
        }
        if !defs.is_empty() {
            inner.insert_str(0, &defs);
        }
        inner
    }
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
    #[test]
    fn imports_only_local_sibling_svg_roots_once() {
        let dom = crate::html::parse(r##"<body>
            <svg id="icon"><use href="#source"/></svg>
            <svg id="source" fill="none" viewBox="0 0 12 12"><path fill="currentColor" d="M1 1L4 5"/></svg>
            <svg id="recursive"><use href="#icon"/></svg>
        </body>"##);
        let id = (0..dom.nodes.len()).find(|&n| dom.attr(n, "id") == Some("icon")).unwrap();
        let mut index = LocalSvgRoots::new(&dom);
        let uses = r##"<use href = "#source"/><use xlink:href='#source' x="40"/>"##;
        let svg = index.prepare(id, uses.into());
        assert_eq!(svg.matches("<symbol").count(), 1);
        assert!(svg.starts_with(r#"<symbol id="source" fill="none" viewBox="0 0 12 12">"#));
        assert!(svg.contains(r#"<path fill="currentColor""#));
        assert!(svg.ends_with(uses));

        let other = r##"<use href="#icon"/><use href="x.svg#source"/><use href="#none"/><use href="#recursive"/>"##;
        assert_eq!(index.prepare(id, other.into()), other);
    }

    #[test]
    fn escaped_attributes_count_towards_local_symbol_budget() {
        let doc = alloc::format!(
            r#"<svg id="large" style="{}"><path/></svg><svg id="small"><rect/></svg>"#,
            "&amp;".repeat(53000)
        );
        let dom = crate::html::parse(&doc);
        let mut index = LocalSvgRoots::new(&dom);
        let uses = r##"<use href="#large"/><use href="#small"/>"##;
        let result = index.prepare(0, uses.into());
        assert_eq!(result, alloc::format!(r#"<symbol id="small"><rect/></symbol>{uses}"#));
    }
}
