//! CPU specialization of the shared normal-mapped terrain fragment program.
//! The linker selects it only for this exact source and interpolator layout.
//! Both single-thread and tiled workers use this function. Texture names
//! are captured at submission and looked up once per triangle.
/// Tiles beside and below each other, as in the program.
const GRID: [f32; 2] = [16.0, 8.0];
pub const SOURCE: &str = include_str!("terrain.glsl");

#[derive(Clone, Copy)]
pub struct Terrain {
    pub textures: [u32; 4],
    pub fog: [f32; 3],
    pub start: f32,
    pub inv_range: f32,
    pub strength: f32,
    pub texel: [f32; 2],
}

type Varyings = [[f32; 4]; 8];

#[inline(always)]
fn fract(x: f32) -> f32 {
    let f = x - x as i32 as f32;
    if f < 0.0 {
        f + 1.0
    } else {
        f
    }
}

impl Terrain {
    /// Barycentric weights already include the perspective correction.
    #[inline(always)]
    pub fn shade(
        &self,
        v: [&Varyings; 3],
        w: [f32; 3],
        sample: impl Fn(usize, f32, f32) -> [f32; 4],
    ) -> u32 {
        let at = |i: usize, j: usize| v[0][i][j] * w[0] + v[1][i][j] * w[1] + v[2][i][j] * w[2];
        let [u, v] = if v[0][0][0] < 0.0 {
            [-at(0, 0), at(0, 1)]
        } else {
            // A whole greedy quad shares the atlas tile, even after clipping.
            [0, 1].map(|i| {
                ((v[0][0][i] * GRID[i]) as u32 as f32 + fract(at(5, i)) * 0.984375 + 0.0078125) / GRID[i]
            })
        };
        let color = sample(0, u, v);
        let normal = sample(1, u, v);
        let distance = at(2, 0);
        let close = (1.25 - distance * 0.065).clamp(0.0, 1.0);
        let diffuse = at(5, 2);
        let relief = if close > 0.0 {
            let dot = (normal[0] * 2.0 - 1.0) * at(6, 0)
                + (normal[1] * 2.0 - 1.0) * at(6, 1)
                + (normal[2] * 2.0 - 1.0) * at(6, 2);
            dot.max(0.0) - diffuse
        } else {
            0.0
        };
        let patch = if normal[3] > 0.0 {
            (sample(2, fract(at(7, 0)), fract(at(7, 1)))[0] - 0.43) * normal[3]
        } else {
            0.0
        };
        let mut visibility = 1.0;
        if self.strength > 0.001 && diffuse > 0.0 {
            let sw = at(3, 3).max(0.0001);
            let x = at(3, 0) / sw * 0.5 + 0.5;
            let y = 0.5 - at(3, 1) / sw * 0.5;
            let z = at(3, 2) / sw * 0.5 + 0.5;
            if [x, y, z].into_iter().all(|c| (0.0..=1.0).contains(&c)) {
                let [dx, dy] = self.texel;
                let compare = z - dx * 1.3 / diffuse.max(0.24);
                let tap = |x, y| {
                    if compare <= sample(3, x, y)[0] {
                        1.0
                    } else {
                        0.0
                    }
                };
                let lit = 0.36 * tap(x, y)
                    + 0.16 * (tap(x - dx, y) + tap(x + dx, y) + tap(x, y - dy) + tap(x, y + dy));
                visibility -=
                    self.strength * (1.0 - at(4, 0) * 0.55) * diffuse * 0.69 * (1.0 - lit);
            }
        }
        let base = at(1, 0) * visibility;
        let tint = (base - 0.18).clamp(0.0, 1.0);
        let light = base * (1.0 + relief * close * 0.56 * visibility);
        let t = ((distance - self.start) * self.inv_range).clamp(0.0, 1.0);
        let fog = t * t * (3.0 - 2.0 * t);
        let soften = (color[3] - 0.502) * normal[3] * (1.0 - close);
        let channel = |i: usize, cold: f32, warm: f32, hue: f32| {
            let c =
                (color[i] + soften) * (cold + tint * (warm - cold)) * light * (1.0 + hue * patch);
            ((c + (self.fog[i] - c) * fog).clamp(0.0, 1.0) * 255.0 + 0.5) as u32
        };
        0xff000000
            | channel(0, 0.82, 1.05, 0.70) << 16
            | channel(1, 0.90, 1.01, 0.32) << 8
            | channel(2, 1.05, 0.92, -0.22)
    }
}
