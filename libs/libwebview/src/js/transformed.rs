//! Where rotated and scaled elements are (CSS Transforms 1, 6). The layout
//! keeps the boxes as they were before, only moved.
use super::*;

/// An affine map of the page, `[a, b, c, d, e, f]` as in `matrix()`.
pub(super) type Matrix = [f64; 6];

pub(super) const SAME: Matrix = [1., 0., 0., 1., 0., 0.];

/// `inner` first, then `outer`.
fn then(outer: &Matrix, inner: &Matrix) -> Matrix {
    let [a, b, c, d, e, f] = *outer;
    let [g, h, i, j, k, l] = *inner;
    [a * g + c * h, b * g + d * h, a * i + c * j, b * i + d * j, a * k + c * l + e, b * k + d * l + f]
}

/// The map for a box at this place of the page and all that is inside. None
/// if it is that of its parent.
pub(super) fn of(bx: &crate::LayoutBox, x: i32, y: i32, outer: &Matrix) -> Option<Matrix> {
    let effects = &bx.effects;
    let (sx, sy) = (effects.transform_sx, effects.transform_sy);
    if (sx, sy, effects.transform_rotate) == (1000, 1000, 0) {
        return None;
    }
    let origin = |start: i32, size: i32, value: i32, percent: bool| {
        start as f64 + if percent { size as f64 * value as f64 / 10000. } else { value as f64 }
    };
    let ox = origin(x, bx.width, effects.transform_origin_x, effects.transform_origin_x_is_percent);
    let oy = origin(y, bx.height, effects.transform_origin_y, effects.transform_origin_y_is_percent);
    let (sin, cos) = crate::renderer::rotation_components(effects.transform_rotate);
    let (sin, cos, sx, sy) = (sin as f64, cos as f64, sx as f64 / 1000., sy as f64 / 1000.);
    let (a, b, c, d) = (cos * sx, sin * sx, -sin * sy, cos * sy);
    Some(then(outer, &[a, b, c, d, ox - a * ox - c * oy, oy - b * ox - d * oy]))
}

/// The smallest rectangle around the image of this one, in 1/64 px.
pub(super) fn around(matrix: &Matrix, [x, y, w, h]: [i32; 4]) -> [i32; 4] {
    let [a, b, c, d, e, f] = *matrix;
    let (x, y, w, h) = (x as f64, y as f64, w as f64, h as f64);
    let side = |p: f64, q: f64, start: f64| {
        let start = p * x + q * y + start;
        let (low, high) = ((p * w).min(0.) + (q * h).min(0.), (p * w).max(0.) + (q * h).max(0.));
        let fine = |value: f64| (value * 64. + if value < 0. { -0.5 } else { 0.5 }) as i32;
        (fine(start + low), fine(high - low))
    };
    let ((left, width), (top, height)) = (side(a, c, e), side(b, d, f));
    [left, top, width, height]
}

/// The rectangle an element shows itself in, if it differs from its box.
pub(super) fn rect(vm: &mut Vm, node: i64) -> Option<[f64; 4]> {
    let bridge = get_bridge(vm)?;
    let id = bridge.geometry_id(node)?;
    let rect = *bridge.geometry.transformed.get(&id)?;
    let stuck = super::stuck_by(&bridge.stuck, bridge.dom(), id) as f64;
    let [x, y, w, h] = rect.map(|value| value as f64 / 64.);
    let [across, down] = super::box_scroll::moved(bridge, id).map(f64::from);
    Some([x + across, y + stuck + down, w, h])
}

#[test]
fn rectangles_of_rotated_and_scaled_elements() {
    let mut page = crate::WebView::new_headless(800, 600);
    page.set_html_no_js("<style>body{margin:0}.a{position:absolute;left:200px;top:100px;width:100px;height:40px}b{display:block;width:20px;height:10px}</style>\
        <div class=a style='transform:rotate(90deg)'><b></b></div><div class=a style='transform:scale(2)'><b></b></div>\
        <div class=a style='transform:scale(0)'></div><div class=a style='transform:rotate(180deg);transform-origin:0 0'></div><div class=a></div>");
    page.execute_js(&[String::from("console.log([...document.querySelectorAll('div, b')].map(e => { \
        const r = e.getBoundingClientRect(); return [r.x, r.y, r.width, r.height, e.offsetWidth].map(Math.round).join() }).join(' '))")]);
    assert_eq!(page.js_console(), ["230,70,40,100,100 260,70,10,20,20 150,80,200,80,100 150,80,40,20,20 250,120,0,0,100 100,60,100,40,100 200,100,100,40,100"]);
}
