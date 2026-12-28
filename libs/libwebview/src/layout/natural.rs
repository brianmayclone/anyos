//! The size that pictures, drawings and videos have by themselves.

use super::*;

/// The parser keeps the markup of inline graphics as text.
pub(super) fn is_svg(dom: &Dom, id: NodeId) -> bool {
    dom.tag(id) == Some(Tag::Svg)
}

/// Generate the synthetic image-cache key for an inline `<svg>` node.
///
/// Must match the key produced by `surf::resources::inline_svg_key`.
pub(crate) fn svg_inline_key(node_id: NodeId) -> String {
    let mut s = String::from("__svg_");
    let mut n = node_id;
    if n == 0 {
        s.push('0');
    } else {
        let mut buf = [0u8; 20];
        let mut pos = 20usize;
        while n > 0 {
            pos -= 1;
            buf[pos] = b'0' + (n % 10) as u8;
            n /= 10;
        }
        for &b in &buf[pos..] {
            s.push(b as char);
        }
    }
    s.push_str("__");
    s
}

pub(super) fn parse_svg_viewbox_size(value: &str) -> Option<(i32, i32)> {
    let mut parts = [0i32; 4];
    let mut count = 0usize;
    for part in value
        .split(|ch: char| ch == ',' || ch.is_ascii_whitespace())
        .filter(|part| !part.is_empty())
    {
        if count >= 4 {
            break;
        }
        let mut int_part = 0i32;
        let mut saw_digit = false;
        for b in part.as_bytes() {
            if b.is_ascii_digit() {
                saw_digit = true;
                int_part = int_part
                    .saturating_mul(10)
                    .saturating_add((b - b'0') as i32);
            } else if *b == b'.' {
                break;
            } else if saw_digit {
                break;
            }
        }
        if !saw_digit {
            return None;
        }
        parts[count] = int_part;
        count += 1;
    }
    if count == 4 && parts[2] > 0 && parts[3] > 0 {
        Some((parts[2], parts[3]))
    } else {
        None
    }
}

/// The sizes a drawing names itself arrive with its style, unless a rule sets
/// them back to `auto`. Then they are its natural size.
pub(super) fn natural_drawing(dom: &Dom, node_id: NodeId, style: &ComputedStyle) -> replaced::Natural {
    let view_box = dom
        .attr(node_id, "viewBox")
        .or_else(|| dom.attr(node_id, "viewbox"))
        .and_then(parse_svg_viewbox_size)
        .filter(|&(w, h)| w > 0 && h > 0);
    let length = |name| {
        let length = crate::inline_svg::length_in_pixels(dom.attr(node_id, name)?, font_size_px(style) as f32)?;
        Some(((length + 0.5) as i32).clamp(1, 65535))
    };
    let own = (length("width"), length("height"));
    let scaled = |size: i32, by: i32, from: i32| (size as i64 * by as i64 / from.max(1) as i64) as i32;
    let ratio = own.0.zip(own.1).or(view_box);
    replaced::Natural {
        size: match (own, ratio) {
            ((Some(w), Some(h)), _) => (w, h),
            ((Some(w), None), ratio) => (w, ratio.map_or(150, |(rw, rh)| scaled(w, rh, rw))),
            ((None, Some(h)), ratio) => (ratio.map_or(300, |(rw, rh)| scaled(h, rw, rh)), h),
            (_, ratio) => (300, ratio.map_or(150, |(rw, rh)| scaled(300, rh, rw))),
        },
        ratio,
        fills: own == (None, None) && view_box.is_some(),
    }
}

/// Outer width a drawing without a size of its own starts with as a flex or
/// grid item. `cross` is the height it is stretched to.
pub(crate) fn filling_width(
    dom: &Dom, node_id: NodeId, images: &ImageCache, style: &ComputedStyle, available: i32, cross: Option<i32>,
) -> Option<i32> {
    if !matches!(dom.tag(node_id), Some(Tag::Svg | Tag::Img))
        || style.width.is_some() || style.width_pct.is_some() || style.mixed.width_calc.is_some()
        || style.height.is_some() || style.mixed.height_calc.is_some()
    {
        return None;
    }
    let natural = natural_size(dom, node_id, images, style.generated.content_url.as_deref(), style);
    let (w, h) = natural.ratio.filter(|_| natural.fills)?;
    let width = match cross {
        Some(cross) => {
            let down = style.padding_top + style.padding_bottom + style.border_top.width + style.border_bottom.width
                + style.margin_top + style.margin_bottom;
            ((cross - down).max(0) as i64 * w as i64 / h as i64) as i32 + inline_edges(style)
        }
        None => available - style.margin_left - style.margin_right,
    };
    Some(width.max(0))
}

/// Outer width without margins of a floating or positioned picture that has a
/// ratio but no size. It fills the space instead of shrinking to nothing.
pub(super) fn filled_width(dom: &Dom, node_id: NodeId, images: &ImageCache, style: &ComputedStyle, available: i32) -> Option<i32> {
    filling_width(dom, node_id, images, style, available, None)?;
    let natural = natural_size(dom, node_id, images, style.generated.content_url.as_deref(), style);
    let across = inline_edges(style);
    let down = style.padding_top + style.padding_bottom + style.border_top.width + style.border_bottom.width;
    let around = replaced::Surroundings { width: Some(available), height: 0, edges: (across, down) };
    Some(replaced::used_size(style, natural, around).0.saturating_add(across))
}

/// Size and ratio a replaced element brings along. The attributes of an
/// image are hints of the cascade and only give the ratio until it is loaded;
/// without data it takes no space (HTML, 15.4.3).
/// The image a video shows: its frame, and the poster until there is one.
pub(super) fn video_picture(dom: &Dom, id: NodeId, images: &ImageCache) -> String {
    let frame = crate::video_snapshot_key(id, dom.attr(id, "controls").is_some());
    match dom.poster(id).filter(|_| images.peek(&frame).is_none()) {
        Some(poster) => String::from(poster),
        None => frame,
    }
}

pub(crate) fn natural_size(
    dom: &Dom,
    node_id: NodeId,
    images: &ImageCache,
    replacement: Option<&str>,
    style: &ComputedStyle,
) -> replaced::Natural {
    if replacement.is_none() && dom.tag(node_id) == Some(Tag::Svg) {
        return natural_drawing(dom, node_id, style);
    }
    let attributes = || {
        let from = dom.image_dimensions(node_id);
        let size = |name| dom.attr(from, name).and_then(parse_attr_int);
        (size("width"), size("height"))
    };
    let tag = dom.tag(node_id);
    if replacement.is_none() && matches!(tag, Some(Tag::Canvas | Tag::Video | Tag::Iframe)) {
        let (width, height) = attributes();
        // The size of the poster counts until that of the video is known.
        let poster = dom.poster(node_id).and_then(|url| images.peek(url)).map(|image| (image.width as i32, image.height as i32));
        if let (Some(size), None, None) = (poster, width, height) {
            return replaced::Natural { size, ratio: Some(size), fills: false };
        }
        let ratio = (width.unwrap_or(300), height.unwrap_or(150));
        return replaced::Natural {
            size: if tag == Some(Tag::Canvas) { ratio } else { (300, 150) },
            ratio: Some(ratio).filter(|_| tag != Some(Tag::Iframe)),
            fills: false,
        };
    }
    // A file with a view box alone has a ratio but no size.
    let source = replacement.or_else(|| dom.image_source(node_id).map(|src| src.url));
    let vector = source.and_then(|src| images.peek(src)).filter(|image| image.extent != Extent::Fixed);
    if let Some(image) = vector {
        let (w, h) = (image.width as i32, image.height as i32);
        if image.extent == Extent::Free {
            return replaced::Natural { size: (w, h), ratio: None, fills: false };
        }
        let size = (300, (300 * h as i64 / w.max(1) as i64) as i32);
        return replaced::Natural { size, ratio: Some((w, h)), fills: true };
    }
    let natural = match replacement {
        Some(src) => images.peek(src).map(|image| (image.width as i32, image.height as i32)),
        None => dom.image_source(node_id).and_then(|src| {
            let image = images.peek(src.url)?;
            Some((src.css_px(image.width), src.css_px(image.height)))
        }),
    };
    let ratio = natural.or_else(|| {
        let (width, height) = attributes();
        width.zip(height)
    });
    replaced::Natural { size: natural.unwrap_or((0, 0)), ratio, fills: false }
}

/// Outer width of a replaced element while its parent measures itself.
pub(crate) fn replaced_max_content(
    dom: &Dom, styles: &[ComputedStyle], node_id: NodeId, style: &ComputedStyle, images: &ImageCache,
) -> i32 {
    let across = inline_edges(style);
    let down = style.padding_top + style.padding_bottom + style.border_top.width + style.border_bottom.width;
    let by_parent = style.height_pct.is_some() || style.mixed.height_calc.is_some()
        || style.max_height.is_some_and(|limit| limit < 0) || style.mixed.max_height_calc.is_some();
    let height = if by_parent { height_around(dom, styles, node_id).unwrap_or(0) } else { 0 };
    let around = replaced::Surroundings { width: None, height, edges: (across, down) };
    let natural = natural_size(dom, node_id, images, style.generated.content_url.as_deref(), style);
    replaced::used_size(style, natural, around).0.saturating_add(across)
}

/// Content height of the box around `node_id`, if the styles alone tell it.
/// A picture as high as its box has its width from there, also while the
/// boxes around it still measure themselves.
pub(super) fn height_around(dom: &Dom, styles: &[ComputedStyle], node_id: NodeId) -> Option<i32> {
    let parent = dom.nodes[node_id].parent?;
    let style = styles.get(parent)?;
    let outside = dom.nodes[parent].parent.and_then(|outer| styles.get(outer));
    let item = outside.is_some_and(|outer| matches!(outer.display, Display::Flex | Display::InlineFlex));
    if style.display == Display::Contents || style.display == Display::Inline && !item {
        return height_around(dom, styles, parent);
    }
    let edges = style.padding_top + style.padding_bottom + style.border_top.width + style.border_bottom.width;
    let sized = |height: i32| if style.box_sizing == BoxSizing::BorderBox { height - edges } else { height };
    if let Some(height) = style.height {
        return Some(sized(height).max(0));
    }
    if let Some(share) = style.height_pct {
        return height_around(dom, styles, parent).map(|height| sized(percent_of(height, share)).max(0));
    }
    // An item stretched across its line is as high as the container.
    let outer = outside.filter(|_| item && style.mixed.height_calc.is_none())?;
    let stretched = matches!(style.align_self.unwrap_or(outer.align_items), AlignItems::Stretch)
        && matches!(outer.flex_direction, FlexDirection::Row | FlexDirection::RowReverse)
        && outer.flex_wrap == crate::style::FlexWrap::Nowrap && !style.margin_top_auto && !style.margin_bottom_auto;
    if !stretched {
        return None;
    }
    height_around(dom, styles, parent)
        .map(|height| (height - style.margin_top - style.margin_bottom - edges).max(0))
}

pub(super) fn scaled_image_dimension(size: i32, numerator: i32, divisor: i32) -> i32 {
    ((size as i64 * numerator as i64 + divisor as i64 / 2) / divisor.max(1) as i64).clamp(1, 65535)
        as i32
}

/// Parse a positive integer from an HTML attribute value.
///
/// Uses saturating arithmetic to prevent overflow; caps the result at
/// 65535 to keep layout dimensions safely within i32 range even after
/// subsequent multiplications (e.g. `cols * 8`).
pub(crate) fn parse_attr_int(s: &str) -> Option<i32> {
    let s = s.trim();
    let bytes = s.as_bytes();
    if bytes.is_empty() {
        return None;
    }
    let mut val: i32 = 0;
    for &b in bytes {
        if b.is_ascii_digit() {
            val = val.saturating_mul(10).saturating_add((b - b'0') as i32);
            if val > 65535 {
                val = 65535;
                break;
            }
        } else {
            break;
        }
    }
    if val > 0 {
        Some(val)
    } else {
        None
    }
}
