//! Small end-to-end rendering example for the optional driver interface.
use anyos_std::{fs, println, sys, Vec};
use libgpu::rays::{
    paths::{Accumulator, Ball, Material, Scene, Tracer},
    Path,
};

const W: u32 = 480;
const H: u32 = 320;
const N: usize = (W * H) as usize;

// Approximate a gamma of 2 for display, after averaging in linear light.
fn display_lut() -> [u32; 256] {
    let mut value = 0u32;
    core::array::from_fn(|i| {
        while value * (value + 1) < i as u32 * 255 {
            value += 1;
        }
        value
    })
}

pub fn save(path: &str) -> Result<(), &'static str> {
    if !path.ends_with(".bmp") || path.len() > 255 || fs::stat(path, &mut [0; 7]) == 0 {
        return Err("choose a new .bmp file");
    }
    let scene = Scene {
        origin: [0.; 3],
        sky: [0.24, 0.42, 0.74],
        objects: &[
            Ball {
                center: [-0.67, -0.17, 1.9],
                radius: 0.68,
                color: [0.99, 0.24, 0.085],
                material: Material::Diffuse,
            },
            Ball {
                center: [0.61, -0.25, 1.55],
                radius: 0.6,
                color: [0.93, 0.98, 1.],
                material: Material::Mirror,
            },
            Ball {
                center: [-0.38, 0.82, 1.52],
                radius: 0.30,
                color: [1., 0.87, 0.56],
                material: Material::Emitter,
            },
            Ball {
                center: [0., -8.86, 1.8],
                radius: 8.,
                color: [0.84, 0.89, 0.93],
                material: Material::Diffuse,
            },
        ],
    };
    let mut pixels = Vec::new();
    pixels.resize(N, 0);
    let mut sums = Vec::new();
    sums.resize(N, [0; 3]);
    let mut acc = Accumulator::new(&mut sums);
    let mut tracer = Tracer::new(W, H).ok_or("cannot initialize path tracer")?;
    let mut gpu = 0;
    let start = sys::uptime_ms();
    for index in 0..64 {
        let used = tracer
            .sample(&scene, index, &mut pixels)
            .ok_or("invalid scene")?;
        gpu += u32::from(used == Path::FragmentShader);
        if !acc.push(&pixels) {
            return Err("cannot accumulate sample");
        }
    }
    if !acc.resolve(&mut pixels) {
        return Err("cannot average image");
    }
    let elapsed = sys::uptime_ms().wrapping_sub(start);
    drop(tracer);
    let lut = display_lut();
    for pixel in &mut pixels {
        let [b, g, r, _] = pixel.to_le_bytes();
        *pixel = 0xff00_0000 | lut[r as usize] << 16 | lut[g as usize] << 8 | lut[b as usize];
    }
    let mut data = Vec::new();
    data.resize(54 + 4 * N, 0);
    let len = libimage_client::encode_bmp(&pixels, W, H, &mut data)
        .map_err(|_| "image encoding failed")?;
    fs::write_bytes(path, &data[..len]).map_err(|_| "image write failed")?;
    println!(
        "Path preview {}x{} samples={} shader={} elapsed_ms={} file={}",
        W,
        H,
        acc.samples(),
        gpu,
        elapsed,
        path
    );
    Ok(())
}
