//! Drawings that `<use>` takes from another file.
use super::attribute_value;
use alloc::string::String;

fn attribute<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    attribute_value(tag, name).map(|(start, end)| &tag[start..end])
}

/// The file and the element that a `<use>` tag names, if in another file.
pub fn reference(use_tag: &str) -> Option<(&str, &str)> {
    let href = attribute(use_tag, "href").or_else(|| attribute(use_tag, "xlink:href"))?.trim();
    let (file, id) = href.split_once('#')?;
    (!file.is_empty() && !id.is_empty() && !file.starts_with("data:")).then_some((file, id))
}

/// Replace every `<use>` for which `sprite` knows the text of its file.
/// `None` if there was none.
pub fn expand(svg: &str, mut sprite: impl FnMut(&str) -> Option<String>) -> Option<String> {
    let mut out = String::with_capacity(svg.len());
    let mut done = 0;
    let mut from = 0;
    while let Some(start) = svg[from..].find("<use").map(|at| from + at) {
        let Some(end) = tag_end(svg, start) else { break };
        let tag = &svg[start..end];
        from = end;
        let drawing = reference(tag).and_then(|(file, id)| instance(tag, &sprite(file)?, id));
        let Some(drawing) = drawing else { continue };
        out.push_str(&svg[done..start]);
        out.push_str(&drawing);
        if !tag.ends_with("/>") {
            from = svg[end..].find("</use>").map_or(end, |at| end + at + "</use>".len());
        }
        done = from;
    }
    (done > 0).then(|| {
        out.push_str(&svg[done..]);
        out
    })
}

/// After the `>` of the tag that starts at `start`.
fn tag_end(text: &str, start: usize) -> Option<usize> {
    let mut quote = None;
    for (at, byte) in text.as_bytes()[start..].iter().enumerate() {
        match (quote, byte) {
            (None, b'>') => return Some(start + at + 1),
            (None, b'"' | b'\'') => quote = Some(*byte),
            (Some(open), _) if open == *byte => quote = None,
            _ => {}
        }
    }
    None
}

fn tag_name(tag: &str) -> &str {
    let name = tag.trim_start_matches(['<', '/']);
    &name[..name.find(|c: char| c.is_ascii_whitespace() || matches!(c, '>' | '/')).unwrap_or(name.len())]
}

/// The start tag, the content and the end of the element called `id`.
fn element<'a>(sprite: &'a str, id: &str) -> Option<(&'a str, &'a str)> {
    let mut from = 0;
    let (tag, inner) = loop {
        let start = from + sprite[from..].find('<')?;
        if sprite[start..].starts_with("<!--") {
            from = start + sprite[start..].find("-->")?;
            continue;
        }
        from = tag_end(sprite, start)?;
        let tag = &sprite[start..from];
        if attribute(tag, "id") == Some(id) {
            break (tag, from);
        }
    };
    if tag.ends_with("/>") {
        return Some((tag, ""));
    }
    let name = tag_name(tag);
    let mut depth = 1;
    while let Some(start) = sprite[from..].find('<').map(|at| from + at) {
        from = tag_end(sprite, start)?;
        let other = &sprite[start..from];
        if tag_name(other) == name && !other.ends_with("/>") {
            depth = if other.starts_with("</") { depth - 1 } else { depth + 1 };
            if depth == 0 {
                return Some((tag, &sprite[inner..start]));
            }
        }
    }
    None
}

/// What `use_tag` shows (SVG 2, 5.6): the element inside a group that has the
/// other attributes of the tag. A symbol or a whole drawing fills the size
/// that the tag gives.
fn instance(use_tag: &str, sprite: &str, id: &str) -> Option<String> {
    let (tag, inner) = element(sprite, id)?;
    let mut out = String::from("<g");
    let offset = |name| attribute(use_tag, name).unwrap_or("0");
    let (x, y) = (offset("x"), offset("y"));
    let moved = x != "0" || y != "0";
    if moved || attribute(use_tag, "transform").is_some() {
        out.push_str(" transform=\"");
        out.push_str(attribute(use_tag, "transform").unwrap_or(""));
        if moved {
            for part in [" translate(", x.trim_end_matches("px"), ",", y.trim_end_matches("px"), ")"] {
                out.push_str(part);
            }
        }
        out.push('"');
    }
    for name in ["class", "style", "fill", "stroke", "color", "opacity", "fill-opacity", "stroke-width"] {
        push_attribute(&mut out, name, attribute(use_tag, name));
    }
    out.push('>');
    if matches!(tag_name(tag), "symbol" | "svg") {
        out.push_str("<svg");
        for name in ["width", "height"] {
            push_attribute(&mut out, name, attribute(use_tag, name).or_else(|| attribute(tag, name)).or(Some("100%")));
        }
        for name in ["viewBox", "preserveAspectRatio", "class", "style", "fill", "stroke", "color", "stroke-width",
            "stroke-linecap", "stroke-linejoin", "fill-rule", "clip-rule", "opacity"] {
            push_attribute(&mut out, name, attribute(tag, name));
        }
        out.push('>');
        out.push_str(inner);
        out.push_str("</svg>");
    } else {
        out.push_str(tag);
        if !tag.ends_with("/>") {
            out.push_str(inner);
            for part in ["</", tag_name(tag), ">"] {
                out.push_str(part);
            }
        }
    }
    out.push_str("</g>");
    Some(out)
}

/// Values are copied as they stand, still escaped.
fn push_attribute(out: &mut String, name: &str, value: Option<&str>) {
    let Some(value) = value else { return };
    let quote = if value.contains('"') { '\'' } else { '"' };
    out.push(' ');
    out.push_str(name);
    out.push('=');
    out.push(quote);
    out.push_str(value);
    out.push(quote);
}

#[cfg(all(test, feature = "host"))]
mod tests {
    use super::*;

    fn shown(tag: &str, sprite: &str) -> Option<String> {
        expand(tag, |file| (file == "i.svg").then(|| sprite.into()))
    }

    #[test]
    fn a_whole_file_keeps_its_scale() {
        let sprite = r#"<svg id="icon" viewBox="0 0 192 192"><svg><path d="M0,0"/></svg><g/></svg>"#;
        assert_eq!(shown(r##"a<use xlink:href="i.svg#icon"></use>b"##, sprite).unwrap(),
            r#"a<g><svg width="100%" height="100%" viewBox="0 0 192 192"><svg><path d="M0,0"/></svg><g/></svg></g>b"#);
    }

    #[test]
    fn symbols_and_shapes_take_the_place_of_the_tag() {
        let sprite = r#"<svg><!-- <a id="s"> --><symbol id="s" viewBox="0 0 8 8" fill="none"><path/></symbol><path id="p" d="M1>2"/><g id="q"><g></g>x</g></svg>"#;
        assert_eq!(shown(r##"<use href="i.svg#s" x="2" y="3" width="4" height="5" fill="red"/>"##, sprite).unwrap(),
            r#"<g transform=" translate(2,3)" fill="red"><svg width="4" height="5" viewBox="0 0 8 8" fill="none"><path/></svg></g>"#);
        assert_eq!(shown(r##"<use href="i.svg#p"/><use href="#p"/>"##, sprite).unwrap(),
            r##"<g><path id="p" d="M1>2"/></g><use href="#p"/>"##);
        assert_eq!(shown(r##"<use href="i.svg#q"/>"##, sprite).unwrap(), r#"<g><g id="q"><g></g>x</g></g>"#);
        assert!(shown(r##"<use href="i.svg#none"/><use href="o.svg#s"/><use href="#s"/>"##, sprite).is_none());
    }
}
