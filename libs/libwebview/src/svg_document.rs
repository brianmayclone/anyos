//! Natural size of SVG files used as images (SVG 2, 8.12; CSS Images 3, 5).

use alloc::borrow::Cow;
use alloc::string::String;

/// Size of drawings that name neither a size nor a ratio (CSS 2, 10.3.2). In
/// a larger box they show more of themselves instead of growing.
pub(crate) const UNSIZED: &str = " width=\"300\" height=\"150\" data-size=\"none\"";

/// The markup to rasterise, and whether the drawing has a ratio but no size:
/// the size of the raster is then a choice of the decoder.
pub fn natural_document(data: &[u8]) -> (Cow<'_, [u8]>, bool) {
    let (document, ratio_only) = sized_document(data);
    // Pictures know the fonts of the system only.
    let around = crate::svg_text::Look::new("serif", 16.0, 400, false, 0.0);
    match core::str::from_utf8(&document).ok().and_then(|text| crate::svg_text::outlined(text, around, &|_| None)) {
        Some(text) => (Cow::Owned(text.into_bytes()), ratio_only),
        None => (document, ratio_only),
    }
}

fn sized_document(data: &[u8]) -> (Cow<'_, [u8]>, bool) {
    let Ok(text) = core::str::from_utf8(data) else { return (Cow::Borrowed(data), false) };
    let Some((at, tag)) = open_tag(text, "svg") else { return (Cow::Borrowed(data), false) };
    // Percentages and `auto` name no size of the drawing itself.
    let sized = |name| attribute(tag, name).is_some_and(|value| {
        value.trim_start().starts_with(|c: char| c.is_ascii_digit() || matches!(c, '.' | '+')) && !value.trim_end().ends_with('%')
    });
    if sized("width") || sized("height") {
        return (Cow::Borrowed(data), false);
    }
    if attribute(tag, "viewBox").is_some() {
        return (Cow::Borrowed(data), attribute(tag, "preserveAspectRatio") != Some("none"));
    }
    // Sprites with a single symbol: it fills whatever size the file gets, so
    // its view box says everything about the whole drawing.
    let Some(size) = lone_symbol(&text[at + tag.len()..]) else {
        let mut out = String::with_capacity(text.len() + UNSIZED.len());
        out.push_str(&text[..at + 4]);
        out.push_str(UNSIZED);
        out.push_str(&without_size(&tag[4..]));
        out.push_str(&text[at + tag.len()..]);
        return (Cow::Owned(out.into_bytes()), false);
    };
    let mut out = String::with_capacity(text.len() + 32);
    out.push_str(&text[..at + 4]);
    out.push_str(" viewBox=\"0 0 ");
    out.push_str(size.0);
    out.push(' ');
    out.push_str(size.1);
    out.push('"');
    out.push_str(&text[at + 4..]);
    (Cow::Owned(out.into_bytes()), true)
}

/// The attributes without `width` and `height`.
fn without_size(attributes: &str) -> String {
    let mut out = String::from(attributes);
    for name in ["width", "height"] {
        let Some(value) = attribute(&out, name) else { continue };
        let value = value.as_ptr() as usize - out.as_ptr() as usize..value.as_ptr() as usize - out.as_ptr() as usize + value.len();
        if let Some(start) = out[..value.start].rfind(name) {
            out.replace_range(start..value.end + 1, "");
        }
    }
    out
}

/// Extent of the only symbol, if the document draws nothing but that.
fn lone_symbol(body: &str) -> Option<(&str, &str)> {
    let body = body.strip_prefix('>')?.trim_start();
    let (0, symbol) = open_tag(body, "symbol")? else { return None };
    let (_, rest) = body.split_once("</symbol>")?;
    let rest = rest.trim_start();
    let (0, used) = open_tag(rest, "use")? else { return None };
    let target = attribute(used, "href").or_else(|| attribute(used, "xlink:href"))?;
    if target.strip_prefix('#') != attribute(symbol, "id")
        || ["x", "y", "width", "height", "transform"].iter().any(|name| attribute(used, name).is_some())
    {
        return None;
    }
    let end = rest[used.len()..].strip_prefix('>')?.trim_start();
    if end.strip_prefix("</use>").unwrap_or(end).trim() != "</svg>" {
        return None;
    }
    let mut values = attribute(symbol, "viewBox")?.split(|c: char| c == ',' || c.is_ascii_whitespace())
        .filter(|part| !part.is_empty()).skip(2);
    let (w, h) = (values.next()?, values.next()?);
    let positive = |value: &str| value.parse::<f32>().is_ok_and(|v| v > 0.0);
    (positive(w) && positive(h)).then_some((w, h))
}

/// Start of a tag and its text up to the closing bracket.
fn open_tag<'a>(text: &'a str, name: &str) -> Option<(usize, &'a str)> {
    let at = text.match_indices('<').map(|(at, _)| at).find(|&at| {
        text[at + 1..].strip_prefix(name)
            .is_some_and(|rest| rest.starts_with(|c: char| c == '>' || c == '/' || c.is_ascii_whitespace()))
    })?;
    let end = text[at..].find('>')?;
    Some((at, &text[at..at + end]))
}

fn attribute<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let mut from = 0;
    while let Some(found) = tag[from..].find(name) {
        let start = from + found;
        from = start + name.len();
        if !tag[..start].ends_with(|c: char| c.is_ascii_whitespace() || c == '"' || c == '\'') {
            continue;
        }
        let Some(value) = tag[from..].trim_start().strip_prefix('=') else { continue };
        let value = value.trim_start();
        let quote = value.chars().next().filter(|c| matches!(c, '"' | '\''))?;
        return value[1..].split(quote).next();
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lone_symbol_gives_the_document_its_view_box() {
        let icon = r##"<svg class="i"><symbol id="a" viewBox="0 0 24 12"><path d="M0 0"/></symbol><use href="#a"/></svg>"##;
        let (out, ratio) = natural_document(icon.as_bytes());
        assert!(ratio);
        assert!(core::str::from_utf8(&out).unwrap().starts_with(r#"<svg viewBox="0 0 24 12" class="i"><symbol"#));
        for (other, ratio) in [
            (r##"<svg viewBox="0 0 2 2"><path/></svg>"##, true),
            (r##"<svg viewBox="0 0 2 2" preserveAspectRatio="none"><path/></svg>"##, false),
            (r##"<svg width="9" viewBox="0 0 2 2"><path/></svg>"##, false),
            (r##"<svg width="100%" height="auto" viewBox="0 0 2 2"><path/></svg>"##, true),
        ] {
            let (out, found) = natural_document(other.as_bytes());
            assert_eq!((&*out, found), (other.as_bytes(), ratio), "{other}");
        }
        for (other, rest) in [
            (r##"<svg><path stroke-width="2"/></svg>"##, r##"><path stroke-width="2"/></svg>"##),
            (r##"<svg id="b" width="100%" height='auto'/>"##, r##" id="b"  />"##),
            (r##"<svg><symbol id="a" viewBox="0 0 2 2"></symbol><use href="#a"/><path/></svg>"##,
                r##"><symbol id="a" viewBox="0 0 2 2"></symbol><use href="#a"/><path/></svg>"##),
        ] {
            let (out, ratio) = natural_document(other.as_bytes());
            assert_eq!((core::str::from_utf8(&out).unwrap(), ratio), (&*alloc::format!("<svg{UNSIZED}{rest}"), false));
        }
    }
}
