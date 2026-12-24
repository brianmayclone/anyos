//! Draw the world of Forger on Linux with the code that runs on anyOS.
#![allow(dead_code, static_mut_refs)]
extern crate alloc;

#[path = "../../../apps/forger/src/block.rs"]
mod block;
#[path = "../../../apps/forger/src/mesh.rs"]
mod mesh;
#[path = "../../../apps/forger/src/noise.rs"]
mod noise;
#[path = "../../../apps/forger/src/render.rs"]
mod render;
#[path = "../../../apps/forger/src/render/surface.rs"]
mod surface;
#[path = "../../../apps/forger/src/textures.rs"]
mod textures;
#[path = "../../../apps/forger/src/world.rs"]
mod world;

use libgl_client as gl;
use std::time::Instant;

struct Options {
    out: String,
    seed: u32,
    size: (u32, u32),
    eye: Option<[f32; 3]>,
    yaw: f32,
    pitch: f32,
    distance: f32,
    shadows: bool,
    reflections: bool,
    frames: u32,
    /// Position in the day, 0 is sunrise and 0.25 noon.
    day: f32,
}

fn numbers(text: &str) -> Vec<f32> {
    text.split(',').map(|n| n.parse().expect("number")).collect()
}

fn options() -> Options {
    let mut o = Options {
        out: "forger.png".into(),
        seed: 164,
        size: (800, 600),
        eye: None,
        yaw: 0.0,
        pitch: 0.12,
        distance: 54.0,
        shadows: true,
        reflections: true,
        frames: 0,
        day: 0.14,
    };
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        let mut value = || args.next().expect("value");
        match arg.as_str() {
            "--out" => o.out = value(),
            "--seed" => o.seed = value().parse().unwrap(),
            "--size" => {
                let n = numbers(&value());
                o.size = (n[0] as u32, n[1] as u32);
            }
            "--eye" => o.eye = Some(numbers(&value()).try_into().unwrap()),
            "--yaw" => o.yaw = value().parse().unwrap(),
            "--pitch" => o.pitch = value().parse().unwrap(),
            "--distance" => o.distance = value().parse().unwrap(),
            "--no-shadows" => o.shadows = false,
            "--no-reflections" => o.reflections = false,
            "--day" => o.day = value().parse().unwrap(),
            "--frames" => o.frames = value().parse().unwrap(),
            other => panic!("unknown option {other}"),
        }
    }
    o
}

fn main() {
    let o = options();
    let (w, h) = o.size;
    assert!(gl::init(), "libgl.so not found, use build.sh");
    gl::gl_init(w, h);
    gl::enable(gl::GL_DEPTH_TEST);
    gl::enable(gl::GL_CULL_FACE);
    gl::cull_face(gl::GL_BACK);

    let mut world = world::World::new(o.seed);
    world.ensure_chunks_around(0, 0, 2);
    let eye = o.eye.unwrap_or_else(|| {
        let (x, y, z) = world.spawn();
        [x, y + 1.62, z]
    });
    let radius = (o.distance / 16.0) as i32 + 1;
    let t = Instant::now();
    world.ensure_chunks_around(eye[0].floor() as i32, eye[2].floor() as i32, radius);
    let generated = t.elapsed();

    let mut renderer = render::Renderer::init();
    let t = Instant::now();
    let keys: Vec<_> = world.chunks.keys().copied().collect();
    let mut vertices = 0;
    for &(cx, cz) in &keys {
        let mesh = mesh::build_chunk_mesh(&world, cx, cz);
        vertices += mesh.vertex_count;
        renderer.upload_chunk(cx, cz, mesh);
    }
    eprintln!(
        "chunks={} generate={:.2?} mesh={:.2?} vertices={vertices} eye={eye:?}",
        keys.len(),
        generated,
        t.elapsed()
    );
    renderer.set_view_quality(o.distance);
    renderer.set_shadow_quality(0.72, 1.5);
    renderer.set_reflections(o.reflections);
    renderer.yaw = o.yaw;
    renderer.pitch = o.pitch;

    // Undo the offset that day_phase adds for new sessions.
    let mut now = (((o.day + 0.875) % 1.0) * 600_000.0) as u32;
    let mut draw = || {
        renderer.render(eye[0], eye[1], eye[2], w, h, o.shadows, now);
        now += 33;
        gl::swap_buffers()
    };
    let mut frame = draw();
    let mut times: Vec<f32> = (0..o.frames)
        .map(|_| {
            let t = Instant::now();
            frame = draw();
            t.elapsed().as_secs_f32() * 1000.0
        })
        .collect();
    if !times.is_empty() {
        times.sort_by(f32::total_cmp);
        let median = times[times.len() / 2];
        eprintln!(
            "cpu backend {w}x{h}: median {median:.2} ms = {:.1} fps, worst {:.2} ms, frames {}",
            1000.0 / median,
            times.last().unwrap(),
            times.len()
        );
    }

    let pixels = unsafe { std::slice::from_raw_parts(frame, (w * h) as usize) };
    let rgb: Vec<u8> = pixels
        .iter()
        .flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8])
        .collect();
    let file = std::fs::File::create(&o.out).expect("output file");
    let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), w, h);
    encoder.set_color(png::ColorType::Rgb);
    encoder.write_header().unwrap().write_image_data(&rgb).unwrap();
}
