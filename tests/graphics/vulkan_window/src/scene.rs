//! 400 cubes in a field, seen from above, turning.
use anyos_std::Vec;
use libgl_client as math;

pub const VERTEX_FLOATS: usize = 6;
/// Vertices of the cubes. The buffer may hold more, which only costs the way there.
pub const DRAWN: usize = 400 * 36;
pub type Matrix = [f32; 16];

/// Place and normal of each corner, counterclockwise from outside.
pub fn vertices() -> Vec<f32> {
    let mut all = Vec::new();
    for cube in 0..400 {
        let (x, z) = ((cube % 20) as f32 * 2.0 - 19.0, (cube / 20) as f32 * 2.0 - 19.0);
        let height = 0.5 + ((cube * 37) % 11) as f32 * 0.25;
        for axis in 0..3 {
            for side in [-1.0f32, 1.0] {
                let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
                let corners = [[-1.0, -1.0], [1.0, -1.0], [1.0, 1.0], [-1.0, -1.0], [1.0, 1.0], [-1.0, 1.0f32]];
                for [a, b] in corners {
                    let mut p = [0.0f32; 3];
                    p[axis] = side;
                    p[u] = a * side;
                    p[v] = b;
                    let mut n = [0.0f32; 3];
                    n[axis] = side;
                    all.extend([x + p[0] * 0.6, (p[1] + 1.0) * height, z + p[2] * 0.6]);
                    all.extend(n);
                }
            }
        }
    }
    all
}

/// Every second picture stands a bit higher.
pub fn step(vertices: &mut [f32], picture: u32) {
    let by = if picture % 2 == 0 { -0.5 } else { 0.5 };
    for vertex in vertices[..DRAWN * VERTEX_FLOATS].chunks_exact_mut(VERTEX_FLOATS) {
        vertex[1] += by;
    }
}

fn times(a: &Matrix, b: &Matrix) -> Matrix {
    core::array::from_fn(|i| (0..4).map(|k| a[k * 4 + i % 4] * b[i / 4 * 4 + k]).sum())
}

/// From the field to the picture, as OpenGL wants it.
pub fn view(picture: u32, (w, h): (u32, u32)) -> Matrix {
    let angle = picture as f32 * 0.01;
    let (s, c) = (math::sin(angle), math::cos(angle));
    let turn = [c, 0., -s, 0., 0., 1., 0., 0., s, 0., c, 0., 0., 0., 0., 1.];
    let (s, c) = (math::sin(0.6), math::cos(0.6));
    let tilt = [1., 0., 0., 0., 0., c, s, 0., 0., -s, c, 0., 0., -1., -34., 1.];
    let (near, far, zoom) = (1.0f32, 100.0f32, 1.8f32);
    let lens = [zoom * h as f32 / w as f32, 0., 0., 0., 0., zoom, 0., 0., 0., 0., -(far + near) / (far - near), -1., 0., 0., -2. * far * near / (far - near), 0.];
    times(&lens, &times(&tilt, &turn))
}
