//! Inline SVG preparation shared by Surf and its host test tool.
use crate::WebView;
use alloc::{string::String, vec::Vec};

/// Bytes of a drawing that the page may style. Detailed landscapes have few
/// elements with very long paths.
const LIMIT: usize = 2 * 1024 * 1024;

type Raster = (Vec<u32>, u32, u32);

/// Reuse repeated icons within one document scan. Key the fully painted
/// markup, including resolved sprites, and the requested raster dimensions.
/// Do not keep another copy of large images or retain data across scans.
#[derive(Default)]
pub struct RasterBatch {
    icons: alloc::collections::BTreeMap<(String, Option<(u32, u32)>), Raster>,
    bytes: usize,
}

impl RasterBatch {
    pub fn render(
        &mut self,
        markup: String,
        target: Option<(u32, u32)>,
        decode: impl FnOnce(&[u8], Option<(u32, u32)>) -> Option<Raster>,
    ) -> Option<Raster> {
        let key = (markup, target);
        if let Some(icon) = self.icons.get(&key) {
            return Some(icon.clone());
        }
        let icon = decode(key.0.as_bytes(), target)?;
        let bytes = key.0.capacity() + icon.0.len() * 4;
        if bytes <= 32 * 1024 && self.bytes + bytes <= 512 * 1024 && self.icons.len() < 256 {
            self.bytes += bytes;
            self.icons.insert(key, icon.clone());
        }
        Some(icon)
    }
}

/// Attribute names of SVG as they are spelled in XML.
pub fn attribute_name(name: &str) -> &str {
    match name {
        "attributename" => "attributeName",
        "attributetype" => "attributeType",
        "basefrequency" => "baseFrequency",
        "calcmode" => "calcMode",
        "clippathunits" => "clipPathUnits",
        "diffuseconstant" => "diffuseConstant",
        "edgemode" => "edgeMode",
        "filterunits" => "filterUnits",
        "gradienttransform" => "gradientTransform",
        "gradientunits" => "gradientUnits",
        "kernelmatrix" => "kernelMatrix",
        "kernelunitlength" => "kernelUnitLength",
        "keypoints" => "keyPoints",
        "keysplines" => "keySplines",
        "keytimes" => "keyTimes",
        "lengthadjust" => "lengthAdjust",
        "limitingconeangle" => "limitingConeAngle",
        "markerheight" => "markerHeight",
        "markerunits" => "markerUnits",
        "markerwidth" => "markerWidth",
        "maskcontentunits" => "maskContentUnits",
        "maskunits" => "maskUnits",
        "numoctaves" => "numOctaves",
        "pathlength" => "pathLength",
        "patterncontentunits" => "patternContentUnits",
        "patterntransform" => "patternTransform",
        "patternunits" => "patternUnits",
        "pointsatx" => "pointsAtX",
        "pointsaty" => "pointsAtY",
        "pointsatz" => "pointsAtZ",
        "preservealpha" => "preserveAlpha",
        "preserveaspectratio" => "preserveAspectRatio",
        "primitiveunits" => "primitiveUnits",
        "refx" => "refX",
        "refy" => "refY",
        "repeatcount" => "repeatCount",
        "repeatdur" => "repeatDur",
        "requiredextensions" => "requiredExtensions",
        "requiredfeatures" => "requiredFeatures",
        "specularconstant" => "specularConstant",
        "specularexponent" => "specularExponent",
        "spreadmethod" => "spreadMethod",
        "startoffset" => "startOffset",
        "stddeviation" => "stdDeviation",
        "surfacescale" => "surfaceScale",
        "systemlanguage" => "systemLanguage",
        "tablevalues" => "tableValues",
        "targetx" => "targetX",
        "targety" => "targetY",
        "textlength" => "textLength",
        "viewbox" => "viewBox",
        "viewtarget" => "viewTarget",
        "xchannelselector" => "xChannelSelector",
        "ychannelselector" => "yChannelSelector",
        _ => name,
    }
}

/// Element names that only occur in SVG, as they are spelled in XML.
pub fn element_name(name: &str) -> Option<&'static str> {
    const NAMES: [&str; 58] = [
        "animate", "animateMotion", "animateTransform", "circle", "clipPath", "defs", "desc",
        "ellipse", "feBlend", "feColorMatrix", "feComponentTransfer", "feComposite",
        "feConvolveMatrix", "feDiffuseLighting", "feDisplacementMap", "feDistantLight",
        "feDropShadow", "feFlood", "feFuncA", "feFuncB", "feFuncG", "feFuncR", "feGaussianBlur",
        "feImage", "feMerge", "feMergeNode", "feMorphology", "feOffset", "fePointLight",
        "feSpecularLighting", "feSpotLight", "feTile", "feTurbulence", "filter", "foreignObject",
        "g", "image", "line", "linearGradient", "marker", "mask", "metadata", "mpath", "path",
        "pattern", "polygon", "polyline", "radialGradient", "rect", "set", "stop", "svg", "switch",
        "symbol", "text", "textPath", "tspan", "use",
    ];
    NAMES.into_iter().find(|known| known.eq_ignore_ascii_case(name))
}

/// The content of an SVG element as XML.
pub fn inner_markup(dom: &crate::dom::Dom, id: usize) -> Option<String> {
    let mut out = String::new();
    let numbered = holds_text(dom, id, 0);
    for &child in &dom.nodes.get(id)?.children {
        write_xml(dom, child, &mut out, 0, numbered);
    }
    (!out.trim().is_empty()).then_some(out)
}

fn holds_text(dom: &crate::dom::Dom, id: usize, depth: usize) -> bool {
    depth < 128 && dom.nodes.get(id).is_some_and(|node| {
        dom.raw_tag_name(id).is_some_and(|name| name.eq_ignore_ascii_case("text"))
            || node.children.iter().any(|&child| holds_text(dom, child, depth + 1))
    })
}

/// `numbered` drawings name the elements of the page, whose style sheets
/// also decide about text.
fn write_xml(dom: &crate::dom::Dom, id: usize, out: &mut String, depth: usize, numbered: bool) {
    use crate::dom::NodeType;
    let Some(node) = dom.nodes.get(id).filter(|_| depth < 128) else { return };
    match &node.node_type {
        NodeType::Comment(_) => {}
        NodeType::Text(text) => escape_xml(text, out),
        NodeType::Element { tag, attrs } => {
            let raw = dom.raw_tag_name(id).filter(|name| !name.is_empty()).unwrap_or(tag.tag_name());
            let lower;
            let name = match element_name(raw) {
                Some(name) => name,
                None => {
                    lower = raw.to_ascii_lowercase();
                    &lower
                }
            };
            out.push('<');
            out.push_str(name);
            for attr in attrs.iter().filter(|attr| !attr.name.starts_with('\0') && attr.name != "xmlns") {
                out.push(' ');
                out.push_str(attribute_name(&attr.name));
                out.push_str("=\"");
                escape_xml(&attr.value, out);
                out.push('"');
            }
            if numbered {
                out.push_str(&alloc::format!(" {}=\"{id}\"", crate::svg_text::NODE));
            }
            if node.children.is_empty() {
                out.push_str("/>");
                return;
            }
            out.push('>');
            for &child in &node.children {
                write_xml(dom, child, out, depth + 1, numbered);
            }
            out.push_str("</");
            out.push_str(name);
            out.push('>');
        }
    }
}

pub(crate) fn escape_xml(value: &str, out: &mut String) {
    for ch in value.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            _ => out.push(ch),
        }
    }
}

/// Inputs to the isolated SVG selector tree. A new prepared stylesheet
/// snapshot invalidates previous matches, even if its rules have the same
/// length. A weak reference prevents address reuse without retaining rules.
#[derive(Clone)]
pub struct PaintKey {
    sheets: alloc::sync::Weak<crate::style::PreparedStylesheets>,
    fingerprint: u64,
    sprite_revision: u64,
    color: Option<u32>,
    size: Option<(u32, u32)>,
}

impl PartialEq for PaintKey {
    fn eq(&self, other: &Self) -> bool {
        self.sheets.ptr_eq(&other.sheets)
            && self.fingerprint == other.fingerprint
            && self.sprite_revision == other.sprite_revision
            && self.color == other.color
            && self.size == other.size
    }
}

impl PaintKey {
    /// Sprite references depend on other DOM nodes and external resources.
    /// Always prepare those before consulting the final raster cache.
    pub fn new(
        view: &WebView,
        root: usize,
        svg: &str,
        color: Option<u32>,
        size: Option<(u32, u32)>,
    ) -> Option<Self> {
        if svg.contains("<use") {
            return None;
        }
        Self::prepared(view, root, svg, color, size, 0)
    }

    /// Call after LocalSvgRoots::prepare has embedded local symbol bodies.
    /// The caller tracks external sprite loads separately for this document.
    pub fn prepared(
        view: &WebView,
        root: usize,
        svg: &str,
        color: Option<u32>,
        size: Option<(u32, u32)>,
        sprite_revision: u64,
    ) -> Option<Self> {
        use crate::dom::NodeType;
        if svg.len() > LIMIT {
            return None;
        }
        let sheets = alloc::sync::Arc::downgrade(view.prepared_stylesheets.as_ref()?);
        let dom = view.dom()?;
        let mut parent = dom.nodes.get(root)?.parent;
        let mut fingerprint = 0xcbf29ce484222325u64;
        let mut budget = LIMIT;
        let mut mix = |bytes: &[u8]| {
            for b in bytes.len().to_le_bytes().iter().chain(bytes) {
                fingerprint = (fingerprint ^ u64::from(*b)).wrapping_mul(0x100000001b3);
            }
        };
        mix(svg.as_bytes());
        if svg.contains("<text") {
            mix(&crate::font_generation().to_le_bytes());
        }
        for _ in 0..64 {
            let Some(id) = parent else { break };
            let node = dom.nodes.get(id)?;
            if let NodeType::Element { tag, attrs } = &node.node_type {
                mix(&(*tag as usize).to_le_bytes());
                mix(&attrs.len().to_le_bytes());
                for attr in attrs {
                    budget = budget.checked_sub(attr.name.len() + attr.value.len())?;
                    mix(attr.name.as_bytes());
                    mix(attr.value.as_bytes());
                }
            }
            parent = node.parent;
        }
        parent.is_none().then_some(Self { sheets, fingerprint, color, size, sprite_revision })
    }
}

/// A size attribute of a drawing. `em` is the font size around it.
pub(crate) fn length_in_pixels(text: &str, em: f32) -> Option<f32> {
    signed_length(text, em).filter(|length| *length > 0.0)
}

/// The same for positions, which may be negative.
pub(crate) fn signed_length(text: &str, em: f32) -> Option<f32> {
    let text = text.trim();
    let unit = text.find(|c: char| c.is_ascii_alphabetic() && !matches!(c, 'e' | 'E') || c == '%').unwrap_or(text.len());
    let (number, unit) = text.split_at(text[..unit].strip_suffix("e").map_or(unit, str::len));
    let pixels = match unit.trim() {
        "" | "px" => 1.0,
        "pt" => 96.0 / 72.0,
        "em" => em,
        "pc" | "rem" => 16.0,
        "ex" => em / 2.0,
        "mm" => 96.0 / 25.4,
        "cm" => 96.0 / 2.54,
        "in" => 96.0,
        _ => return None,
    };
    Some(number.trim().parse::<f32>().ok()? * pixels)
}

/// Size in pixels that an SVG file asks for by its attributes or its view box.
pub fn natural_size(data: &[u8]) -> Option<(u32, u32)> {
    let text = core::str::from_utf8(data).ok()?;
    let mut from = 0;
    let mut at = loop {
        let at = from + text[from..].find("<svg")? + "<svg".len();
        // Not a longer name that starts the same way.
        if text.as_bytes().get(at).is_some_and(|b| b.is_ascii_whitespace() || *b == b'>') {
            break at;
        }
        from = at;
    };
    let (attrs, _) = crate::html::parse_attrs(data, &mut at);
    let value = |name: &str| attrs.iter().find(|(key, _)| key.eq_ignore_ascii_case(name)).map(|(_, value)| value.trim());
    let length = |name| {
        length_in_pixels(value(name)?, 16.0)
    };
    let view_box = value("viewBox").and_then(|text| {
        let mut numbers = text.split(|c: char| c.is_ascii_whitespace() || c == ',').filter(|part| !part.is_empty()).skip(2);
        let mut next = || numbers.next()?.parse::<f32>().ok().filter(|&size| size > 0.0);
        Some((next()?, next()?))
    });
    let ratio = view_box.map(|(w, h)| w / h);
    let (w, h) = match (length("width"), length("height"), ratio) {
        (Some(w), Some(h), _) => (w, h),
        (Some(w), None, ratio) => (w, ratio.map_or(150.0, |ratio| w / ratio)),
        (None, Some(h), ratio) => (ratio.map_or(300.0, |ratio| h * ratio), h),
        (None, None, _) => view_box?,
    };
    let whole = |size: f32| ((size + 0.5) as u32).clamp(1, 4096);
    Some((whole(w), whole(h)))
}

/// Add matched solid paints to the original XML without round-tripping path
/// data, mixed-case attribute names or entity references through HTML.
pub fn apply_svg_paints(view: &WebView, root: usize, svg: String) -> String {
    let mut svg = resolve_variables(view, root, svg);
    let boxed = view.dom().is_some_and(|dom| dom.attr(root, "viewbox").or_else(|| dom.attr(root, "viewBox")).is_some());
    if let Some((w, h)) = raster_target(view, root).filter(|_| !boxed && svg.starts_with("<svg")) {
        // One unit is one pixel, whatever resolution it is drawn in.
        svg.insert_str("<svg".len(), &alloc::format!(" viewBox=\"0 0 {w} {h}\""));
    }
    let svg = apply_matched_paints(view, root, svg);
    let look = |id: usize| view.resolved_style_ref(id).map(look_of);
    let page = |id: usize| Some((look(id)?, look(view.dom()?.nodes.get(id)?.parent?)?));
    match look(root).and_then(|around| crate::svg_text::outlined(&svg, around, &page)) {
        Some(svg) => svg,
        None => svg,
    }
}

fn look_of(style: &crate::style::ComputedStyle) -> crate::svg_text::Look {
    crate::svg_text::Look::new(
        style.font_family.as_deref().unwrap_or(""), style.font_size.in_pixels() as f32, style.font_weight.0,
        style.font_style == crate::style::FontStyleVal::Italic, style.letter_spacing as f32 / 100.0,
    )
}

/// Replace `var()` in attributes by the values the document gives them.
/// References without a value stay as they are.
fn resolve_variables(view: &WebView, root: usize, svg: String) -> String {
    if !svg.contains("var(") {
        return svg;
    }
    let mut out = String::with_capacity(svg.len());
    let mut rest = &svg[..];
    while let Some(start) = rest.find("var(") {
        let mut open = 0;
        let Some(end) = rest[start..].bytes().position(|byte| {
            open += match byte { b'(' => 1, b')' => -1, _ => 0 };
            open == 0 && byte == b')'
        }) else {
            break;
        };
        let reference = &rest[start..start + end + 1];
        out.push_str(&rest[..start]);
        match view.resolve_variables(root, reference) {
            Some(value) => escape_xml(value.trim(), &mut out),
            None => out.push_str(reference),
        }
        rest = &rest[start + end + 1..];
    }
    out.push_str(rest);
    out
}

/// Where the value of an attribute is in the text of a start tag.
fn attribute_value(tag: &str, wanted: &str) -> Option<(usize, usize)> {
    let bytes = tag.as_bytes();
    let mut pos = 0;
    while pos < bytes.len() {
        while bytes.get(pos).is_some_and(|b| b.is_ascii_whitespace() || *b == b'/') {
            pos += 1;
        }
        let name = pos;
        while bytes.get(pos).is_some_and(|b| !b.is_ascii_whitespace() && !matches!(b, b'=' | b'/' | b'>')) {
            pos += 1;
        }
        let found = tag[name..pos].eq_ignore_ascii_case(wanted);
        while bytes.get(pos).is_some_and(u8::is_ascii_whitespace) {
            pos += 1;
        }
        if bytes.get(pos) != Some(&b'=') {
            if pos == name { return None; }
            continue;
        }
        pos += 1;
        while bytes.get(pos).is_some_and(u8::is_ascii_whitespace) {
            pos += 1;
        }
        let quote = bytes.get(pos).copied().filter(|b| matches!(b, b'"' | b'\''))?;
        let start = pos + 1;
        let end = start + bytes[start..].iter().position(|b| *b == quote)?;
        if found {
            return Some((start, end));
        }
        pos = end + 1;
    }
    None
}

/// The nodes of the page that the elements of a drawing were written from.
/// Elements that came from elsewhere count as the drawing itself.
fn page_nodes(page: &crate::dom::Dom, root: usize, drawing: &crate::dom::Dom, start: usize) -> Vec<usize> {
    let mut found = alloc::vec![root; drawing.nodes.len() - start];
    let mut open = alloc::vec![(root, start)];
    while let Some((from, to)) = open.pop() {
        let elements = |dom: &crate::dom::Dom, id: usize| -> Vec<usize> {
            dom.nodes[id].children.iter().copied().filter(|&child| dom.tag(child).is_some()).collect()
        };
        let (from, to) = (elements(page, from), elements(drawing, to));
        // Symbols of other drawings stand in front.
        let Some(added) = to.len().checked_sub(from.len()) else { continue };
        for (&from, &to) in from.iter().zip(&to[added..]) {
            if page.tag(from) == drawing.tag(to) {
                found[to - start] = from;
                open.push((from, to));
            }
        }
    }
    found
}

/// A color as the SVG parsers read it.
fn color_text(value: &crate::css::CssValue) -> Option<String> {
    use crate::css::CssValue;
    match value {
        CssValue::CurrentColor => Some("currentColor".into()),
        CssValue::Color(rgb) if rgb >> 24 == 255 => Some(alloc::format!("#{:06x}", rgb & 0x00ff_ffff)),
        CssValue::Color(rgb) => {
            let [alpha, r, g, b] = rgb.to_be_bytes();
            Some(alloc::format!("rgba({r},{g},{b},{:.3})", f32::from(alpha) / 255.0))
        }
        _ => None,
    }
}

fn apply_matched_paints(view: &WebView, root: usize, svg: String) -> String {
    use crate::dom::{Attr, Dom, NodeType, Tag};
    let Some(css) = view.prepared_stylesheets.as_ref() else {
        return svg;
    };
    if svg.len() > LIMIT {
        return svg;
    }
    let Some(source) = view.dom() else { return svg };
    let Some(node) = source.nodes.get(root) else {
        return svg;
    };
    // A small isolated selector tree, never exposed to layout or script.
    let mut ancestors = Vec::new();
    let mut parent = node.parent;
    while let Some(id) = parent {
        if ancestors.len() >= 64 {
            return svg;
        }
        ancestors.push(id);
        parent = source.nodes[id].parent;
    }
    if !css.has_svg_paint && !ancestors.iter().any(|&id| {
        source.attr(id, "style").is_some_and(|s| {
            s.as_bytes().windows(4).any(|w| w.eq_ignore_ascii_case(b"fill"))
                || s.as_bytes().windows(6).any(|w| w.eq_ignore_ascii_case(b"stroke"))
        })
    }) {
        return svg;
    }
    let mut dom = Dom::new();
    let mut budget = LIMIT;
    ancestors.reverse();
    for &id in &ancestors {
        if let NodeType::Element { tag, attrs } = &source.nodes[id].node_type {
            for attr in attrs {
                let Some(left) = budget.checked_sub(attr.name.len() + attr.value.len()) else {
                    return svg;
                };
                budget = left;
            }
            let attrs = attrs
                .iter()
                .map(|a| Attr {
                    name: a.name.clone(),
                    value: a.value.clone(),
                })
                .collect();
            parent = Some(dom.add_node(NodeType::Element { tag: *tag, attrs }, parent));
        }
    }
    let start = dom.nodes.len();
    let mut slots = Vec::new();
    let mut pos = 0;
    let mut depth = 0usize;
    while let Some(offset) = svg[pos..].find('<') {
        pos += offset + 1;
        if svg[pos..].starts_with("!--") {
            let Some(end) = svg[pos..].find("-->") else {
                return svg;
            };
            pos += end + 3;
            continue;
        }
        if svg[pos..].starts_with('/') {
            let Some(end) = svg[pos..].find('>') else {
                return svg;
            };
            if depth == 0 {
                return svg;
            }
            parent = parent.and_then(|id| dom.nodes[id].parent);
            pos += end + 1;
            depth -= 1;
            continue;
        }
        let begin = pos;
        while svg
            .as_bytes()
            .get(pos)
            .is_some_and(|b| b.is_ascii_alphanumeric() || matches!(b, b':' | b'_' | b'-'))
        {
            pos += 1;
        }
        if pos == begin || depth >= 64 || slots.len() >= 1024 {
            return svg;
        }
        let name = svg[begin..pos].to_ascii_lowercase();
        let slot = pos;
        let (raw, closed) = crate::html::parse_attrs(svg.as_bytes(), &mut pos);
        let mut attrs: Vec<_> = raw
            .into_iter()
            .map(|(name, value)| Attr { name, value })
            .collect();
        let tag = Tag::from_str(&name);
        attrs.push(Attr {
            name: String::from("\0"),
            value: name,
        });
        let id = dom.add_node(NodeType::Element { tag, attrs }, parent);
        slots.push((slot, pos));
        if !closed {
            parent = Some(id);
            depth += 1;
        }
    }
    if depth != 0 {
        return svg;
    }
    // Ranges of the original text with their replacements.
    let mut edits: Vec<(usize, usize, String)> = Vec::new();
    let mut remaining = LIMIT - svg.len();
    use crate::css::{CssValue, Property};
    use crate::style::SVG_PAINTS;
    // The standalone SVG parser cannot see the HTML control's paint.
    // Carry only the nearest enclosing values to the SVG root. Descendant
    // inheritance stays inside the SVG tree (e.g. a group with fill=none).
    let mut inherited: [Option<CssValue>; 2] = [None, None];
    let places = page_nodes(source, root, &dom, start);
    for (id, paints) in css.svg_paints(&dom, source, &ancestors, start).into_iter().enumerate() {
        let inline = dom.attr(id, "style").map(crate::css::parse_inline_style).unwrap_or_default();
        for (index, attr) in ["fill", "stroke"].into_iter().enumerate() {
            let local = inline.iter().rev().filter(|d| matches!((&d.property, index),
                (Property::SvgFill, 0) | (Property::SvgStroke, 1)
            )).min_by_key(|d| !d.important);
            if id < start {
                if let Some(value) = local.map(|d| &d.value).or(paints[index]) {
                    if !matches!(value, CssValue::Inherit) {
                        inherited[index] = Some(value.clone());
                    }
                }
                continue;
            }
            // Presentation attributes rank below every rule of the page.
            let present = dom.attr(id, attr).is_some();
            if local.is_some() || (present && paints[index].is_none()) {
                continue;
            }
            let paint = match paints[index] {
                None | Some(CssValue::Inherit) if id == start => inherited[index].as_ref(),
                other => other,
            };
            let resolved;
            let paint = match paint {
                Some(CssValue::Keyword(text))
                    if text.contains('(') && crate::css::is_deferred(&text.to_ascii_lowercase()) =>
                {
                    let property = if index == 0 { Property::SvgFill } else { Property::SvgStroke };
                    resolved = view.resolve_variables(places[id - start], text).map(|text| crate::css::parse_value(&property, &text));
                    resolved.as_ref()
                }
                other => other,
            };
            let color;
            let value = match paint {
                Some(CssValue::None | CssValue::Color(0)) => "none",
                Some(value) => match color_text(value) {
                    Some(text) => {
                        color = text;
                        &color[..]
                    }
                    None => continue,
                },
                None => continue,
            };
            let Some(left) = remaining.checked_sub(attr.len() + value.len() + 4) else {
                return svg;
            };
            remaining = left;
            let (slot, end) = slots[id - start];
            if !present {
                edits.push((slot, slot, alloc::format!(" {attr}=\"{value}\"")));
            } else if let Some((from, to)) = attribute_value(&svg[slot..end], attr) {
                edits.push((slot + from, slot + to, String::from(value)));
            }
        }
        if id < start {
            continue;
        }
        for (property, paint) in SVG_PAINTS.iter().zip(paints).skip(4) {
            let (attr, value) = match (property, paint) {
                (Property::SvgLook(at), Some(value)) => (crate::css::SVG_LOOKS[usize::from(*at)], value),
                // The page itself blends the whole drawing.
                (Property::Opacity, Some(value)) if id > start => ("opacity", value),
                _ => continue,
            };
            if inline.iter().any(|d| d.property == *property) {
                continue;
            }
            let resolved;
            let value = match value {
                CssValue::Keyword(text) if text.contains('(') && crate::css::is_deferred(&text.to_ascii_lowercase()) => {
                    let Some(text) = view.resolve_variables(places[id - start], text) else { continue };
                    resolved = crate::css::parse_value(property, &text);
                    &resolved
                }
                value => value,
            };
            let text = match value {
                CssValue::Number(hundredths) if attr == "opacity" => alloc::format!("{}", *hundredths as f32 / 100.0),
                CssValue::Keyword(text) if attr != "opacity" && attr != "stop-color" && !text.contains('(') => text.trim().into(),
                value if attr == "stop-color" => match color_text(value) {
                    Some(text) => text,
                    None => continue,
                },
                _ => continue,
            };
            let Some(left) = remaining.checked_sub(attr.len() + text.len() + 4) else { return svg };
            remaining = left;
            let (slot, end) = slots[id - start];
            if dom.attr(id, attr).is_none() {
                let mut edit = alloc::format!(" {attr}=\"");
                escape_xml(&text, &mut edit);
                edit.push('"');
                edits.push((slot, slot, edit));
            } else if let Some((from, to)) = attribute_value(&svg[slot..end], attr) {
                let mut edit = String::new();
                escape_xml(&text, &mut edit);
                edits.push((slot + from, slot + to, edit));
            }
        }
        // The layout of the page decides about the root itself.
        if id == start {
            continue;
        }
        for (attr, value) in [("display", paints[2]), ("visibility", paints[3])] {
            let value = match value {
                Some(CssValue::None) => "none",
                Some(CssValue::Keyword(word)) if attr == "display" && !word.contains("var(") => "inline",
                Some(CssValue::Keyword(word)) if word == "hidden" || word == "collapse" => "hidden",
                Some(CssValue::Keyword(word)) if word == "visible" => "visible",
                _ => continue,
            };
            let present = dom.attr(id, attr);
            if inline.iter().any(|d| d.property == if attr == "display" { Property::Display } else { Property::Visibility })
                || present == Some(value) || (present.is_none() && matches!(value, "inline" | "visible"))
            {
                continue;
            }
            let Some(left) = remaining.checked_sub(attr.len() + value.len() + 4) else { return svg };
            remaining = left;
            let (slot, end) = slots[id - start];
            if present.is_none() {
                edits.push((slot, slot, alloc::format!(" {attr}=\"{value}\"")));
            } else if let Some((from, to)) = attribute_value(&svg[slot..end], attr) {
                edits.push((slot + from, slot + to, String::from(value)));
            }
        }
    }
    if edits.is_empty() {
        return svg;
    }
    edits.sort_by_key(|edit| edit.0);
    let mut out = String::with_capacity(svg.len() + 64);
    let mut prev = 0;
    for (from, to, text) in &edits {
        out.push_str(&svg[prev..*from]);
        out.push_str(text);
        prev = *to;
    }
    out.push_str(&svg[prev..]);
    out
}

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
    let style = view.resolved_style_ref(id)?;
    let (_, _, w, h) = view.node_bounds(id)?;
    let w = w - crate::layout::inline_edges(style);
    let h = h - style.padding_top - style.padding_bottom - style.border_top.width - style.border_bottom.width;
    if dom.tag(id) != Some(crate::dom::Tag::Svg) || w <= 0 || h <= 0 {
        return None;
    }
    Some((w as u32, h as u32))
}

/// The pixels to draw a graphic with that is shown in `w` by `h`. Only very
/// large ones get fewer, and wide landscapes stay sharp.
pub fn raster_size(w: u32, h: u32) -> (u32, u32) {
    const SIDE: u64 = 8192;
    const AREA: u64 = 4 * 1024 * 1024;
    let (w, h) = (u64::from(w.max(1)), u64::from(h.max(1)));
    let (mut rw, mut rh) = (w, h);
    if rw.max(rh) > SIDE {
        (rw, rh) = ((w * SIDE / w.max(h)).max(1), (h * SIDE / w.max(h)).max(1));
    }
    if rw * rh > AREA {
        (rw, rh) = ((AREA * w / h).isqrt().max(1), (AREA * h / w).isqrt().max(1));
    }
    (rw as u32, rh as u32)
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
        use crate::dom::Tag;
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
            // Do not follow a second reference or assemble recursive definitions.
            let Some(body) = inner_markup(dom, target) else { continue };
            let start = defs.len();
            let base = "<symbol></symbol>".len().saturating_add(body.len());
            if base > LIMIT - start || body.contains("<use") {
                continue;
            }
            let mut remaining = LIMIT - start - base;
            defs.push_str("<symbol");
            for key in ["id", "class", "fill", "stroke", "style", "viewBox"] {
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
            defs.push_str(&body);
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
    fn raster_batch_reuses_exact_icons_only() {
        let mut batch = RasterBatch::default();
        let size = Some((16, 16));
        let red = "<svg fill='red'/>";
        let blue = "<svg fill='blue'/>";
        assert!(batch.render(red.into(), size, |_, _| None).is_none());
        let mut calls = 0;
        let mut draw = |data: &[u8], target: Option<(u32, u32)>| {
            calls += 1;
            let (w,h) = target.unwrap_or((24, 24));
            Some((alloc::vec![if data == red.as_bytes() { 1 } else { 2 }; (w*h) as usize], w, h))
        };
        let mut first = batch.render(red.into(), size, &mut draw).unwrap();
        first.0[0] = 0;
        assert_eq!(batch.render(red.into(), size, &mut draw).unwrap().0[0], 1);
        assert_eq!(batch.render(blue.into(), size, &mut draw).unwrap().0[0], 2);
        assert_eq!(batch.render(red.into(), None, &mut draw).unwrap().1, 24);
        for _ in 0..2 {
            batch.render(red.into(), Some((128, 128)), &mut draw).unwrap();
        }
        assert_eq!(calls, 5);
    }

    #[test]
    fn inline_svg_paint_key_tracks_the_isolated_selector_tree() {
        let mut view = WebView::new_headless(400, 200);
        let svg = r#"<svg><path d="M1 1L4 4"/></svg>"#;
        view.set_html_no_js(&alloc::format!(
            "<style>main {{fill:red}}</style><main>{svg}</main>"
        ));
        let dom = view.dom().unwrap();
        let id = (0..dom.nodes.len())
            .find(|&n| dom.tag(n) == Some(crate::dom::Tag::Svg))
            .unwrap();
        let parent = dom.nodes[id].parent.unwrap();
        let key = |view: &WebView| PaintKey::new(view, id, svg, Some(1), Some((24, 24))).unwrap();
        let first = key(&view);
        assert!(first == key(&view));
        assert!(PaintKey::new(&view, id, "<svg/>", Some(1), Some((24, 24))).unwrap() != first);
        assert!(PaintKey::new(&view, id, svg, Some(2), Some((24, 24))).unwrap() != first);
        assert!(PaintKey::new(&view, id, svg, Some(1), Some((24, 12))).unwrap() != first);
        assert!(PaintKey::new(&view, id, "<svg><use href='#star'/></svg>", None, None).is_none());
        view.dom_val.as_mut().unwrap().set_attr(parent, "class", "alt");
        let changed = key(&view);
        assert!(changed != first);
        view.add_stylesheet(".alt { fill: blue }");
        assert!(PaintKey::new(&view, id, svg, None, None).is_none());
        view.relayout();
        assert!(changed != key(&view));
    }

    #[test]
    fn inline_paths_match_document_css_over_presentation_attributes() {
        let mut view = WebView::new_headless(400, 200);
        let svg = r#"<svg class="icon" viewBox="0 0 24 24"><g class="row">
            <path class="a"/><path class="b"/><path class="a" fill="none"/>
            <path class="a" style="fill:red"/></g><path class="b"/></svg>"#;
        view.set_html_no_js(&alloc::format!(
            r#"<style>
            main .icon .row > .a {{fill:#f26522}}
            .a {{fill:blue}}
            .icon .row > .b {{fill:#8dc63f}}
            @media (min-width:800px) {{ main .icon .row > .b {{fill:red}} }}
        </style><main>{svg}</main>"#
        ));
        let dom = view.dom().unwrap();
        let id = (0..dom.nodes.len())
            .find(|&n| dom.tag(n) == Some(crate::dom::Tag::Svg))
            .unwrap();
        let expected = svg
            .replacen(
                "<path class=\"a\"/>",
                "<path fill=\"#f26522\" class=\"a\"/>",
                1,
            )
            .replacen(
                "<path class=\"b\"/>",
                "<path fill=\"#8dc63f\" class=\"b\"/>",
                1,
            )
            .replacen("fill=\"none\"", "fill=\"#f26522\"", 1);
        assert_eq!(apply_svg_paints(&view, id, svg.into()), expected);
        let big = alloc::format!("{svg}{}", " ".repeat(LIMIT - svg.len()));
        assert_eq!(apply_svg_paints(&view, id, big.clone()), big);
    }

    #[test]
    fn inline_svg_takes_variables_from_the_document() {
        let mut view = WebView::new_headless(400, 200);
        let svg = r#"<svg viewBox="0 0 1 1"><path fill="var(--logo)"/><path fill="var(--none, #123456)"/><path class="b" stroke='red'/></svg>"#;
        view.set_html_no_js(&alloc::format!(
            "<style>.dark{{--logo:var(--base);--base:#ffffff}} .b{{stroke:var(--logo)}}</style><div class=dark>{svg}</div>"
        ));
        view.relayout();
        let dom = view.dom().unwrap();
        let id = (0..dom.nodes.len()).find(|&n| dom.tag(n) == Some(crate::dom::Tag::Svg)).unwrap();
        assert_eq!(
            apply_svg_paints(&view, id, svg.into()),
            r##"<svg viewBox="0 0 1 1"><path fill="#ffffff"/><path fill="#123456"/><path class="b" stroke='#ffffff'/></svg>"##
        );
    }

    #[test]
    fn style_sheets_decide_about_every_look_of_a_drawing() {
        let mut view = WebView::new_headless(400, 200);
        let svg = r#"<svg viewBox="0 0 1 1"><defs><stop class="s"/></defs><g class="m"><path class="a" stroke-width="1"/><path class="b" style="stroke-width:9"/></g><path class="a"/></svg>"#;
        view.set_html_no_js(&alloc::format!(
            "<style>div{{--c:#111111;--w:2px}} .m{{--c:#222222;opacity:.5}} .a{{fill:var(--c);stroke-width:var(--w);stroke-dasharray:3 1}}
            .b{{stroke-width:4px;fill:rgba(255,0,0,.5);fill-rule:evenodd}} .s{{stop-color:var(--c);stop-opacity:.3}}</style><div>{svg}</div>"
        ));
        view.relayout();
        let dom = view.dom().unwrap();
        let id = (0..dom.nodes.len()).find(|&n| dom.tag(n) == Some(crate::dom::Tag::Svg)).unwrap();
        assert_eq!(
            apply_svg_paints(&view, id, svg.into()),
            r##"<svg viewBox="0 0 1 1"><defs><stop stop-color="#111111" stop-opacity=".3" class="s"/></defs><g opacity="0.5" class="m"><path fill="#222222" stroke-dasharray="3 1" class="a" stroke-width="2px"/><path fill="rgba(255,0,0,0.502)" fill-rule="evenodd" class="b" style="stroke-width:9"/></g><path fill="#111111" stroke-width="2px" stroke-dasharray="3 1" class="a"/></svg>"##
        );
    }

    #[test]
    fn only_very_large_drawings_lose_pixels() {
        assert_eq!(raster_size(5208, 256), (5208, 256));
        assert_eq!(raster_size(1920, 1080), (1920, 1080));
        assert_eq!(raster_size(0, 5), (1, 5));
        assert_eq!(raster_size(16384, 100), (8192, 50));
        let (w, h) = raster_size(8000, 4000);
        assert!(w * h <= 4 * 1024 * 1024 && w * h > 4_000_000 && w.abs_diff(2 * h) <= 2, "{w} {h}");
        assert_eq!(raster_size(u32::MAX, 1), (8192, 1));
    }

    #[test]
    fn files_tell_their_size_in_any_unit() {
        for (tag, size) in [
            ("<?xml version='1.0'?><svg stroke-width='3' width='540mm' height=\"406.39999mm\" viewBox='0 0 5 5'>", Some((2041, 1536))),
            ("<svg width='10' viewBox='0 0 20 40'/>", Some((10, 20))),
            ("<svg viewBox='0,0,24.2,12'>", Some((24, 12))),
            ("<svg width='100%' height='1em'>", Some((300, 16))),
            ("<svg height='2in' width='72pt'>", Some((96, 192))),
            ("<svg>", None),
        ] {
            assert_eq!(super::natural_size(tag.as_bytes()), size, "{tag}");
        }
    }

    #[test]
    fn inline_svg_paints_follow_the_color_scheme() {
        for (scheme, text, letter) in [("light", "#010101", "#030303"), ("dark", "#020202", "#040404")] {
            let mut view = WebView::new_headless(400, 200);
            let svg = r#"<svg viewBox="0 0 1 1"><path class="t"/><path class="l"/><path fill="var(--t)"/></svg>"#;
            view.set_html_no_js(&alloc::format!(
                "<style>:root{{color-scheme:{scheme};--t:light-dark(#010101,#020202)}}.t{{fill:var(--t)}}\
                 .l{{fill:light-dark(#030303,#040404)}}</style>{svg}"
            ));
            view.relayout();
            let dom = view.dom().unwrap();
            let id = (0..dom.nodes.len()).find(|&n| dom.tag(n) == Some(crate::dom::Tag::Svg)).unwrap();
            assert_eq!(
                apply_svg_paints(&view, id, svg.into()),
                alloc::format!(r##"<svg viewBox="0 0 1 1"><path fill="{text}" class="t"/><path fill="{letter}" class="l"/><path fill="{text}"/></svg>"##)
            );
        }
    }

    #[test]
    fn inline_svg_inherits_each_paint_from_nearest_html_ancestor() {
        let prepare = |outer: &str, svg: &str| {
            let mut view = WebView::new_headless(400, 200);
            view.set_html_no_js(&alloc::format!("{outer}{svg}</div>"));
            let dom = view.dom().unwrap();
            let id = (0..dom.nodes.len())
                .find(|&n| dom.tag(n) == Some(crate::dom::Tag::Svg))
                .unwrap();
            apply_svg_paints(&view, id, svg.into())
        };
        let outer = "<style>body{fill:red;stroke:blue} div{fill:currentColor}</style><body><div>";
        let svg = r#"<svg viewBox="0 0 9 9" style="width:100%"><path fill="none"/></svg>"#;
        assert_eq!(
            prepare(outer, svg),
            svg.replacen("<svg", r##"<svg fill="currentColor" stroke="#0000ff""##, 1)
        );
        let local = r#"<svg viewBox="0 0 9 9" fill="none" style="stroke:red"><path/></svg>"#;
        assert_eq!(prepare(outer, local), local);
        assert_eq!(
            prepare(r#"<div style="fill:currentColor">"#, svg),
            svg.replacen("<svg", r#"<svg fill="currentColor""#, 1)
        );
    }

    #[test]
    fn prepared_use_tracks_local_symbols_and_external_sprite_loads() {
        let mut view = WebView::new_headless(400, 200);
        view.set_html_no_js(r##"<svg id="source"><path fill="red"/></svg>
            <svg id="icon"><use href="#source"/><use href="icons.svg#more"/></svg>"##);
        let dom = view.dom().unwrap();
        let id = (0..dom.nodes.len()).find(|&n| dom.attr(n, "id") == Some("icon")).unwrap();
        let body = LocalSvgRoots::new(dom).prepare(id, inner_markup(dom, id).unwrap());
        assert!(body.contains("red"));
        let key = |markup: &str, rev| PaintKey::prepared(&view, id, markup, None, None, rev).unwrap();
        let first = key(&body, 0);
        assert!(first == key(&body, 0));
        assert!(first != key(&body.replace("red", "blue"), 0));
        assert!(first != key(&body, 512));
    }

    #[test]
    fn local_symbols_take_css_stroke_from_each_use_site() {
        let mut view = WebView::new_headless(400, 200);
        view.set_html_no_js(r##"<style>.line { stroke:currentColor }</style>
            <svg id="source" class="line" fill="none"><path d="M1 1L4 4"/></svg>
            <svg id="icon"><use href="#source"/></svg>"##);
        let dom = view.dom().unwrap();
        let id = (0..dom.nodes.len()).find(|&n| dom.attr(n, "id") == Some("icon")).unwrap();
        let inner = LocalSvgRoots::new(dom).prepare(id, inner_markup(dom, id).unwrap());
        let xml = apply_svg_paints(&view, id, alloc::format!("<svg>{inner}</svg>"));
        for color in [0x112233, 0xeeeeee] {
            let result = apply_svg_inherited_color(xml.clone(), Some(color));
            assert!(result.contains(&alloc::format!("<symbol stroke=\"#{color:06x}\"")));
            assert!(result.contains("fill=\"none\""));
        }
    }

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
    fn a_page_cannot_move_a_drawing_to_another_namespace() {
        let mut view = WebView::new_headless(400, 200);
        view.set_html_no_js(r#"<svg><g xmlns="x" fill="red"><path d="M0 0"/></g></svg>"#);
        let dom = view.dom().unwrap();
        let id = (0..dom.nodes.len()).find(|&n| dom.tag(n) == Some(crate::dom::Tag::Svg)).unwrap();
        assert_eq!(inner_markup(dom, id).unwrap(), r#"<g fill="red"><path d="M0 0"/></g>"#);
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
