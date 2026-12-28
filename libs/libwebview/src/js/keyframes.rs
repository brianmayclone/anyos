//! Values between two keyframes, https://www.w3.org/TR/css-animations-1/#keyframes
//! Each property has its own pair of keyframes around a moment. Where the
//! first or the last one is missing, the value without the animation counts.

use super::{apply_timing, computed_style_to_decl, interpolate_transform_value, lerp_color, lerp_i32};
use crate::css::{CssValue, Declaration, KeyframeSet, KeyframeStop, Property};
use crate::style::{ComputedStyle, TimingFunction};
use alloc::vec::Vec;

/// What an animation sets after `progress` thousandths of one iteration.
pub(super) fn values(set: &KeyframeSet, node: usize, styles: &[ComputedStyle], timing: TimingFunction, progress: i32) -> Vec<Declaration> {
    let base = styles.get(node).map(|style| (style, &styles[0]));
    let mut result: Vec<Declaration> = Vec::new();
    for declaration in set.stops.iter().flat_map(|stop| &stop.declarations) {
        let property = &declaration.property;
        if matches!(property, Property::AnimationTimingFunction) || declaration.important
            || result.iter().any(|known| known.property == *property)
        {
            continue;
        }
        result.extend(value(set, property, base, timing, progress));
    }
    result
}

fn value(
    set: &KeyframeSet, property: &Property, base: Option<(&ComputedStyle, &ComputedStyle)>, timing: TimingFunction, progress: i32,
) -> Option<Declaration> {
    // Among equal keyframes the last one counts.
    let last = |stop: &&KeyframeStop| stop.declarations.iter().any(|known| known.property == *property && !known.important);
    let declared = |stop: &KeyframeStop| stop.declarations.iter().rfind(|known| known.property == *property && !known.important).cloned();
    let before = set.stops.iter().filter(last).rfind(|stop| stop.offset <= progress);
    let after = set.stops.iter().filter(last).filter(|stop| stop.offset > progress).min_by_key(|stop| stop.offset);
    let unanimated = || base.and_then(|(style, _)| computed_style_to_decl(style, property));
    if progress >= 1000 {
        return match before {
            Some(stop) if stop.offset == 1000 => declared(stop),
            _ => unanimated(),
        };
    }
    let (start, end) = (before.map_or(0, |stop| stop.offset), after.map_or(1000, |stop| stop.offset));
    let timing = before.and_then(own_timing).unwrap_or(timing);
    let part = apply_timing(timing, (progress - start) * 1000 / (end - start).max(1)).clamp(0, 1000);
    let from = before.map_or_else(unanimated, declared);
    let Some(to) = after.map_or_else(unanimated, declared) else {
        // Nothing to go to: the value flips in the middle.
        return from.filter(|_| part < 500);
    };
    let Some(from) = from else { return (part >= 500).then_some(to) };
    between(&from, &to, part, base)
}

/// A keyframe can say how the time runs until the next one.
fn own_timing(stop: &KeyframeStop) -> Option<TimingFunction> {
    stop.declarations.iter().rev().find_map(|declaration| match (&declaration.property, &declaration.value) {
        (Property::AnimationTimingFunction, CssValue::Keyword(name)) => crate::style::parse_timing_function(name),
        _ => None,
    })
}

/// The value at `part` thousandths of the way. `base` is the style of the
/// element and of the root, to compare values written in different units.
pub(super) fn between(from: &Declaration, to: &Declaration, part: i32, base: Option<(&ComputedStyle, &ComputedStyle)>) -> Option<Declaration> {
    if part <= 0 {
        return Some(from.clone());
    }
    if part >= 1000 {
        return Some(to.clone());
    }
    let value = match (&from.value, &to.value) {
        // Visible as long as one of both ends is.
        (_, CssValue::Keyword(name)) if matches!(to.property, Property::Visibility) => {
            if name == "visible" { to.value.clone() } else { from.value.clone() }
        }
        (a, b) => match blend(&to.property, a, b, part) {
            Some(value) => value,
            None => {
                let computed = |declaration: &Declaration| {
                    let (style, root) = base?;
                    let (mut style, size) = (style.clone(), style.font_size);
                    crate::style::apply_declaration(&mut style, declaration, None, size, root.font_size);
                    style.finish_borders();
                    Some(computed_style_to_decl(&style, &declaration.property)?.value)
                };
                match (computed(from), computed(to)) {
                    (Some(a), Some(b)) => blend(&to.property, &a, &b, part),
                    _ => None,
                }.unwrap_or_else(|| if part < 500 { from.value.clone() } else { to.value.clone() })
            }
        },
    };
    Some(Declaration { property: to.property.clone(), value, important: false })
}

fn blend(property: &Property, from: &CssValue, to: &CssValue, part: i32) -> Option<CssValue> {
    Some(match (from, to) {
        (CssValue::Keyword(a), CssValue::Keyword(b)) if matches!(property,
            Property::SvgLook(i) if crate::css::SVG_LOOKS.get(*i as usize) == Some(&"stroke-dashoffset")) => {
            // Unitless SVG lengths and CSS px share the same user coordinate.
            let px = |s: &str| s.strip_suffix("px").unwrap_or(s).trim().parse::<f64>().ok().filter(|n| n.is_finite());
            let (a, b) = (px(a)?, px(b)?);
            let value = a + (b - a) * f64::from(part) / 1000.;
            if !value.is_finite() { return None; }
            CssValue::Keyword(alloc::format!("{value}"))
        }
        (CssValue::Keyword(a), CssValue::Keyword(b)) if matches!(property, Property::Transform) =>
            CssValue::Keyword(interpolate_transform_value(a, b, part)?),
        (CssValue::None, CssValue::Keyword(b)) if matches!(property, Property::Transform) =>
            CssValue::Keyword(interpolate_transform_value("none", b, part)?),
        (CssValue::Keyword(a), CssValue::None) if matches!(property, Property::Transform) =>
            CssValue::Keyword(interpolate_transform_value(a, "none", part)?),
        (CssValue::Number(a), CssValue::Number(b)) => CssValue::Number(lerp_i32(*a, *b, part)),
        (CssValue::Length(a, ours), CssValue::Length(b, unit)) if ours == unit => CssValue::Length(lerp_i32(*a, *b, part), *unit),
        (CssValue::Percentage(a), CssValue::Percentage(b)) => CssValue::Percentage(lerp_i32(*a, *b, part)),
        (CssValue::Color(a), CssValue::Color(b)) => CssValue::Color(lerp_color(*a, *b, part)),
        (a, b) if a == b => a.clone(),
        _ => return None,
    })
}

#[cfg(all(test, feature = "host"))]
mod tests {
    use crate::WebView;

    fn page(css: &str, body: &str) -> WebView {
        let mut page = WebView::new_headless(400, 300);
        page.set_html_no_js(&alloc::format!("<!DOCTYPE html><style>{css}</style>{body}"));
        page
    }

    /// `expression` for the element `b` after each of these steps.
    fn seen(page: &mut WebView, steps: &[u64], expression: &str) -> alloc::vec::Vec<alloc::string::String> {
        steps.iter().map(|&step| {
            page.tick_visual_only(step);
            page.eval_js_for_devtools(&alloc::format!("(s => {expression})(getComputedStyle(document.querySelector('b')))"));
            page.js_console().last().unwrap().trim_start_matches("< ").into()
        }).collect()
    }

    #[test]
    fn a_missing_end_is_the_value_without_the_animation() {
        for (frames, expected) in [
            ("to { width: 200px }", ["100px", "150px", "200px"]),
            ("from { width: 0 }", ["0px", "50px", "100px"]),
            ("50% { width: 300px }", ["100px", "300px", "100px"]),
            ("from { width: 2em } to { width: 72px }", ["32px", "52px", "72px"]),
            // Properties do not have to be in every keyframe.
            ("from { width: 0; opacity: 0 } 25% { opacity: 1 } to { width: 40px }", ["0px", "20px", "40px"]),
            // The time function belongs to each pair of keyframes.
            ("from { width: 0; animation-timing-function: step-end } 50% { width: 80px } to { width: 0 }", ["0px", "80px", "0px"]),
        ] {
            let css = alloc::format!("@keyframes k {{ {frames} }} b {{ display: block; width: 100px; animation: k 1s linear both }}");
            let mut page = page(&css, "<b>x</b>");
            assert_eq!(seen(&mut page, &[0, 500, 500], "s.width"), expected, "{frames}");
        }
    }

    #[test]
    fn a_spinner_turns_and_names_are_exact() {
        let css = "@keyframes spin { to { transform: rotate(360deg) } } @keyframes Spin { to { transform: none } }
            b { display: block; width: 40px; height: 40px; animation: spin 1s linear infinite }";
        let mut page = page(css, "<b></b>");
        let turned = |page: &WebView| {
            let mut open = alloc::vec![page.layout_root_ref().unwrap()];
            while let Some(bx) = open.pop() {
                if bx.effects.transform_rotate != 0 { return bx.effects.transform_rotate; }
                open.extend(bx.children.iter());
            }
            0
        };
        for turn in [9000, 18000, 27000] {
            page.tick_visual_only(250);
            assert_eq!(turned(&page), turn);
        }
    }

    #[test]
    fn shown_by_an_animation_means_the_content_too() {
        let css = "@keyframes fadeIn { 100% { opacity: 1; visibility: visible } } @keyframes out { to { visibility: hidden } }
            div { opacity: 0; visibility: hidden; animation: fadeIn 100ms linear 50ms forwards } p { visibility: hidden }
            div::before { content: 'Our ' } div::after { content: ''; visibility: hidden } #o::before { content: none }
            #o { all: unset; animation: out 100ms forwards }";
        let mut page = page(css, "<div><b>Cookies</b><p>never</p></div><div id=o>leaves</div>");
        let read = "s.visibility + getComputedStyle(document.querySelector('p')).visibility + getComputedStyle(document.querySelector('#o')).visibility";
        assert_eq!(seen(&mut page, &[20, 60, 100], read),
            ["hiddenhiddenvisible", "visiblevisiblevisible", "visiblevisiblehidden"].map(|text| text.replacen("visiblevisible", "visiblehidden", 1)));
        let shown = |page: &WebView| {
            let mut open = alloc::vec![page.layout_root_ref().unwrap()];
            let mut texts = alloc::vec::Vec::new();
            while let Some(bx) = open.pop() {
                texts.extend(bx.text.as_ref().filter(|_| !bx.visibility_hidden).map(|text| alloc::string::ToString::to_string(text)));
                open.extend(bx.children.iter());
            }
            texts.concat()
        };
        assert_eq!(shown(&page), "CookiesOur ");
    }

    #[test]
    fn a_menu_stays_visible_while_it_fades_out() {
        let css = "b { display: block; transition: opacity 100ms linear, visibility 0s linear 100ms } .off { opacity: 0; visibility: hidden }";
        let mut page = page(css, "<b><i>Menu</i></b>");
        page.eval_js_for_devtools("document.querySelector('b').className = 'off'");
        page.relayout();
        let read = "s.visibility + getComputedStyle(document.querySelector('i')).visibility";
        assert_eq!(seen(&mut page, &[50, 30, 40], read), ["visiblevisible", "visiblevisible", "hiddenhidden"]);
    }
}
