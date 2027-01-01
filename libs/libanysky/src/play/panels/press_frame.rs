//! Steam follows the relief valve in the projected view.
use super::*;

pub(super) fn vent(p: &mut Plates, [x,y]: [f32;2], phase:f32) {
    let k = p.scale;
    let at = |dx: f32, dy: f32| [x + dx*k, y + dy*k];
    let vent = ((phase - 0.72) / 0.28).clamp(0.0, 1.0);
    if vent > 0.0 && vent < 1.0 {
        for j in 0..10 {
            let t = vent - 0.038 * j as f32;
            if t <= 0.0 { break; }
            let puff = at(18.0 * t * sin(9.0 * t), 6.0 - t*46.0);
            let alpha = 0.22 * (1.0 - t) * (1.0 - vent);
            p.dot(puff, (3.0 + 12.0*t)*k, [0.95, 0.91, 0.81, alpha]);
        }
    }
}
