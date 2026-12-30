//! A material under a low sun, as picture: `cargo run --example tile ID FILE.ppm`.
use forger_check::textures::{layer, slot};
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let id = a[1].parse().unwrap();
    let n = 512;
    let [color, slope] = layer(slot(id), n);
    let mut out = format!("P6 {} {n} 255\n", n * 2).into_bytes();
    for y in 0..n {
        for sun in [[0.8f32, 0.1, 0.35], [0.3, 0.3, 0.9]] {
            for x in 0..n {
                let i = (y * n + x) * 4;
                let s = |k: usize| (slope[i + k] as f32 / 127.5 - 1.0) * if k < 2 { 1.5 } else { 1.0 };
                let (a, b, c) = (s(0), s(1), s(2));
                let l = ((a * sun[0] + b * sun[1] + c * sun[2]) / (a * a + b * b + c * c).sqrt()).max(0.0) * 1.1 + 0.25;
                out.extend([0, 1, 2].map(|k| (color[i + k] as f32 * l).min(255.0) as u8));
            }
        }
    }
    std::fs::write(&a[2], out).unwrap();
}
