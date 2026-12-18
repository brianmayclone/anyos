//! CPU fallback for Glassy. The centre is a single
//! linear pass. Only the curved rim needs coordinate transforms.
#[inline]
fn mix(a: u32, b: u32, t: u32) -> u32 {
    let pair = |x: u32, y: u32| (((x & 0xff00ff) * (256 - t) + (y & 0xff00ff) * t) >> 8) & 0xff00ff;
    0xff000000 | pair(a, b) | ((pair(a >> 8, b >> 8) & 255) << 8)
}

#[inline]
fn sample(scene: &[u32], w: usize, h: usize, x: f32, y: f32) -> u32 {
    let u = (x.clamp(0., (w - 1) as f32) * 256.) as usize;
    let v = (y.clamp(0., (h - 1) as f32) * 256.) as usize;
    let a = (v >> 8) * w;
    let b = (a + w).min((h - 1) * w);
    let col = u >> 8;
    let next = (col + 1).min(w - 1);
    let row = |i: usize| mix(scene[i + col], scene[i + next], (u & 255) as u32);
    mix(row(a), row(b), (v & 255) as u32)
}

// The normalized profile is independent of panel size. Build 129 entries
// per draw instead of taking four square roots per rim pixel.
fn profile(s: f32) -> (f32, f32, f32) {
    // All radicands are in [0,2]. Avoid a floating-point runtime dependency.
    let sqrt = |v: f32| ((v * 268435456.) as u32).isqrt() as f32 / 16384.;
    let z = sqrt(sqrt((1. - s * s * s * s).max(0.000001)));
    let (a, b) = (s * s * s, z * z * z);
    let inv = 1. / sqrt(a * a + b * b);
    let si = (a * inv).min(1.);
    let ci = (b * inv).min(1.);
    let st = si / 1.49;
    let ct = sqrt(1. - st * st);
    let shift = (si * ct - ci * st) / (ci * ct + si * st);
    let g = 1. - ci;
    (si, shift, 0.04 + 0.96 * g * g * g * g * g)
}

pub(crate) fn render(scene: &[u32], pixels: &mut [u32], params: &[f32; 12]) {
    let [width, height, r, dark, px, py, strength, motion, blur, ..] = *params;
    let (w, h) = (width as usize, height as usize);
    let tint = if dark > 0.5 { 0xff0a0d14 } else { 0xfff7faff };
    let optics: [_; 129] = core::array::from_fn(|i| profile(i as f32 / 128.));
    for y in 0..h {
        let v = y as f32 + 0.5;
        let dy = v - height * 0.5;
        let cy = (dy.abs() - height * 0.5 + r).max(0.);
        for x in 0..w {
            let i = y * w + x;
            let u = x as f32 + 0.5;
            let dx = u - width * 0.5;
            let cx = (dx.abs() - width * 0.5 + r).max(0.);
            let soft = pixels[i];
            let luma = ((soft >> 16 & 255) * 54 + (soft >> 8 & 255) * 183 + (soft & 255) * 19) >> 8;
            let contrast = if dark > 0.5 { luma } else { 255 - luma };
            let shade = contrast.saturating_sub(146) * 55 / 100;
            if cx == 0. && cy == 0. {
                pixels[i] = mix(mix(scene[i], soft, (blur * 256.) as u32), tint, shade);
                continue;
            }

            // Components in half pixels make the squared rim distance
            // exact. Only corner pixels need a square root.
            let radial = if cx == 0. || cy == 0. {
                cx + cy
            } else {
                (((cx * cx + cy * cy) * 65536.) as u64).isqrt() as f32 / 256.
            };
            let depth = (r - radial).max(0.);
            let nx = cx.copysign(dx) / radial;
            let ny = cy.copysign(dy) / radial;
            let (si, shift, fresnel) = optics[((1. - depth / r) * 128. + 0.5) as usize];
            let bend = si * si * strength;
            let distance = shift * r * (1.34 + 0.24 * motion) * strength;
            let ray = |d: f32| sample(scene, w, h, x as f32 - nx * d, y as f32 - ny * d);
            let green = ray(distance);
            let sharp = if distance < 0.5 {
                green
            } else {
                (ray(distance * 0.974) & 0xff0000)
                    | (green & 0xff00)
                    | (ray(distance * 1.026) & 255)
            };
            let color = mix(sharp, soft, (blur * (1. - bend) * 256.) as u32);
            let base = mix(color, tint, (shade as f32 * (1. - bend)) as u32);

            let ax = px - u;
            let ay = py - v;
            let projection = nx * ax + ny * ay;
            let spec = projection * projection / (ax * ax + ay * ay + 900.);
            let key = if projection > 0. { 1. } else { 0.36 };
            let rim = (1. - depth / 2.6).max(0.);
            let intensity =
                ((sharp >> 16 & 255) * 54 + (sharp >> 8 & 255) * 183 + (sharp & 255) * 19) as f32
                    / 65536.;
            let glow = (intensity * 0.11 + (luma as f32 / 256. - intensity).max(0.) * 0.19)
                * 4.
                * si
                * (1. - si);
            let shine = ((0.16 + 0.84 * spec * spec * key) * (rim + fresnel * si + 0.30 * bend)
                + glow)
                * strength;
            let base = mix(base, 0xff000000, (bend * 36.) as u32);
            pixels[i] = mix(base, 0xffffffff, (shine * 256.).min(256.) as u32);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn lens_bends_toward_the_interior_and_splits_light_only_at_the_rim() {
        let (_, mut last, _) = profile(0.);
        assert_eq!(last, 0.);
        for i in 1..=128 {
            let (_, offset, _) = profile(i as f32 / 128.);
            assert!(offset >= last && offset <= 1.11);
            last = offset;
        }
        let scene: Vec<_> = (0..128 * 64)
            .map(|i| if i % 4 < 2 { 0xff111111 } else { 0xffeeeeee })
            .collect();
        let mut out = scene.clone();
        render(
            &scene,
            &mut out,
            &[128., 64., 20., 1., 0., 0., 1., 0., 0., 0., 0., 0.],
        );
        let chroma = |c: u32| (c & 255).abs_diff(c >> 16 & 255);
        assert!(out[32 * 128..32 * 128 + 20].iter().any(|&p| chroma(p) > 5));
        assert!(chroma(out[32 * 128 + 64]) < 4);
    }

    #[test]
    fn zero_blur_keeps_lens_and_pointer_reflection() {
        let scene: Vec<u32> = (0..128 * 64)
            .map(|i| 0xff000000 | (i % 128) * 0x10101)
            .collect();
        let draw = |pointer, blur| {
            let mut out = vec![0xffdddddd; scene.len()];
            render(
                &scene,
                &mut out,
                &[128., 64., 20., 1., pointer, -50., 1., 0., blur, 0., 0., 0.],
            );
            out
        };
        let clear = draw(0., 0.);
        let shifted = draw(128., 0.);
        let frosted = draw(0., 0.6);
        let center = 32 * 128 + 64;
        assert!(clear[center] & 255 < 64);
        assert!(frosted[center] & 255 > 110);
        assert_ne!(clear[32], shifted[32]);
        assert_eq!(clear[center], shifted[center]);
        assert!((clear[32 * 128 + 3] & 255) > 10);
    }

    #[test]
    fn narrow_surfaces_clamp_sampling() {
        for (w, h) in [(4, 4), (5, 30), (30, 5), (100, 100)] {
            let scene = vec![0xff808080; w * h];
            let mut out = scene.clone();
            render(
                &scene,
                &mut out,
                &[
                    w as f32,
                    h as f32,
                    (w.min(h) / 2) as f32,
                    0.,
                    0.,
                    0.,
                    1.,
                    1.,
                    0.2,
                    0.,
                    0.,
                    0.,
                ],
            );
            assert!(out.iter().all(|px| px >> 24 == 255));
        }
    }
}
