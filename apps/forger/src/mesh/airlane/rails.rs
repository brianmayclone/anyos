//! The streetcar shares the road surface. Only the steel running faces show
//! through the paving. Poles and cantilevers stand on the inside of the loop.
use super::*;

const UP: V3 = [0., 1., 0.];
const CONTACT: f32 = 3.85; // top of the pantograph
const GAUGE: f32 = 0.86; // centre of a wheel tread from the axle midpoint

// An open-ended bar. Adjacent spans share their end rings.
fn bar(out: &mut Vec<f32>, a: V3, b: V3, left: V3, right: V3, h: V3) {
    for sign in [-1., 1.] {
        let u = scale(h, sign);
        let (l, r) = (scale(left, sign), scale(right, sign));
        let (p, q) = (add(a, u), add(b, u));
        paint(
            out,
            [sub(p, left), add(p, left), add(q, right), sub(q, right)],
            block::BASALT,
            1.,
            normalize(u),
        );
        let (p, q) = (add(a, l), add(b, r));
        paint(
            out,
            [sub(p, h), add(p, h), add(q, h), sub(q, h)],
            block::BASALT,
            1.,
            normalize(add(l, r)),
        );
    }
}

fn support(out: &mut Vec<f32>, path: &Loop, (p, forward): (V3, V3)) {
    let side = cross(forward, UP);
    let toward = if dot(sub(path.centre, p), side) > 0. {
        side
    } else {
        scale(side, -1.)
    };
    let foot = add(p, scale(toward, 1.93));
    let height = scale(UP, CONTACT + 0.10);
    let head = add(foot, height);
    let w = scale(forward, 0.065);
    bar(out, foot, head, w, w, scale(toward, 0.065));
    let w = scale(forward, 0.045);
    bar(out, add(p, height), head, w, w, scale(UP, 0.045));
}

fn span(out: &mut Vec<f32>, (p, f): (V3, V3), (q, g): (V3, V3)) {
    let (a, b) = (cross(f, UP), cross(g, UP));
    let track = |base, side, x| add(add(base, scale(UP, 0.016)), scale(side, x));
    for x in [-GAUGE, GAUGE] {
        paint(
            out,
            [
                track(p, a, x - 0.065),
                track(p, a, x + 0.065),
                track(q, b, x + 0.065),
                track(q, b, x - 0.065),
            ],
            block::CONCRETE,
            1.,
            UP,
        );
    }
    let h = scale(UP, CONTACT + 0.028);
    bar(
        out,
        add(p, h),
        add(q, h),
        scale(a, 0.028),
        scale(b, 0.028),
        scale(UP, 0.028),
    );
}

pub(super) fn build(out: &mut Vec<f32>, path: &Loop) {
    let mut last = path.at(0.);
    path.segments(|distance, next| {
        if let Some((at, straight)) = distance {
            for i in 0..=4 {
                support(out, path, path.at(at + straight * (i as f32 / 4.)));
            }
        }
        span(out, last, next);
        last = next;
    });
}

#[test]
fn tram_wire_touches_the_collector_and_masts_stay_off_the_car_lane() {
    for x in [-1., 1.] {
        let path = Loop {
            centre: [0.; 3],
            across: [0., 0., x],
            along: [1., 0., 0.],
            road: true,
            radius: BEND - 1.23,
        };
        let mut mesh = Vec::new();
        build(&mut mesh, &path);
        assert!(mesh.len() <= 800 * 3 * FLOATS_PER_VERTEX);
        let mut feet = 0;
        let mut rail = [false; 2];
        let mut wire = false;
        for v in mesh.chunks_exact(FLOATS_PER_VERTEX) {
            assert!(v.iter().all(|n| n.is_finite()));
            let dx = (v[2].abs() - A).max(0.);
            let dz = (v[0].abs() - B).max(0.);
            let offset = crate::math::sqrt(dx * dx + dz * dz) - path.radius;
            if v[1] == 0. {
                feet += 1;
                assert!((-2.01..-1.84).contains(&offset));
            } else if v[1] < 0.1 {
                assert!((offset.abs() - GAUGE).abs() < 0.07);
                rail[usize::from(offset > 0.)] = true;
            } else if (v[1] - CONTACT).abs() < 0.001 {
                assert!(offset.abs() < 0.04);
                wire = true;
            }
        }
        assert!(feet > 0 && rail == [true, true] && wire);
    }
}
