//! Inspect driver interfaces and verify actual output in a fresh process.
#![no_std]
#![no_main]

anyos_std::entry!(main);

use anyos_std::println;

mod encode;
mod pattern;
mod preview;
use libgpu::{compute, cpu, rays, Adapter, Capabilities, Device2d};

fn describe(name: &str, c: Capabilities) {
    println!(
        "{} 2D={} 3D={} matmul-f32={} triangle-query={}",
        name, c.composition, c.graphics, c.matmul_f32, c.triangle_query
    );
    println!(
        "{} compute-shader={} OpenCL={} hardware-RT={} shader-paths={}",
        name, c.compute_shaders, c.opencl, c.hardware_ray_tracing, c.shader_path_tracing
    );
}

// Exercise multiple staging chunks, a partial transfer and a guard word.
// The reference is evaluated only after a successful device readback.
fn test_grid() -> bool {
    use compute::grid::{ADD, LITERAL, MAGIC, MUL, XOR};
    const GROUPS: u32 = 8193;
    const N: usize = GROUPS as usize * 64;
    let code = [
        MAGIC,
        64,
        5,
        LITERAL,
        33,
        MUL | (1 << 8) | (2 << 16),
        0,
        XOR | (3 << 8),
        0,
        ADD | (4 << 8) | (1 << 16),
        0,
    ];
    let mut words = anyos_std::Vec::new();
    if !compute::grid_available() || words.try_reserve_exact(N + 1).is_err() {
        return false;
    }
    words.extend((0..=N as u32).map(|i| i + 17));
    if !compute::gpu_compute_grid(&code, GROUPS, &mut words) || words[N] != N as u32 + 17 {
        return false;
    }
    for (i, &v) in words[..N].iter().enumerate() {
        let x = i as u32 + 17;
        let expected = (x * 33 ^ i as u32) + x;
        if v != expected {
            println!(
                "Grid mismatch word={} actual={} expected={}",
                i, v, expected
            );
            return false;
        }
    }
    println!("Grid test passed words={} guard=ok", N);
    true
}

fn boot_checks(checks: u32) {
    use compute::encode::*;
    for (flag, label) in [
        (MMIO_UNAVAILABLE, "PCI register window unavailable"),
        (FIRMWARE_MISSING, "firmware missing"),
        (ALLOC_FAILED, "memory allocation failed"),
        (IN_USE, "device busy or ambiguous"),
        (UNSUPPORTED, "unsupported device state"),
        (TIMEOUT, "device timeout"),
        (FAULT, "validation or device failure"),
        (QUARANTINED, "device resources quarantined"),
    ] {
        if checks & flag != 0 { println!("  {}", label); }
    }
}

fn video() {
    use compute::encode::*;
    let stage = compute::encoder::stage_report();
    if let Some([amd, nv]) = stage {
        for (name, flags) in [("AMD", amd), ("NVIDIA", nv)] {
            println!("RAM test {} firmware-checked={} staged={} checks={:08x}",
                name, flags & IMAGE_OK != 0, flags & DMA_STAGED != 0, flags);
            boot_checks(flags);
        }
    }
    let mut count = 0;
    for info in compute::encoder::adapters() {
        let backend = match info.backend {
            BACKEND_NVENC => "NVENC",
            BACKEND_VCN => "VCN",
            _ => "none",
        };
        println!("Video {:04x}:{:04x} driver={} hardware-avc420={} max={}x{}",
            info.pci_id & 65535, info.pci_id >> 16, backend, info.caps.supports(16, 16),
            info.caps.max_width, info.caps.max_height);
        if info.backend != BACKEND_NONE && stage.is_none() {
            let flags=info.checks;
            let [bus,slot,function,_]=info.location.to_le_bytes();
            println!("  PCI {:02x}:{:02x}.{} init-requested={} chip-verified={} firmware-checked={}",
                bus,slot,function,flags & INIT_REQUESTED != 0,flags & CHIP_OK != 0,flags & IMAGE_OK != 0);
            let (manager,manager_bit,engine,engine_bit) = if info.backend == BACKEND_VCN {
                ("PSP", PSP_READY, "VCN", VCPU_READY)
            } else {
                ("FSP", FSP_READY, "GSP", GSP_READY)
            };
            println!("  staged={} {}-ready={} {}-ready={} checks={:08x}",
                flags & DMA_STAGED != 0, manager,flags & manager_bit != 0,
                engine,flags & engine_bit != 0,flags);
            boot_checks(flags);
        }
        count += 1;
    }
    if count == 0 { println!("Video hardware-avc420=false (no native video adapter)"); }
}

fn venus() -> bool {
    use libgpu::venus;
    let version = venus::instance_version();
    if version == 0 {
        println!("Venus renderer unavailable");
        return false;
    }
    let mut devices = [[0u32; 4]; 16];
    let count = venus::devices(&mut devices);
    println!("Venus instance {}.{}.{} devices={}", version >> 22, version >> 12 & 1023, version & 4095, count);
    let mut passed = count > 0;
    for (index, &[api, vendor, product, kind]) in devices[..count].iter().enumerate() {
        let kind = match kind {
            1 => "integrated",
            2 => "discrete",
            3 => "virtual",
            4 => "CPU",
            _ => "other",
        };
        let queue = venus::test_queue(index as u32);
        passed &= queue;
        println!("Venus device={} {:04x}:{:04x} type={} Vulkan={}.{}.{} queue-timestamps={}",
            index, vendor, product, kind, api >> 22, api >> 12 & 1023, api & 4095, queue);
    }
    passed
}

fn adapters() {
    use libgpu::adapters::*;
    for index in 0..=u16::MAX {
        let Some(gpu) = get(index) else { break; };
        let name = core::str::from_utf8(&gpu.driver).unwrap_or("").trim_end_matches('\0');
        println!(
            "GPU {} {:02x}:{:02x}.{} {:04x}:{:04x} {}{}{}{}{}{}{}",
            index, gpu.bdf >> 8, (gpu.bdf >> 3) & 31, gpu.bdf & 7,
            gpu.vendor, gpu.device, if name.is_empty() { "unbound" } else { name },
            if gpu.flags & DISPLAY != 0 { " display" } else { "" },
            if gpu.flags & RENDER != 0 { " selected" } else { "" },
            if gpu.flags & HAS_3D != 0 { " 3D" } else { "" },
            if gpu.flags & INTEGRATED != 0 { " integrated" } else { "" },
            if gpu.flags & PREFERRED != 0 { " preferred" } else { "" },
            if gpu.flags & FAILED != 0 { " failed" } else { "" },
        );
    }
}

fn main() {
    let mut args = [0u8; anyos_std::process::ARGS_MAX];
    let raw = anyos_std::process::args(&mut args);
    if raw == "--adapters" {
        adapters();
        return;
    }
    let raw = if let Some(request) = raw.strip_prefix("--gpu ") {
        let (index, options) = request.split_once(' ').unwrap_or((request, ""));
        let ok = index.parse::<u16>().ok().and_then(libgpu::adapters::get)
            .is_some_and(|gpu| libgpu::adapters::select(Some(gpu.bdf)));
        if !ok {
            println!("gpuinfo: unavailable adapter");
            anyos_std::process::exit(1);
        }
        adapters();
        options.trim()
    } else { raw };
    if let Some(path) = raw.strip_prefix("--encode ") {
        if let Err(message) = encode::run(path.trim()) {
            println!("gpuinfo: {}", message);
            anyos_std::process::exit(1);
        }
        return;
    }
    if raw.trim() == "--venus" {
        if !venus() {
            anyos_std::process::exit(1);
        }
        return;
    }
    if raw.trim() == "--video" {
        video();
        return;
    }
    if let Some(dest) = raw.strip_prefix("--paths ") {
        if let Err(message) = preview::save(dest.trim()) {
            println!("gpuinfo: {}", message);
            anyos_std::process::exit(1);
        }
        return;
    }
    if raw.contains("--help") || raw == "--paths" {
        println!(
            "gpuinfo --adapters  List display and render devices\ngpuinfo [--gpu INDEX] [--test]  List available interfaces and optionally verify rendered pixels\ngpuinfo --venus  Verify Vulkan adapters and queue timestamps through Venus\ngpuinfo --video  List native H.264 video engines and verified limits\ngpuinfo --encode NEW.h264  Encode 66 synthetic frames with native hardware\ngpuinfo --grid  Verify integer compute and readback\ngpuinfo --paths FILE.bmp  Render a 64-sample path-traced image"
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
    println!("Compute grid-u32={}", compute::grid_available());
    if raw.trim() == "--grid" {
        if !test_grid() {
            println!("Grid test failed or unavailable");
            anyos_std::process::exit(1);
        }
        return;
    }
    if let Some(info) = compute::device_info() {
        if info.flags & compute::INFO_PCI != 0 {
            let [bus, slot, func, rev] = info.location.to_le_bytes();
            println!(
                "Compute PCI={:04x}:{:04x} {:02x}:{:02x}.{} rev={:02x} firmware-scanout={}",
                info.pci_id as u16,
                info.pci_id >> 16,
                bus,
                slot,
                func,
                rev,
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
    let sampled = path_test(W, H, &mut pixels, &mut expected);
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
                // Odd and full batches, folded rows, alternating signed scales.
                projections_ok &= batch_test::<4104, 896>(&mut gpu, compute::Format::Q8_0);
                projections_ok &= batch_test::<39, 768>(&mut gpu, compute::Format::F32);
            }
        } else {
            projections_ok = false;
        }
    }
    if !sampled
        || !projections_ok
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

fn path_test(w: u32, h: u32, pixels: &mut [u32], expected: &mut [u32]) -> bool {
    use rays::paths::{sample_cpu, Ball, Material, Scene, Tracer};
    let scene = Scene {
        origin: [0.; 3],
        sky: [0.18, 0.42, 0.84],
        objects: &[
            Ball {
                center: [-0.64, -0.17, 1.9],
                radius: 0.68,
                color: [0.98, 0.7, 0.2],
                material: Material::Diffuse,
            },
            Ball {
                center: [0.62, 0.13, 1.7],
                radius: 0.54,
                color: [0.9, 0.92, 0.98],
                material: Material::Mirror,
            },
            Ball {
                center: [-0.22, 0.8, 1.4],
                radius: 0.34,
                color: [1., 0.93, 0.69],
                material: Material::Emitter,
            },
        ],
    };
    let Some(mut tracer) = Tracer::new(w, h) else {
        return false;
    };
    let mut mismatches = 0;
    let mut changes = 0;
    let mut gpu = true;
    for seed in 0..8 {
        if !sample_cpu(&scene, seed, w, h, expected) {
            return false;
        }
        if seed != 0 {
            changes += compare_normals(pixels, expected);
        }
        let Some(path) = tracer.sample(&scene, seed, pixels) else {
            return false;
        };
        gpu &= path == rays::Path::FragmentShader;
        mismatches += compare_normals(pixels, expected);
    }
    let path = if gpu {
        rays::Path::FragmentShader
    } else {
        rays::Path::Cpu
    };
    println!(
        "Path tracing path={:?} samples=8 pixels={} changes={} mismatches={}",
        path,
        8 * pixels.len(),
        changes,
        mismatches
    );
    changes > 0 && mismatches == 0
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
    check_products::<ROWS, COLS>(gpu, op, &[1, 1])
}

fn batch_test<const ROWS: usize, const COLS: usize>(
    gpu: &mut compute::Device,
    op: compute::Format,
) -> bool {
    check_products::<ROWS, COLS>(gpu, op, &[3, 8, 3])
}

fn check_products<const ROWS: usize, const COLS: usize>(
    gpu: &mut compute::Device,
    op: compute::Format,
    batches: &[usize],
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
    let mut offset = 0;
    for &tokens in batches {
        let x: anyos_std::Vec<f32> = (0..tokens * COLS)
            .map(|c| ((c * 3 + (offset + c / COLS) * 29) as u8 as i8) as f32 / 64.)
            .collect();
        let mut y = anyos_std::Vec::new();
        y.resize(tokens * ROWS, f32::NAN);
        let ok = if tokens == 1 {
            gpu.gemv(slot, &x, &mut y)
        } else {
            gpu.gemv_batch(slot, &x, &mut y)
        };
        if !ok {
            return false;
        }
        offset += tokens;
        for (x, y) in x.chunks_exact(COLS).zip(y.chunks_exact(ROWS)) {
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
    }
    println!(
        "Compute {:?} path={:?} outputs={} mismatches={}",
        op,
        gpu.path(slot),
        ROWS * offset,
        errors
    );
    errors == 0
}
