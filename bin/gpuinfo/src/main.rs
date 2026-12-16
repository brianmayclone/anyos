//! Inspect driver interfaces and verify actual output in a fresh process.
#![no_std]
#![no_main]

anyos_std::entry!(main);

use anyos_std::println;
use libgpu::{compute, cpu, rays, Adapter, Capabilities, Device2d};

fn describe(name: &str, c: Capabilities) {
    println!(
        "{} 2D={} 3D={} matmul-f32={} triangle-query={}",
        name, c.composition, c.graphics, c.matmul_f32, c.triangle_query
    );
    println!(
        "{} compute-shader={} OpenCL={} hardware-RT={}",
        name, c.compute_shaders, c.opencl, c.hardware_ray_tracing
    );
}

fn main() {
    let mut args = [0; 128];
    let raw = anyos_std::process::args(&mut args);
    if raw.contains("--help") {
        println!(
            "gpuinfo [--test]  List available interfaces and optionally verify rendered pixels"
        );
        return;
    }
    let adapter = Adapter::detect();
    println!(
        "GPU backend={} plugin-loaded={} isolated-contexts={}",
        adapter.name(),
        adapter.plugin_loaded(),
        adapter.isolated
    );
    describe("Driver", adapter.capabilities());
    describe("Software", Capabilities::software());
    let support = compute::Support::query();
    println!(
        "Compute native-f32={} native-q8={} fragment-dispatch={}",
        support.native_f32, support.native_q8, support.fragment
    );
    if let Some(info) = compute::device_info() {
        if info.flags & compute::INFO_PCI != 0 {
            let [bus, slot, func, rev] = info.location.to_le_bytes();
            println!(
                "Compute PCI={:04x}:{:04x} {:02x}:{:02x}.{} rev={:02x} firmware-scanout={}",
                info.pci_id as u16, info.pci_id >> 16, bus, slot, func, rev,
                info.flags & compute::INFO_FIRMWARE_SCANOUT != 0
            );
        }
        println!(
            "Compute ABI=1 max-upload={} native-budget={}",
            info.max_upload_bytes, info.process_budget_bytes
        );
    }
    if !raw.contains("--test") {
        return;
    }
    // Finish one test and drop its device before initializing the next.
    let composed = Device2d::open().is_some();
    println!(
        "2D source-over test={}",
        if composed { "passed" } else { "unavailable" }
    );
    let mut out = [0.; 4];
    let matrix = cpu::matmul_f32(
        2,
        3,
        2,
        &[1., 2., 3., 4., 5., 6.],
        &[1., 2., 3., 4., 5., 6.],
        &mut out,
    ) && out == [22., 28., 49., 64.];
    let triangles = [[[0., 0., 1.], [1., 0., 1.], [0., 1., 1.]]];
    let triangle = cpu::trace_triangles([0.25, 0.25, 0.], [0., 0., 1.], &triangles, 0., 2.)
        .is_some_and(|hit| hit.t == 1. && hit.u == 0.25 && hit.v == 0.25);
    println!(
        "CPU checks matmul-f32={} triangle-query={}",
        matrix, triangle
    );
    const W: u32 = 96;
    const H: u32 = 64;
    let Some(mut renderer) = rays::SphereRenderer::new(W, H) else {
        return;
    };
    let mut pixels = [0; (W * H) as usize];
    let mut expected = [0; (W * H) as usize];
    let sphere = rays::Sphere {
        center: [0.18, -0.23, 2.1],
        radius: 0.94,
    };
    let path = renderer.render(sphere, &mut pixels);
    rays::sphere_cpu(sphere, W, H, &mut expected);
    let errors = compare_normals(&pixels, &expected);
    println!(
        "Primary sphere rays path={:?} pixels={} mismatches={}",
        path.unwrap_or(rays::Path::Cpu),
        pixels.len(),
        errors
    );
    // Non-uniform scale, tilt and translation exercise off-diagonal
    // coefficients as well as exact hit/miss coverage at the silhouette.
    let Some(ellipsoid) = rays::Ellipsoid::from_model(&[
        0.96, 0., -0.72, 0., 0., 0.48, 0., 0., 0.48, 0., 0.64, 0., -0.27, 0.16, 2.45, 1.,
    ]) else {
        anyos_std::process::exit(1);
    };
    let shape_path = renderer.render_ellipsoid(&ellipsoid, &mut pixels);
    let valid = rays::ellipsoid_cpu(&ellipsoid, W, H, &mut expected);
    let shape_errors = compare_normals(&pixels, &expected);
    let hits = expected.iter().filter(|&&p| p != 0).count();
    println!(
        "Ellipsoid rays path={:?} pixels={} hits={} mismatches={}",
        shape_path.unwrap_or(rays::Path::Cpu),
        pixels.len(),
        hits,
        shape_errors
    );
    drop(renderer);
    let mut projections_ok = true;
    if support.fragment || support.native_f32 || support.native_q8 {
        if let Some(mut gpu) = compute::Device::open() {
            for op in [compute::Format::Q8_0, compute::Format::F32] {
                if support.fragment
                    || match op {
                        compute::Format::F32 => support.native_f32,
                        compute::Format::Q8_0 => support.native_q8,
                    }
                {
                    let result = projection_test::<37, 384>(&mut gpu, op);
                    println!(
                        "Compute {:?} test={}",
                        op,
                        if result { "passed" } else { "failed" }
                    );
                    projections_ok &= result;
                }
            }
            if support.fragment || support.native_q8 {
                projections_ok &= projection_test::<4104, 288>(&mut gpu, compute::Format::Q8_0);
            }
            if support.fragment {
                // Exercise sampled activations after the short uniform rows,
                // then switch back to the largest uniform variant.
                projections_ok &= projection_test::<39, 768>(&mut gpu, compute::Format::Q8_0);
                projections_ok &= projection_test::<41, 512>(&mut gpu, compute::Format::Q8_0);
            }
        } else {
            projections_ok = false;
        }
    }
    if !projections_ok
        || errors != 0
        || !matrix
        || !triangle
        || path.is_none()
        || !valid
        || hits == 0
        || shape_path.is_none()
        || shape_errors != 0
    {
        anyos_std::process::exit(1);
    }
}

fn compare_normals(actual: &[u32], expected: &[u32]) -> usize {
    actual
        .iter()
        .zip(expected)
        .filter(|&(&p, &q)| {
            p >> 24 != q >> 24
                || [0, 8, 16]
                    .iter()
                    .any(|&s| ((p >> s) & 255u32).abs_diff((q >> s) & 255u32) > 1)
        })
        .count()
}

/// Two independent input vectors exercise retained weights and activation
/// replacement. Signed, exactly representable data exposes clamped outputs.
fn projection_test<const ROWS: usize, const COLS: usize>(
    gpu: &mut compute::Device,
    op: compute::Format,
) -> bool {
    let coefficient = |r: usize, c: usize| ((r * 11 + c * 71 + (r ^ c)) as u8 as i8) as f32;
    let mut weights = anyos_std::Vec::new();
    for r in 0..ROWS {
        for c in 0..COLS {
            let w = coefficient(r, c);
            match op {
                compute::Format::F32 => weights.extend_from_slice(&(w / 128.).to_le_bytes()),
                compute::Format::Q8_0 => {
                    if c % 32 == 0 {
                        let scale = if (c / 32 + r) % 2 == 0 {
                            0x2000u16
                        } else {
                            0x9c00
                        };
                        weights.extend_from_slice(&scale.to_le_bytes());
                    }
                    weights.push(w as i8 as u8);
                }
            }
        }
    }
    let Some(slot) = gpu.upload(op, COLS, ROWS, &weights) else {
        return false;
    };
    let mut errors = 0;
    for offset in [0, 29] {
        let x: [f32; COLS] = core::array::from_fn(|c| ((c * 3 + offset) as u8 as i8) as f32 / 64.);
        let mut y = [0.; ROWS];
        if !gpu.gemv(slot, &x, &mut y) {
            return false;
        }
        for r in 0..ROWS {
            let mut reference = 0.;
            for c in 0..COLS {
                let scale = if op == compute::Format::Q8_0 && (c / 32 + r) % 2 != 0 {
                    -1. / 256.
                } else {
                    1. / 128.
                };
                reference += coefficient(r, c) * scale * x[c];
            }
            if !y[r].is_finite() || (reference - y[r]).abs() > 0.0001 {
                if errors == 0 {
                    println!(
                        "Compute {:?} row={} expected={} got={}",
                        op, r, reference, y[r]
                    );
                }
                errors += 1;
            }
        }
    }
    println!(
        "Compute {:?} path={:?} outputs={} mismatches={}",
        op,
        gpu.path(slot),
        ROWS * 2,
        errors
    );
    errors == 0
}
