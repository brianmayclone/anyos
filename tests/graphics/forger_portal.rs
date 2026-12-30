//! The mouths of tunnels: a hill with an edge, a wall, an arch and a vault.
#![allow(dead_code)]
extern crate alloc;
extern crate self as anyos_std;
pub mod i18n {
    pub fn lang() -> &'static str {
        "en"
    }
}
#[path = "../../libs/libforger/src/block.rs"]
mod block;
#[path = "../../libs/libforger/src/circuit.rs"]
mod circuit;
#[path = "../../libs/libforger/src/math.rs"]
mod math;
#[path = "../../libs/libforger/src/machines.rs"]
mod machines;
#[path = "../../libs/libforger/src/physics.rs"]
mod physics;
#[path = "../../apps/forger/src/mesh.rs"]
mod mesh;
#[path = "../../libs/libforger/src/noise.rs"]
mod noise;
#[path = "../../apps/forger/src/render/detail.rs"]
mod detail;
#[path = "../../apps/forger/src/render/glow.rs"]
mod glow;
#[path = "../../apps/forger/src/render/surface.rs"]
mod surface;
#[path = "../../apps/forger/src/textures.rs"]
mod textures;
#[path = "../../libs/libforger/src/land.rs"]
mod land;
#[path = "../../libs/libforger/src/relief.rs"]
mod relief;
#[path = "../../libs/libforger/src/tokamak.rs"]
mod tokamak;
#[path = "../../libs/libforger/src/world.rs"]
mod world;

use land::line::bore::Bore;
use math::*;
use mesh::FLOATS_PER_VERTEX as N;
use world::World;

const WAYS: [[i32; 2]; 4] = [[0, -1], [1, 0], [0, 1], [-1, 0]];

/// Rail columns at the mouths of tunnels, with the direction out of the hill.
fn mouths(w: &World, most: usize) -> Vec<([i32; 2], Bore, [i32; 2])> {
    let [hx, _, hz] = w.lines.home().unwrap();
    let leg = w.lines.leg(hx + 9, hz).unwrap();
    (0..leg.long())
        .map(|s| leg.column(s))
        .filter_map(|[x, z]| Some(([x, z], w.lines.bore(x, z).filter(|b| b.mouth != [false; 2])?)))
        .map(|(at, b)| (at, b, WAYS[(b.ahead + if b.mouth[1] { 0 } else { 2 }) % 4]))
        .take(most)
        .collect()
}

fn land(seed: u32) -> World {
    World::with_land(land::mix(seed), land::NEWEST)
}

/// All triangles of the chunks around a column.
fn triangles(w: &World, [x, z]: [i32; 2]) -> Vec<[V3; 3]> {
    let near = (-1..=1).flat_map(|i| (-1..=1).map(move |k| (x.div_euclid(16) + i, z.div_euclid(16) + k)));
    near.flat_map(|(cx, cz)| {
        let mesh = mesh::build_chunk_mesh(w, cx, cz);
        let solid = mesh.solid_vertex_count as usize * N;
        mesh.vertices[..solid].chunks_exact(3 * N).map(|t| [0, 1, 2].map(|i| [t[i * N], t[i * N + 1], t[i * N + 2]])).collect::<Vec<_>>()
    })
    .collect()
}

/// Whether a line from `a` to `b` goes through a triangle.
fn hit([p, q, r]: &[V3; 3], a: V3, b: V3) -> bool {
    let (d, e, f) = (sub(b, a), sub(*q, *p), sub(*r, *p));
    let h = cross(d, f);
    let det = dot(e, h);
    if det.abs() < 1e-7 {
        return false;
    }
    let s = sub(a, *p);
    let u = dot(s, h) / det;
    let c = cross(s, e);
    let v = dot(d, c) / det;
    let t = dot(f, c) / det;
    u >= 0.0 && v >= 0.0 && u + v <= 1.0 && (0.0..=1.0).contains(&t)
}

#[test]
fn a_train_goes_through_and_nothing_hangs_into_its_way() {
    let mut w = land(42);
    let all = mouths(&w, 4);
    assert!(all.len() >= 2, "{}", all.len());
    for (at, bore, out) in all {
        w.ensure_chunks_around(at[0], at[1], 3);
        let shapes = triangles(&w, at);
        // As wide and as high as an engine with its chimney.
        for (side, up) in [(0.0, 1.6), (0.75, 1.6), (-0.75, 1.6), (0.75, 2.4), (-0.75, 2.4), (0.0, 2.9), (0.45, 2.9)] {
            let p = |far: f32| [at[0] as f32 + 0.5 + out[0] as f32 * far - out[1] as f32 * side, bore.y as f32 + 1.0 + up, at[1] as f32 + 0.5 + out[1] as f32 * far + out[0] as f32 * side];
            let block = shapes.iter().find(|t| hit(t, p(4.0), p(-0.9)));
            assert!(block.is_none(), "{at:?} {side} {up}: {block:?}");
        }
    }
}

#[test]
fn the_wall_covers_the_whole_edge_of_the_hill() {
    let mut w = land(42);
    for (at, bore, out) in mouths(&w, 4) {
        w.ensure_chunks_around(at[0], at[1], 3);
        let shapes = triangles(&w, at);
        let mut looks = 0;
        for f in -11..=11i32 {
            let column = |far: i32| [at[0] + out[0] * far - out[1] * f, at[1] + out[1] * far + out[0] * f];
            let ([ix, iz], [ox, oz]) = (column(0), column(1));
            let (hill, floor) = (w.lines.height(ix, iz), w.lines.height(ox, oz));
            for y in floor + 2..hill.min(bore.y + 8) {
                // Into the hill, but not into the tunnel.
                if f.abs() <= 1 && y <= bore.y + 5 {
                    continue;
                }
                let p = |far: f32| [ix as f32 + 0.5 + out[0] as f32 * far, y as f32 + 0.45, iz as f32 + 0.5 + out[1] as f32 * far];
                let wall = shapes.iter().any(|t| hit(t, p(0.78), p(0.55)));
                assert!(wall, "nothing at {f}, {y} of {at:?}, floor {floor}, hill {hill}");
                looks += 1;
            }
        }
        assert!(looks > 25, "{looks}");
    }
}

#[test]
fn hill_and_cutting_do_not_run_together() {
    let mut w = land(42);
    for (at, bore, out) in mouths(&w, 4) {
        w.ensure_chunks_around(at[0], at[1], 3);
        let slope = |far: i32| relief::Slope::of(&w, at[0] + out[0] * far, at[1] + out[1] * far);
        let low = slope(1).map_or(bore.y as f32 + 1.0, |s| s.corners.into_iter().fold(0.0, f32::max));
        assert!(low < bore.y as f32 + 1.6, "the hill lies on the rails: {low}");
        let high = slope(0).map_or(99.0, |s| s.lowest());
        assert!(high > bore.y as f32 + 6.0, "the hill hangs into the tunnel: {high}");
    }
}

#[test]
fn whoever_digs_the_arch_away_sees_it_go() {
    let mut w = land(42);
    let (at, bore, _) = mouths(&w, 1)[0];
    w.ensure_chunks_around(at[0], at[1], 3);
    let count = |w: &World| triangles(w, at).len();
    let before = count(&w);
    w.set_block(at[0], bore.y + 5, at[1], block::AIR);
    let after = count(&w);
    assert!(after + 800 < before, "{before} {after}");
}

#[test]
fn the_ground_climbs_with_the_rails() {
    let mut w = land(42);
    let [hx, _, hz] = w.lines.home().unwrap();
    let leg = w.lines.leg(hx + 9, hz).unwrap();
    let mut steps = 0;
    for s in 1..leg.long() {
        let (a, b) = (leg.column(s - 1), leg.column(s));
        let top = |[x, z]: [i32; 2]| w.lines.bed(x, z).unwrap().top();
        let low = if top(a) < top(b) { a } else { b };
        if top(a) == top(b) || w.lines.way([a[0], 0, a[1]]) != 0 || w.lines.way([b[0], 0, b[1]]) != 0 {
            continue;
        }
        w.ensure_chunks_around(a[0], a[1], 1);
        let slope = relief::Slope::of(&w, low[0], low[1]).unwrap_or_else(|| panic!("a step at {low:?}"));
        let own = slope.cell as f32 + 1.0;
        assert_eq!(slope.corners.iter().filter(|c| **c == own + 1.0).count(), 2, "{low:?} {:?}", slope.corners);
        steps += 1;
        if steps == 12 {
            break;
        }
    }
    assert!(steps > 5, "{steps}");
}

/// From the rails somebody sees stone on both sides and above, up to the
/// very end of the tunnel.
#[test]
fn a_tunnel_is_closed_up_to_its_mouth() {
    let mut open = Vec::new();
    for mut w in [land(42), land(7), World::with_land(42, land::NEWEST), World::with_land(164, land::STORY)] {
        for (at, bore, out) in mouths(&w, 6) {
            w.ensure_chunks_around(at[0], at[1], 3);
            let shapes = triangles(&w, at);
            let side = [-out[1], out[0]];
            let ahead = |s: f32, far: f32| [at[0] as f32 + 0.5 + out[0] as f32 * far + side[0] as f32 * s, bore.y as f32 + 2.6, at[1] as f32 + 0.5 + out[1] as f32 * far + side[1] as f32 * s];
            for s in [-1.9, 1.9] {
                let (from, to) = (ahead(s * 0.5, -0.4), ahead(s, 0.55));
                let faces = |t: &[V3; 3]| dot(cross(sub(t[1], t[0]), sub(t[2], t[0])), sub(to, from)) < 0.0;
                if !shapes.iter().any(|t| faces(t) && hit(t, from, to)) {
                    open.push((at, out, 0.55, s, 1.6));
                }
            }
            for far in [0.35f32, 0.05, -0.45, -0.95, -1.45, -2.45, -3.45] {
                let p = |s: f32, up: f32| [at[0] as f32 + 0.5 + out[0] as f32 * far + side[0] as f32 * s, bore.y as f32 + 1.0 + up, at[1] as f32 + 0.5 + out[1] as f32 * far + side[1] as f32 * s];
                for (s, up) in [(2.8, 1.3), (-2.8, 1.3), (2.8, 2.2), (-2.8, 2.2), (1.7, 0.4), (-1.7, 0.4), (0.0, 5.4)] {
                    let (from, to) = (p(0.0, 1.9), p(s, up));
                    let faces = |t: &[V3; 3]| dot(cross(sub(t[1], t[0]), sub(t[2], t[0])), sub(to, from)) < 0.0;
                    if !shapes.iter().any(|t| faces(t) && hit(t, from, to)) {
                        open.push((at, out, far, s, up));
                    }
                }
            }
        }
    }
    assert!(open.is_empty(), "{} open: {:?}", open.len(), &open[..open.len().min(12)]);
}
