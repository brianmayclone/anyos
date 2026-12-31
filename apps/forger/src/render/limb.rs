//! Hand, wrist and forearm in one piece, shaped once from round bones that
//! flow into each other. A right hand: fingers to -z, back of the hand to y,
//! thumb at -x, wrist in the origin, forearm to z. In block sizes, which are
//! metres here. The left one is its mirror picture.

use alloc::vec::Vec;

use crate::math::*;

/// Middle of a held handle below the palm. It runs slightly askew, as in
/// every fist: nearer to the heel of the hand at the little finger.
pub const HOLD: V3 = [0.0, -0.031, -0.078];
/// How askew: sine and cosine.
const SKEW: [f32; 2] = [0.196, 0.9806];
/// How far a wrist bends, as a tangent.
const BEND: f32 = 0.72;
/// Size of the cells the skin is searched in, and those of the sleeve: with a
/// 3D card, and coarser without one.
const GRAIN: [[f32; 2]; 2] = [[0.0058, 0.0078], [0.0069, 0.0125]];

/// Place, direction and light of a corner, three to a triangle.
pub type Corner = (V3, V3, f32);

/// A bone with a round end at each side.
struct Bone {
    a: V3,
    b: V3,
    r: [f32; 2],
    /// Height against width.
    flat: f32,
}

impl Bone {
    fn far(&self, p: V3) -> f32 {
        let (along, to) = (sub(self.b, self.a), sub(p, self.a));
        let t = (dot(to, along) / dot(along, along)).clamp(0.0, 1.0);
        let mut d = sub(to, scale(along, t));
        d[1] /= self.flat;
        (length(d) - self.r[0] - (self.r[1] - self.r[0]) * t) * self.flat.min(1.0)
    }
}

/// The nearer one, flowing into each other within `k`.
fn join(a: f32, b: f32, k: f32) -> f32 {
    let h = (k - (a - b).abs()).max(0.0) / k;
    a.min(b) - h * h * k * 0.25
}

fn soft(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Everything below the skin.
struct Hand {
    palm: Vec<Bone>,
    fingers: Vec<Vec<Bone>>,
    thumb: Vec<Bone>,
    arm: Vec<Bone>,
}

/// Knuckles from the first finger to the little one, and the thickness and
/// the length of each finger.
const KNUCKLES: [(V3, f32, f32); 4] = [
    ([-0.0335, 0.0035, -0.09], 0.0108, 0.072),
    ([-0.0112, 0.0065, -0.094], 0.0112, 0.08),
    ([0.0115, 0.0045, -0.088], 0.0107, 0.074),
    ([0.0325, -0.001, -0.079], 0.0095, 0.058),
];

fn chain(points: &[V3], r: &[f32]) -> Vec<Bone> {
    points.windows(2).zip(r.windows(2)).map(|(p, r)| Bone { a: p[0], b: p[1], r: [r[0], r[1]], flat: 1.0 }).collect()
}

impl Hand {
    /// A fist around a handle, or an open hand that is ready to scoop.
    fn new(closed: bool) -> Hand {
        let bone = |a: V3, b: V3, r: [f32; 2], flat: f32| Bone { a, b, r, flat };
        let mut palm: Vec<Bone> = KNUCKLES.iter().map(|&(k, r, _)| bone([k[0] * 0.55, 0.0, -0.012], k, [0.0155, r * 1.16], 1.0)).collect();
        // The balls of the thumb and of the little finger.
        palm.push(bone([-0.017, -0.009, -0.02], [-0.034, -0.014, -0.05], [0.0165, 0.0135], 1.0));
        palm.push(bone([0.02, -0.008, -0.016], [0.031, -0.008, -0.056], [0.0155, 0.0125], 1.0));
        let fingers = KNUCKLES.iter().map(|&(k, r, long)| {
            let points = if closed {
                // Around the handle, on circles.
                let middle = [k[0], HOLD[1], HOLD[2] + k[0] * SKEW[0] / SKEW[1]];
                let around = |angle: f32, far: f32| {
                    let (s, c) = sin_cos(angle);
                    add(middle, [0.0, c * far, -s * far])
                };
                [k, around(1.42, 0.0345 + r * 0.1), around(2.72, 0.034), around(3.72, 0.0295), around(3.95, 0.029)]
            } else {
                let mut at = k;
                let mut points = [k; 5];
                for (n, (part, bend)) in [(0.47f32, 0.3f32), (0.3, 0.78), (0.18, 1.12), (0.05, 1.2)].into_iter().enumerate() {
                    let (s, c) = sin_cos(bend + (n > 0) as u8 as f32 * k[0] * 2.0);
                    // Fingers lie side by side at their tips.
                    at = add(at, scale([-k[0] * 0.13, -s, -c], long * part * 1.12));
                    points[n + 1] = at;
                }
                points
            };
            chain(&points, &[r * 1.08, r * 1.06, r * 0.97, r * 0.86, r * 0.74])
        }).collect();
        let thumb = if closed {
            chain(&[[-0.02, -0.006, -0.02], [-0.042, -0.02, -0.046], [-0.0475, -0.053, -0.063], [-0.036, -0.075, -0.082], [-0.031, -0.078, -0.087]], &[0.0165, 0.0138, 0.0122, 0.0112, 0.0092])
        } else {
            chain(&[[-0.02, -0.006, -0.02], [-0.046, -0.014, -0.05], [-0.054, -0.021, -0.083], [-0.051, -0.029, -0.108], [-0.049, -0.032, -0.114]], &[0.0165, 0.0142, 0.0122, 0.011, 0.0088])
        };
        // The wrist is flat, then come the muscles, more on the thumb's side.
        let arm = alloc::vec![
            bone([0.0, 0.0, -0.01], [0.0, 0.0, 0.05], [0.0285, 0.0285], 0.76),
            bone([0.0, 0.0, 0.05], [0.002, -0.002, 0.2], [0.0285, 0.046], 0.84),
            bone([0.002, -0.002, 0.2], [0.004, -0.002, 0.3], [0.046, 0.05], 0.92),
            bone([-0.012, 0.004, 0.09], [-0.017, 0.006, 0.24], [0.02, 0.035], 1.0),
        ];
        Hand { palm, fingers, thumb, arm }
    }

    /// How far a place is from the skin.
    fn far(&self, p: V3) -> f32 {
        let all = |bones: &[Bone], k: f32| bones.iter().map(|b| b.far(p)).fold(1.0, |a, b| join(a, b, k));
        let hand = join(all(&self.palm, 0.012), all(&self.arm, 0.03), 0.024);
        // Between two fingers stays a furrow.
        let fingers = self.fingers.iter().map(|f| all(f, 0.0012)).fold(1.0, |a, b| join(a, b, 0.0022));
        let whole = join(hand, fingers, 0.009);
        // The thumb lies on the fingers but grows out of the palm.
        let thumb = all(&self.thumb, 0.002);
        join(whole, thumb, 0.0022 + 0.014 * soft((p[2] + 0.062) / 0.03))
    }
}

/// A rolled up sleeve with folds, open where the arm comes out.
fn sleeve(p: V3) -> f32 {
    let z = p[2];
    let t = ((z - 0.1) / 0.2).clamp(0.0, 1.0);
    let q = [p[0] + 0.004 * t, (p[1] + 0.001) / 0.9];
    let r = sqrt(q[0] * q[0] + q[1] * q[1]);
    // Folds run around the arm, not quite straight, and fade in the cuff.
    let fold = sin_cos(z * 118.0 + q[0] * 34.0 - q[1] * 21.0).0 * 0.6 + sin_cos(z * 71.0 - q[0] * 47.0).0 * 0.4;
    let cuff = 1.0 - soft((z - 0.128) / 0.004);
    let wide = 0.0435 + 0.02 * t + 0.0024 * fold * (1.0 - cuff) + 0.0042 * cuff;
    let body = (r - wide) * 0.8;
    // Rounded towards the hand.
    let end = 0.1 - z;
    let k = 0.007;
    let (a, b) = ((body + k).max(0.0), (end + k).max(0.0));
    sqrt(a * a + b * b) - k + (body + k).max(end + k).min(0.0)
}

/// The skin of a shape between two corners of a box, in cells of `grain`.
fn surface(far: impl Fn(V3) -> f32, low: V3, high: V3, grain: f32) -> Vec<Corner> {
    let n = [0, 1, 2].map(|k| ((high[k] - low[k]) / grain) as usize + 1);
    let place = |x: usize, y: usize, z: usize| [low[0] + x as f32 * grain, low[1] + y as f32 * grain, low[2] + z as f32 * grain];
    let index = |x: usize, y: usize, z: usize| (z * n[1] + y) * n[0] + x;
    let mut field = alloc::vec![1.0f32; n[0] * n[1] * n[2]];
    // Most of the box is far from the skin, that is seen from a few places.
    const STEP: usize = 4;
    for z in (0..n[2]).step_by(STEP) {
        for y in (0..n[1]).step_by(STEP) {
            for x in (0..n[0]).step_by(STEP) {
                let middle = far(add(place(x, y, z), [grain * 1.5; 3]));
                let near = middle.abs() < grain * 6.0;
                for (i, j, k) in (0..STEP).flat_map(|k| (0..STEP).flat_map(move |j| (0..STEP).map(move |i| (x + i, y + j, z + k)))) {
                    if i < n[0] && j < n[1] && k < n[2] {
                        field[index(i, j, k)] = if near { far(place(i, j, k)) } else { middle };
                    }
                }
            }
        }
    }
    let slope = |p: V3| {
        let e = 0.0012;
        normalize([0, 1, 2].map(|k| {
            let mut d = [0.0; 3];
            d[k] = e;
            far(add(p, d)) - far(sub(p, d))
        }))
    };
    // One corner in every cell that the skin runs through.
    let mut corners: Vec<Corner> = Vec::new();
    let mut of = alloc::vec![u32::MAX; field.len()];
    for z in 0..n[2] - 1 {
        for y in 0..n[1] - 1 {
            for x in 0..n[0] - 1 {
                let at = |i: usize| field[index(x + (i & 1), y + (i >> 1 & 1), z + (i >> 2))];
                let (mut sum, mut count) = ([0.0f32; 3], 0.0);
                for (a, b) in [(0, 1), (2, 3), (4, 5), (6, 7), (0, 2), (1, 3), (4, 6), (5, 7), (0, 4), (1, 5), (2, 6), (3, 7)] {
                    let (u, v) = (at(a), at(b));
                    if (u < 0.0) != (v < 0.0) {
                        let t = u / (u - v);
                        let end = |i: usize| [(i & 1) as f32, (i >> 1 & 1) as f32, (i >> 2) as f32];
                        sum = add(sum, add(end(a), scale(sub(end(b), end(a)), t)));
                        count += 1.0;
                    }
                }
                if count > 0.0 {
                    let mut p = add(place(x, y, z), scale(sum, grain / count));
                    let mut out = slope(p);
                    p = sub(p, scale(out, far(p).clamp(-grain * 0.5, grain * 0.5)));
                    out = slope(p);
                    // Between the fingers and below the cuff it is darker.
                    let open = (far(add(p, scale(out, 0.011))) / 0.011).clamp(0.0, 1.0);
                    of[index(x, y, z)] = corners.len() as u32;
                    corners.push((p, out, 0.32 + 0.4 * open));
                }
            }
        }
    }
    // Four cells around every edge that goes through the skin.
    let mut faces = Vec::new();
    for z in 1..n[2] - 1 {
        for y in 1..n[1] - 1 {
            for x in 1..n[0] - 1 {
                let here = field[index(x, y, z)] < 0.0;
                let around = [
                    (field[index(x + 1, y, z)], [(x, y - 1, z - 1), (x, y, z - 1), (x, y, z), (x, y - 1, z)]),
                    (field[index(x, y + 1, z)], [(x - 1, y, z - 1), (x - 1, y, z), (x, y, z), (x, y, z - 1)]),
                    (field[index(x, y, z + 1)], [(x - 1, y - 1, z), (x, y - 1, z), (x, y, z), (x - 1, y, z)]),
                ];
                for (there, cells) in around {
                    if here == (there < 0.0) {
                        continue;
                    }
                    let c = cells.map(|(i, j, k)| of[index(i, j, k)]);
                    if c.contains(&u32::MAX) {
                        continue;
                    }
                    let [a, b, d, e] = c.map(|i| corners[i as usize]);
                    faces.extend(if here { [a, b, d, a, d, e] } else { [a, d, b, a, e, d] });
                }
            }
        }
    }
    faces
}

/// Skin and sleeve of one kind of hand.
pub struct Limb {
    pub skin: Vec<Corner>,
    pub sleeve: Vec<Corner>,
}

impl Limb {
    pub fn new(closed: bool, card: bool) -> Limb {
        let [skin, cloth] = GRAIN[!card as usize];
        let hand = Hand::new(closed);
        Limb {
            // It goes on a little below the cuff.
            skin: surface(|p| hand.far(p), [-0.075, -0.1, -0.185], [0.066, 0.055, 0.145], skin),
            sleeve: surface(sleeve, [-0.08, -0.076, 0.08], [0.08, 0.076, 0.42], cloth),
        }
    }
}

/// Where a hand is, and where its forearm goes to.
pub struct Reach {
    pub wrist: V3,
    pub turn: Turn,
    /// 1 for the right hand, -1 for the left one.
    pub side: f32,
    /// Direction of the forearm as seen by the hand.
    arm: Turn,
}

impl Reach {
    /// A hand somewhere, with its elbow as near to `elbow` as the wrist lets.
    pub fn new(wrist: V3, turn: Turn, side: f32, elbow: V3) -> Reach {
        let to = sub(elbow, wrist);
        let [x, y, z] = turn.0.map(|axis| dot(to, axis));
        // Never folded back, and not further than a wrist goes.
        let ahead = z.max(length(to) * 0.2);
        let (a, b) = (x / ahead, y / ahead);
        let k = (BEND / length([a, b, 0.0]).max(0.0001)).min(1.0);
        let z = normalize([a * k, b * k, 1.0]);
        let x = normalize(cross([0.0, 1.0, 0.0], z));
        Reach { wrist, turn, side, arm: Turn([x, cross(z, x), z]) }
    }

    /// A fist on a handle at `at`, whose head is in the direction `head`. The
    /// hand goes around the handle until the arm comes from the elbow.
    pub fn hold(at: V3, head: V3, side: f32, elbow: V3) -> Reach {
        let to = sub(elbow, at);
        let away = normalize(sub(to, scale(head, dot(to, head))));
        let y = scale(cross(head, away), side);
        let [s, c] = SKEW;
        let x = scale(add(scale(head, c), scale(away, s)), -side);
        let z = sub(scale(away, c), scale(head, s));
        let turn = Turn([x, y, z]);
        let hold = [HOLD[0] * side, HOLD[1], HOLD[2]];
        Reach::new(sub(at, turn.apply(hold)), turn, side, elbow)
    }

    /// A corner of the limb with this hand. The skin of the wrist stretches.
    pub fn place(&self, p: V3, out: V3) -> (V3, V3) {
        let (p, out) = ([p[0] * self.side, p[1], p[2]], [out[0] * self.side, out[1], out[2]]);
        let k = soft((p[2] + 0.028) / 0.06);
        let bent = |v: V3| if k > 0.0 { add(scale(v, 1.0 - k), scale(self.arm.apply(v), k)) } else { v };
        (add(self.wrist, self.turn.apply(bent(p))), normalize(self.turn.apply(bent(out))))
    }

    /// How far the wrist is bent, as a cosine.
    pub fn straight(&self) -> f32 {
        self.arm.0[2][2]
    }
}

/// Both arms on a tool whose handle begins at `end` and goes on to `head`.
pub fn holding(end: V3, head: V3, long: f32, away: V3) -> [Reach; 2] {
    [(1.0, 0.31, [0.5, -0.75, 0.25]), (-1.0, 0.05, [-0.1, -0.85, 0.25])].map(|(side, part, elbow)| Reach::hold(add(end, scale(head, long * part)), head, side, add(elbow, away)))
}

/// Both arms with open hands at their wrists.
pub fn scooping(hands: [(V3, Turn); 2], away: V3) -> [Reach; 2] {
    let [right, left] = hands;
    [(1.0, right), (-1.0, left)].map(|(side, (wrist, turn))| Reach::new(wrist, turn, side, add([0.36 * side, -0.8, -0.2], away)))
}
