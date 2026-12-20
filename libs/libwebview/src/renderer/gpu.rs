//! Optional GPU paint operations on a cropped tile. The CPU tile remains the
//! authoritative copy until both the draw and readback have succeeded.
use super::raster_utils::interpolate_gradient_color;
use crate::style::GradientStop;
use alloc::vec::Vec;
use anyos_std::process::Thread;
use anyos_std::sys::uptime_ms;
use libgpu::{
    Device2d, Strip, Vertex, MODE_COPY, MODE_FILTERED, MODE_OVER, MODE_PREMULTIPLIED, MODE_RADIAL, RAMP_SIZE,
};
use libstd::sync::Mutex;

pub(super) enum Brush<'a> {
    Linear {
        ramp: &'a [u32],
        uv: [f32; 4],
        opaque: bool,
    },
    Radial {
        center: [i32; 2],
        radius: usize,
        stops: &'a [GradientStop],
    },
    Transform {
        pixels: &'a [u32],
        size: [u32; 2],
        quad: [Vertex; 4],
    },
    Image {
        image: &'a super::ImageEntry,
        offset: [i32; 2],
        size: [i32; 2],
    },
}

impl Brush<'_> {
    fn opaque(&self) -> bool {
        match self {
            Self::Linear { opaque, .. } => *opaque,
            Self::Radial { stops, .. } => stops.iter().all(|s| s.color >> 24 == 255),
            Self::Transform { .. } => false,
            Self::Image { image, .. } => image.opaque,
        }
    }
}

const FULL: [Vertex; 4] = [
    [-1., 1., 0., 0.],
    [1., 1., 1., 0.],
    [-1., -1., 0., 1.],
    [1., -1., 1., 1.],
];

#[derive(Default)]
struct Texture {
    handle: u32,
    size: [u32; 2],
}

impl Texture {
    fn write(&mut self, device: &mut Device2d, key: u32, pixels: &[u32], size: [u32; 2]) -> bool {
        let [w, h] = size;
        if self.handle != 0 && self.size == size {
            return device.replace(self.handle, pixels, w, h);
        }
        if self.handle != 0 {
            device.release(key);
        }
        self.size = size;
        self.handle = device.upload(key, pixels, w, h);
        self.handle != 0
    }
}

#[derive(Default)]
struct Cost {
    trials: u32,
    cpu_ms: u32,
    gpu_ms: u32,
    misses: u32,
    disabled: bool,
}

struct Painter {
    device: Device2d,
    backdrop: Texture,
    source: [Texture; 4],
    cost: [Cost; 5],
    image_revision: u64,
    premul: Vec<u32>,
    ramp: Vec<u32>,
    input: Vec<u32>,
    output: Vec<u32>,
}

enum State {
    Cold,
    Active(Painter),
    Disabled,
}

// A GPU context belongs to the address space. The UI and iframe workers may
// both rasterize. A busy painter always means immediate local CPU fallback.
static PAINTER: Mutex<State> = Mutex::new(State::Cold);

/// Opt in once per application, before opening tabs. Compile and verify the
/// shaders off the UI thread. The caller retains the joinable thread handle.
pub fn prepare_gpu_paint() -> Option<Thread> {
    let mut slot = PAINTER.try_lock().ok()?;
    if !matches!(*slot, State::Cold) {
        return None;
    }
    *slot = State::Disabled;
    if !libgpu::isolated_contexts() {
        return None;
    }
    drop(slot);
    Thread::spawn(
        || {
            let started = uptime_ms();
            if let Some(painter) = Painter::new() {
                if let Ok(mut slot) = PAINTER.lock() {
                    *slot = State::Active(painter);
                    anyos_std::println!(
                        "[webview/gpu] verified paints in {}ms",
                        uptime_ms().wrapping_sub(started)
                    );
                }
            }
        },
        "surf-paint",
    )
    .ok()
}

impl Painter {
    fn new() -> Option<Self> {
        let mut device = Device2d::open()?;
        if !device.enable_paints() {
            return None;
        }
        let mut painter = Self {
            device,
            backdrop: Texture::default(),
            source: Default::default(),
            cost: Default::default(),
            image_revision: 0,
            premul: Vec::new(),
            ramp: alloc::vec![0; RAMP_SIZE],
            input: alloc::vec![0xff000000; 8],
            output: Vec::new(),
        };
        // Integer distances of these eight fragments are 0,1,2,3/1,1,2,3.
        // Also verify premultiplied composition over opaque black.
        let stops = [
            GradientStop {
                pixels: None,
                position: 0,
                color: 0xff0000ff,
            },
            GradientStop {
                pixels: None,
                position: 10000,
                color: 0xffff0000,
            },
        ];
        let gradient = Brush::Radial {
            center: [0, 0],
            radius: 3,
            stops: &stops,
        };
        if !painter.draw([4, 2], gradient, 0)
            || !painter
                .output
                .iter()
                .zip([0, 1, 2, 3, 1, 1, 2, 3])
                .all(|(&c, i)| c == painter.ramp[i])
        {
            return None;
        }
        let layer = Brush::Transform {
            pixels: &[0x80302010],
            size: [1, 1],
            quad: FULL,
        };
        if !painter.draw([4, 2], layer, 1) || painter.output != [0xff302010; 8] {
            return None;
        }
        Some(painter)
    }

    fn draw(&mut self, size: [u32; 2], brush: Brush<'_>, index: usize) -> bool {
        let [w, h] = size;
        let opaque = brush.opaque();
        let mut revision = 0;
        if !self.device.resize(w, h)
            || (!opaque && !self.backdrop.write(&mut self.device, 1, &self.input, size))
        {
            return false;
        }
        let (pixels, dims, mode, quad) = match brush {
            Brush::Linear { ramp, uv, opaque } => {
                let mode = if opaque { MODE_COPY } else { MODE_OVER };
                let quad = core::array::from_fn(|i| [FULL[i][0], FULL[i][1], uv[i], 0.5]);
                (ramp, [ramp.len() as u32, 1], mode, quad)
            }
            Brush::Radial {
                center,
                radius,
                stops,
            } => {
                for (i, p) in self.ramp[..=radius].iter_mut().enumerate() {
                    *p = interpolate_gradient_color(stops, (i * 10000 / radius) as i32);
                }
                let last = self.ramp[radius];
                self.ramp[radius + 1..].fill(last);
                let quad = FULL.map(|[x, y, u, v]| {
                    [
                        x,
                        y,
                        u * w as f32 - center[0] as f32 - 0.5,
                        v * h as f32 - center[1] as f32 - 0.5,
                    ]
                });
                (&self.ramp[..], [RAMP_SIZE as u32, 1], MODE_RADIAL, quad)
            }
            Brush::Transform { pixels, size, quad } => (pixels, size, MODE_PREMULTIPLIED, quad),
            Brush::Image {
                image,
                offset,
                size,
            } => {
                revision = image.revision;
                let [dw, dh] = size;
                let [x, y] = offset;
                let quad = FULL.map(|[nx, ny, u, v]| {
                    [
                        nx,
                        ny,
                        (x as f32 + u * w as f32) / dw as f32,
                        (y as f32 + v * h as f32) / dh as f32,
                    ]
                });
                let len = (image.width * image.height) as usize;
                // Filter premultiplied colours so transparent texels cannot
                // bleed into their neighbours. Reuse the upload across tiles.
                let pixels = if image.opaque {
                    &image.pixels[..len]
                } else {
                    if self.image_revision != revision {
                        self.premul.clear();
                        if self.premul.try_reserve_exact(len).is_err() { return false; }
                        self.premul.extend(image.pixels[..len].iter().map(|&p| {
                            let a = p >> 24;
                            let mul = |c: u32| ((c & 255) * a + 127) / 255;
                            (a << 24) | (mul(p >> 16) << 16) | (mul(p >> 8) << 8) | mul(p)
                        }));
                    }
                    &self.premul[..]
                };
                (pixels, [image.width, image.height], MODE_FILTERED, quad)
            }
        };
        let src = &mut self.source[index];
        if revision == 0 || revision != self.image_revision {
            if !src.write(&mut self.device, 2 + index as u32, pixels, dims) {
                return false;
            }
            if revision != 0 {
                self.image_revision = revision;
            }
        }
        let strips = [
            Strip {
                texture: self.backdrop.handle,
                first: 0,
                count: 4,
                mode: MODE_COPY,
            },
            Strip {
                texture: src.handle,
                first: 4,
                count: 4,
                mode,
            },
        ];
        let mut vertices = [[0.; 4]; 8];
        vertices[..4].copy_from_slice(&FULL);
        vertices[4..].copy_from_slice(&quad);
        self.output.clear();
        if self
            .output
            .try_reserve_exact(w as usize * h as usize)
            .is_err()
        {
            return false;
        }
        self.output.resize(w as usize * h as usize, 0);
        self.device
            .render(&strips[opaque as usize..], &vertices, &mut self.output)
    }
}

/// Calibrate on live content, including upload, readback and tile copies.
/// During calibration keep the CPU result on any mismatch. Hardware source-over can
/// differ by one unit per multiply due to fixed-point rounding.
pub(super) fn paint(
    destination: &mut [u32],
    stride: usize,
    bounds: [i32; 4],
    brush: Brush<'_>,
    reference: impl FnOnce(*mut u32, u32),
) -> bool {
    let [x0, y0, x1, y1] = bounds;
    let (w, h) = (x1 - x0, y1 - y0);
    if x0 < 0
        || y0 < 0
        || w < 1
        || h < 1
        || w > 4096
        || h > 2160
        || !(65536..=524288).contains(&(w * h))
        || x1 as usize > stride
        || y1 as usize > destination.len() / stride
    {
        return false;
    }
    let index = match &brush {
        Brush::Radial { radius, .. } if (1..RAMP_SIZE).contains(radius) => 0,
        Brush::Transform { size, pixels, .. }
            if size[0] <= 4096 && size[1] <= 2160 && pixels.len() <= 524288 =>
        {
            1
        }
        Brush::Image { image, .. }
            if image.width <= 4096
                && image.height <= 2160
                && image.pixels.len() <= 524288
                && image.pixels.len() >= (image.width * image.height) as usize =>
        {
            2
        }
        Brush::Linear { ramp, .. } if ramp.len() == RAMP_SIZE => 3,
        _ => return false,
    };
    let Ok(mut slot) = PAINTER.try_lock() else {
        return false;
    };
    let State::Active(painter) = &mut *slot else {
        return false;
    };
    // A small thumbnail may spend more time on driver submission than on
    // filtering. Do not let that switch off acceleration for large photos.
    let budget = if index == 2 && w * h >= 131072 { 4 } else { index };
    if painter.cost[budget].disabled || (index == 2 && !painter.device.filtered_paints()) {
        return false;
    }
    let begin = uptime_ms();
    let width = w as usize;
    painter.input.clear();
    let rows = &mut destination[y0 as usize * stride..y1 as usize * stride];
    let opaque = brush.opaque();
    // First use of the filtered sampler can include shader compilation.
    // Validate its pixels but time only warm calls over several tiles.
    let samples = if index == 2 { 6 } else { 3 };
    if !opaque || painter.cost[budget].trials < samples {
        if painter
            .input
            .try_reserve_exact(w as usize * h as usize)
            .is_err()
        {
            return false;
        }
        if opaque {
            painter.input.resize(w as usize * h as usize, 0);
        } else {
            for row in rows.chunks_exact(stride) {
                painter.input.extend_from_slice(&row[x0 as usize..x1 as usize]);
            }
        }
    }
    if !painter.draw([w as u32, h as u32], brush, index) {
        *slot = State::Disabled;
        return false;
    }
    let cost = &mut painter.cost[budget];
    let write = |pixels: &[u32], dst: &mut [u32]| {
        for (row, src) in dst.chunks_exact_mut(stride).zip(pixels.chunks_exact(width)) {
            row[x0 as usize..x1 as usize].copy_from_slice(src);
        }
    };
    write(&painter.output, rows);
    let elapsed = uptime_ms().wrapping_sub(begin);
    if cost.trials < samples {
        let t = uptime_ms();
        reference(painter.input.as_mut_ptr(), w as u32);
        let cpu = uptime_ms().wrapping_sub(t);
        let bad = painter
            .input
            .iter()
            .zip(&painter.output)
            .filter(|(a, b)| {
                [0, 8, 16, 24]
                    .iter()
                    .any(|shift| ((**a >> shift) & 255u32).abs_diff((**b >> shift) & 255u32) > 2)
            })
            .count();
        if bad != 0 || index != 2 {
            write(&painter.input, rows);
        }
        if index != 2 || cost.trials > 0 {
            cost.gpu_ms += elapsed;
            cost.cpu_ms += cpu;
        }
        cost.trials += 1;
        // A tie at millisecond resolution is common on small image tiles.
        // Prefer offloading in that case, but keep the slow-frame guard.
        let slower = if index == 2 { cost.gpu_ms > cost.cpu_ms } else { cost.gpu_ms >= cost.cpu_ms };
        cost.disabled = bad != 0 || (cost.trials == samples && slower);
        anyos_std::println!(
            "[webview/gpu] {} {}x{} sample={} cpu={}ms gpu={}ms mismatch={} disabled={}",
            ["radial", "transform", "image", "linear"][index],
            w,
            h,
            cost.trials,
            cpu,
            elapsed,
            bad,
            cost.disabled
        );
    }
    // A single busy host frame must not permanently disable a working path.
    cost.misses = if elapsed > 6 { cost.misses + 1 } else { 0 };
    if cost.misses >= 2 {
        cost.disabled = true;
    }
    if cost.disabled {
        if index == 2 {
            // The other image size class can still use this texture slot.
            painter.image_revision = 0;
        }
        painter.device.release(2 + index as u32);
        painter.source[index] = Texture::default();
    }
    true
}
