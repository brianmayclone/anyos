use libanysky::view::{shape::*, *};
use libanysky::rules::Kind;
fn top(s: &Shape) -> [f32; 2] { let n = 0; let _ = n; let k = STRIDE_; s.v.chunks(k).fold([-9.0f32, 0.0], |a, v| [a[0].max(v[1]), a[1].max(v[0].abs()).max(v[2].abs())]) }
