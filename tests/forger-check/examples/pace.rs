//! How long land and its picture take: `cargo run --release --example pace`.
use forger_check::{mesh, world::World};
use std::time::Instant;

fn main() {
    // A field, a forest, mountains, and the line with its bridges.
    for (name, x, z) in [("start", 117, -287), ("lake", 1184, -421), ("mountains", -1941, -836), ("bridge", 1220, -272)] {
        let mut world = World::with_land(815310592, forger_check::land::NEWEST);
        let (cx, cz) = (x >> 4, z >> 4);
        let began = Instant::now();
        for (a, b) in (-7..=7).flat_map(|a| (-7..=7).map(move |b| (a, b))) {
            world.generate_chunk(cx + a, cz + b);
        }
        let land = began.elapsed().as_secs_f32() * 1000.0 / 225.0;
        let mut best = f32::MAX;
        for _ in 0..3 {
            let began = Instant::now();
            for (a, b) in (-6..=6).flat_map(|a| (-6..=6).map(move |b| (a, b))) {
                std::hint::black_box(mesh::build_chunk_mesh(&world, cx + a, cz + b));
            }
            best = best.min(began.elapsed().as_secs_f32() * 1000.0 / 169.0);
        }
        println!("{name}: land {land:.2} ms, picture {best:.2} ms a chunk");
    }
}
