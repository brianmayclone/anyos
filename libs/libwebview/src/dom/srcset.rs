//! HTML image candidates use thousandths of a pixel per CSS pixel.
use super::{parse_density_score, parse_positive_int, supports_image_url, ImageSource};

/// Prefer the least density meeting the target, then the largest below it.
pub(super) fn density_rank(density: i32, scale_percent: u32) -> (bool, i32) {
    let target = scale_percent.saturating_mul(10).min(i32::MAX as u32) as i32;
    (density < target, (density - target).abs())
}

pub(super) fn pick_srcset_candidate<'a>(
    mut srcset: &'a str,
    fallback: Option<&'a str>,
    scale_percent: u32,
    size: impl Fn() -> i32,
) -> Option<ImageSource<'a>> {
    let rank = |density| density_rank(density, scale_percent);
    let mut best: Option<ImageSource> = None;
    let mut slot = None;
    while !srcset.is_empty() {
        srcset = srcset.trim_start_matches(|c: char| c == ',' || c.is_ascii_whitespace());
        // URL tokens may contain commas. Only discard a trailing comma
        // or consume one after the descriptor. This also handles "1x,b 2x".
        let end = srcset
            .find(|c: char| c.is_ascii_whitespace())
            .unwrap_or(srcset.len());
        let token = &srcset[..end];
        srcset = &srcset[end..];
        let url = token.trim_end_matches(',');
        let desc = if token.len() != url.len() {
            ""
        } else {
            let (desc, rest) = srcset.split_once(',').unwrap_or((srcset, ""));
            srcset = rest;
            desc.trim()
        };
        if url.is_empty() || !supports_image_url(url) {
            continue;
        }
        let density = if let Some(width) = desc.split_ascii_whitespace()
            .find_map(|part| part.strip_suffix('w')).and_then(parse_positive_int)
        {
            let slot = *slot.get_or_insert_with(|| size().max(1));
            (width as i64 * 1000 / slot as i64).clamp(1, i32::MAX as i64) as i32
        } else if desc.is_empty() {
            1000
        } else {
            let Some(d) = desc.strip_suffix('x').and_then(parse_density_score) else { continue };
            d
        };
        if best.is_none_or(|b| rank(density) < rank(b.density)) {
            best = Some(ImageSource { url, density });
        }
    }
    // An ordinary src competes as 1x only in a density list. On a tie
    // the explicit srcset candidate wins.
    if slot.is_none() && best.is_some_and(|b| rank(1000) < rank(b.density)) {
        if let Some(url) = fallback {
            return Some(ImageSource::normal(url));
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dom::Tag;

    #[test]
    fn srcset_candidates_allow_commas_inside_urls() {
        let srcset = "https://images.bild.de/article/hash,fc63157?w=320 320w, https://images.bild.de/article/hash,abc123?w=992 992w";

        assert_eq!(
            pick_srcset_candidate(srcset, None, 100, || 1024).map(|src| src.url),
            Some("https://images.bild.de/article/hash,abc123?w=992")
        );
    }

    #[test]
    fn density_list_uses_device_ratio_and_implicit_src() {
        for (srcset, fallback, expected) in [
            ("hi.png 2x", Some("fallback.png"), "fallback.png"),
            (
                "hi.png 2x, regular.png 1x",
                Some("fallback.png"),
                "regular.png",
            ),
            ("a.png 0.3x,b.png .6x", None, "b.png"),
            ("a.png 3x,b.png 1.5x,c.png 0.5x", None, "b.png"),
            ("bad.png 0x, middle.png 1.5x, ok.png", None, "ok.png"),
            ("a.png 1x, b.png 1x", None, "a.png"),
            ("a.avif 1x, b.png 2x", None, "b.png"),
        ] {
            let sel = pick_srcset_candidate(srcset, fallback, 100, || 1024).unwrap();
            assert_eq!(sel.url, expected);
        }
    }

    #[test]
    fn scale_changes_image_choice_without_changing_css_size() {
        let mut dom = crate::html::parse(r#"<img src="low.png" srcset="mid.png 1.5x, high.png 2x">
            <picture><source sizes="100px" srcset="a.png 100w, b.png 150w, c.png 200w">
            <img src="fallback.png"></picture>"#);
        let mut images = (0..dom.nodes.len()).filter(|&id| dom.tag(id) == Some(Tag::Img));
        let img = images.next().unwrap();
        let picture = images.next().unwrap();
        assert_eq!(dom.scale_percent, 100);
        for (scale, density, width, pixels) in [
            (100, "low.png", "a.png", 100),
            (125, "mid.png", "b.png", 150),
            (150, "mid.png", "b.png", 150),
            (175, "high.png", "c.png", 200),
            (300, "high.png", "c.png", 200),
            (100, "low.png", "a.png", 100),
        ] {
            dom.scale_percent = scale;
            for (id, url) in [(img, density), (picture, width)] {
                let source = dom.image_source(id).unwrap();
                assert_eq!((source.url, source.css_px(pixels)), (url, 100));
            }
        }
    }
}
