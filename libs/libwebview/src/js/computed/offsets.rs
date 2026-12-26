//! `top`, `right`, `bottom` and `left` of positioned boxes report where the
//! layout put them (CSSOM, 9: resolved values).

use super::*;
use crate::js::{box_scroll, element::laid_out_rect, get_bridge, DomBridge};
use crate::css::deferred::{is_expression, percent_of};
use crate::style::Display;
use libjs::Vm;

pub(super) const SIDES: [&str; 4] = ["top", "right", "bottom", "left"];

/// The padding box or, for boxes in the flow, the content box that the
/// offsets of the element refer to.
fn container(bridge: &DomBridge, id: usize, position: Position, page: [i32; 4]) -> Option<[i32; 4]> {
    if position == Position::Fixed {
        return Some(page);
    }
    let in_flow = position != Position::Absolute;
    let geometry = &bridge.geometry;
    let above = bridge.with_layout_dom(|dom| {
        let mut parent = crate::layout::flat::Slots::parent_of(dom, id);
        while let Some(above) = parent {
            let holds = if in_flow {
                !matches!(geometry.displays.get(above), Some(Display::Inline | Display::Contents))
            } else {
                geometry.controls.get(above).is_some_and(|style| style.holds_absolute)
            };
            if holds {
                break;
            }
            parent = crate::layout::flat::Slots::parent_of(dom, above);
        }
        parent
    });
    let Some(above) = above else { return Some(page) };
    // The offsets do not depend on how far the contents are scrolled.
    let ([own_x, own_y], [left, top]) = (box_scroll::known(bridge, id), box_scroll::known(bridge, above));
    let [x, y, width, height] = geometry.get(above).copied().flatten()?;
    let (x, y) = (x + left - own_x, y + top - own_y);
    let style = geometry.controls.get(above)?;
    let [top, right, bottom, left] = style.border_width;
    let inner = [x + left, y + top, width - left - right, height - top - bottom];
    if !in_flow {
        return Some(inner);
    }
    let [top, right, bottom, left] = style.padding;
    let [x, y, width, height] = inner;
    Some([x + left, y + top, width - left - right, height - top - bottom])
}

/// Replace the offsets of the cascade by those of the box, if there is one.
pub(in crate::js) fn resolve(vm: &mut Vm, node: i64, style: &mut JsObject) {
    let Some((id, position, offsets, margin)) = get_bridge(vm).and_then(|bridge| {
        let id = bridge.geometry_id(node)?;
        let style = bridge.geometry.controls.get(id)?;
        (style.position != Position::Static).then_some((id, style.position, style.offsets, style.margin))
    }) else { return };
    let Some([x, y, width, height]) = laid_out_rect(vm, node) else { return };
    let (across, down) = crate::js::window::current_viewport(vm);
    let Some(bridge) = get_bridge(vm) else { return };
    // A scrollbar takes its share of the window.
    let across = bridge.with_layout_dom(|dom| dom.find_html())
        .and_then(|html| bridge.geometry.get(html).copied().flatten())
        .map_or(across as i32, |html| html[2]);
    let Some([left, top, wide, high]) = container(bridge, id, position, [0, 0, across, down as i32]) else { return };
    let given = |side: usize| offsets[side].map(|(px, share)| {
        let whole = if side % 2 == 0 { high } else { wide };
        // The share may stand for an expression such as `max(82%, 50% + 9px)`.
        i64::from(px) + if is_expression(share) {
            i64::from(percent_of(whole, share)) * 100
        } else {
            i64::from(share) * i64::from(whole) / 100
        }
    });
    let taken = [
        y - margin[0] - top, left + wide - (x + width + margin[1]),
        top + high - (y + height + margin[2]), x - margin[3] - left,
    ];
    let mut used = [const { String::new() }; 4];
    for side in 0..4 {
        let opposite = (side + 2) % 4;
        let value = match (given(side), position) {
            // The start side wins if both are set.
            (_, Position::Relative) if side == 1 || side == 2 => given(opposite).map(|px| -px).or(given(side)).unwrap_or(0),
            (value, Position::Relative) => value.or(given(opposite).map(|px| -px)).unwrap_or(0),
            (Some(px), _) => px,
            (None, Position::Sticky) => {
                used[side] = String::from("auto");
                continue;
            }
            (None, _) => i64::from(taken[side]) * 100,
        };
        used[side] = format!("{}px", hundredths(value as i32));
    }
    style.set(String::from("inset"), JsValue::String(shorthand(&used).into()));
    for (side, value) in SIDES.iter().zip(used) {
        style.set(String::from(*side), JsValue::String(value.into()));
    }
}

#[test]
fn offsets_of_positioned_boxes_are_lengths() {
    let mut page = crate::WebView::new_headless(500, 400);
    page.set_html_no_js("<style>body{margin:0}.c{position:relative;width:200px;height:100px;border:5px solid;padding:10px}\
        #f{position:fixed;bottom:16px;left:10%;height:20px;width:50px}#a{position:absolute;top:10%;right:8px;width:40px;height:30px}\
        #r{position:relative;bottom:3px}#s{position:sticky;top:4px}#n{position:absolute;top:10%;display:none}\
        #m{position:absolute;left:max(20%,10% + 90px);top:min(50%,3px + 10%)}</style>\
        <div class=c><i id=a></i><i id=m></i><p id=r>r</p></div><p id=s>s</p><p id=n>n</p><b id=t style='top:7px'>t</b><u id=f></u>");
    page.execute_js(&[String::from(r#"
        window.seen = ['f', 'a', 'r', 's', 'n', 't', 'm'].map(id => {
            const s = getComputedStyle(document.getElementById(id));
            return [s.top, s.right, s.bottom, s.left].join(' ');
        }).join('|');
    "#)]);
    let seen = page.js_runtime.eval_with_dom("window.seen", page.dom_val.as_ref().unwrap());
    assert_eq!(seen.to_js_string(), "364px 400px 16px 50px|12px 8px 78px 172px|-3px 0px 3px 0px|4px auto auto auto|\
        10% auto auto auto|7px auto auto auto|15px 108px 105px 112px");
}
