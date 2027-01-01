//! Optional hardware lens over a cached capture of the desktop. No raw
//! backdrop or output texture ever crosses the compositor process boundary.
use super::card::Renderer;
use super::{alpha_blend, corners::arc, glassy_policy, Compositor, Layer, Rect};
use alloc::vec::Vec;
use anyos_std::sys::uptime_ms;
use libgpu::{compute, CompositionTarget, Device2d, DrvAttrib, GpuDrv};

const VERTEX: &[u8] = b"VERT
DCL IN[0]
DCL IN[1]
DCL OUT[0], POSITION
DCL OUT[1], GENERIC[0]
0: MOV OUT[0], IN[0]
1: MOV OUT[1], IN[1]
2: END
";
const FRAGMENT: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/glass.tgsi"));

pub(super) struct Request {
    local: Rect,
    radius: u32,
    pub(super) active: Option<Rect>,
    // Fade in only on appearance. Resizing and Dock magnification preserve
    // a settled lens, so continuous motion cannot restart the transition.
    strength: f32,
}

#[derive(Default)]
pub(crate) struct Glass {
    pub(crate) pointer: (i32, i32),
    previous: (i32, i32),
    movement: f32,
    active: bool,
    dark: bool,
    mode: u32,
    published: Option<u32>,
    reduce_motion: bool,
    blur: u32,
    refresh: bool,
    last_check: Option<u32>,
    last_frame: u32,
    adapter: Option<Source>,
    program: Option<Program>,
    original: Vec<u32>,
}

#[derive(Copy, Clone, PartialEq)]
enum Source {
    Local(compute::ComputeInfo),
    Card(u64),
}

enum Program {
    Native(compute::ComputeInfo),
    Graphics(GraphicsProgram),
    Worker,
}

pub(super) struct GraphicsProgram {
    drv: GpuDrv,
    vs: u32,
    fs: u32,
    handle: u32,
}

impl Drop for GraphicsProgram {
    fn drop(&mut self) {
        for shader in [self.vs, self.fs] {
            if shader != 0 {
                (self.drv.drv_destroy_shader)(shader);
            }
        }
    }
}

// Only diagnostic renders report details. Normal frames signal failure to
// the compositor, which revokes the program and falls back to the CPU.
enum ProbeFailure {
    Compute,
    Resize,
    Upload(u32, u32),
    Readback(u32),
    Alpha(usize, u32),
}

// Verify readback, orientation, both samplers and shader arithmetic.
// A no-op draw or copied input must never opt the machine in.
fn verify_glass(
    render: impl FnOnce(&[u32], &mut [u32], &[f32; 12]) -> Result<(), ProbeFailure>,
) -> bool {
    let mut source = [0xff202020; 32 * 32];
    source[512..].fill(0xffdddddd);
    let mut soft = [0xff202020; 32 * 32];
    let constants = [32., 32., 12., 0., 16., 16., 1., 0., 0.6, 0., 0., 0.];
    if let Err(failure) = render(&source, &mut soft, &constants) {
        match failure {
            ProbeFailure::Compute => anyos_std::println!("compositor: glass probe compute failed"),
            ProbeFailure::Resize => {
                anyos_std::println!("compositor: glass probe resize 32x32 failed")
            }
            ProbeFailure::Upload(sharp, frost) => anyos_std::println!(
                "compositor: glass probe upload failed sharp={} frost={}",
                sharp,
                frost
            ),
            ProbeFailure::Readback(code) => {
                anyos_std::println!("compositor: glass probe readback failed status={:#x}", code)
            }
            ProbeFailure::Alpha(i, alpha) => anyos_std::println!(
                "compositor: glass probe pixel ({},{}) alpha={} expected=255",
                i % 32,
                i / 32,
                alpha
            ),
        }
        return false;
    }
    let center = soft[16 * 32 + 16] & 255;
    let upper = soft[16] & 255;
    let lower = soft[31 * 32 + 16] & 255;
    if !(120..=180).contains(&center) || lower <= upper + 45 {
        anyos_std::println!(
            "compositor: glass probe blue center={} upper={} lower={} expected center=120..180 lower>upper+45",
            center, upper, lower
        );
        return false;
    }
    true
}

impl GraphicsProgram {
    pub(super) fn probe(device: &mut Device2d) -> Option<Self> {
        let p = Self::open(device)?;
        verify_glass(|source, pixels, params| p.draw(device, source, pixels, params)).then_some(p)
    }

    pub(super) fn open(device: &mut Device2d) -> Option<Self> {
        let Some(drv) = device.graphics() else {
            anyos_std::println!("compositor: glass probe graphics interface unavailable");
            return None;
        };
        if drv.drv_bind_sampler_filtered.is_none() || drv.drv_readback.is_none() {
            anyos_std::println!(
                "compositor: glass probe missing interface filtered={} readback={}",
                drv.drv_bind_sampler_filtered.is_some(),
                drv.drv_readback.is_some()
            );
            return None;
        }
        Self::link(drv, include!(concat!(env!("OUT_DIR"), "/glass.frag.rs")))
    }

    fn link(drv: GpuDrv, fragment: &[u32]) -> Option<Self> {
        let (vs, fs) = if drv.spirv {
            let vertex = super::card::VERTEX;
            let create = |stage, words: &[u32]| {
                (drv.drv_create_shader)(
                    stage,
                    0,
                    words.as_ptr().cast(),
                    core::mem::size_of_val(words) as u32,
                )
            };
            (create(0, vertex), create(1, fragment))
        } else {
            (
                (drv.drv_create_shader)(0, 0, VERTEX.as_ptr(), VERTEX.len() as u32),
                (drv.drv_create_shader)(1, 0, FRAGMENT.as_ptr(), FRAGMENT.len() as u32),
            )
        };
        let mut p = Self {
            drv,
            vs,
            fs,
            handle: 0,
        };
        if vs == 0 || fs == 0 {
            anyos_std::println!(
                "compositor: glass probe shader creation failed spirv={} vs={} fs={}",
                p.drv.spirv,
                vs,
                fs
            );
            return None;
        }
        p.handle = (p.drv.drv_link_program)(vs, fs, 0);
        if p.handle == 0 {
            anyos_std::println!("compositor: glass probe link failed vs={} fs={}", vs, fs);
            return None;
        }
        Some(p)
    }

    fn quad(g: &GpuDrv) {
        let vertices = [
            -1f32, 1., 0., 0., 1., 1., 1., 0., -1., -1., 0., 1., 1., -1., 1., 1.,
        ];
        let attributes = [0, 1].map(|i| DrvAttrib {
            location: i,
            components: 2,
            attr_type: 0x1406,
            offset: i * 8,
            normalized: 0,
        });
        (g.drv_draw_arrays)(
            5,
            0,
            4,
            vertices.as_ptr().cast(),
            16,
            attributes.as_ptr(),
            2,
        );
    }

    pub(super) fn blur(
        filters: &mut [Option<Self>; 5],
        device: &mut Device2d,
        pixels: &mut [u32],
        w: u32,
        h: u32,
        radius: u32,
    ) -> bool {
        // Use the glass scratch names only while this job owns the device.
        // On any failure forget intermediate targets before returning.
        let result = Self::filter(filters, device, pixels, w, h, radius);
        device.release(1);
        device.release(2);
        result.is_some()
    }

    fn filter(
        filters: &mut [Option<Self>; 5],
        device: &mut Device2d,
        pixels: &mut [u32],
        w: u32,
        h: u32,
        radius: u32,
    ) -> Option<()> {
        const SOURCES: [&[u32]; 5] = [
            include!(concat!(env!("OUT_DIR"), "/box8.frag.rs")),
            include!(concat!(env!("OUT_DIR"), "/box18.frag.rs")),
            include!(concat!(env!("OUT_DIR"), "/box32.frag.rs")),
            include!(concat!(env!("OUT_DIR"), "/halve.frag.rs")),
            include!(concat!(env!("OUT_DIR"), "/expand.frag.rs")),
        ];
        let half = radius >= 8 && pixels.len() >= 240_000;
        let (x, y, r) = if half {
            (w.div_ceil(2), h.div_ceil(2), radius.div_ceil(2))
        } else {
            (w, h, radius)
        };
        let r = r.min(x.max(y));
        let kernel = match r {
            1..=8 => 0,
            9..=18 => 1,
            19..=32 => 2,
            _ => return None,
        };
        for i in [kernel, 3, 4].into_iter().take(if half { 3 } else { 1 }) {
            if filters[i].is_none() {
                let drv = device.graphics()?;
                if !drv.spirv {
                    return None;
                }
                filters[i] = Some(Self::link(drv, SOURCES[i])?);
            }
        }
        let g = &filters[kernel].as_ref()?.drv;
        let create = g.drv_target_create?;
        let aim = g.drv_target_bind?;
        let bind = g.drv_bind_sampler_v2?;
        let read = g.drv_readback?;
        if !device.resize(w, h) {
            return None;
        }
        (g.drv_set_blend)(0, 1, 0);
        (g.drv_set_depth_test)(0, 0x0207);
        let pass = |program: usize, input: u32, dst: u32, params: [f32; 4]| -> Option<()> {
            let (width, height) = if dst == 0 { (w, h) } else { (x, y) };
            if input == 0 || aim(dst, 0) != 1 || bind(0, input, 0x2600, 0x2600, 0x812f, 0x812f) != 1
            {
                return None;
            }
            (g.drv_set_viewport)(0, 0, width, height);
            (g.drv_use_program)(filters[program].as_ref()?.handle);
            (g.drv_set_uniform_f32)(0, 1, params.as_ptr());
            Self::quad(g);
            Some(())
        };
        // Target binding uses names. Sampling uses their driver handles.
        let empty = core::ptr::null();
        let a = create(1, w, h, 0, pixels.as_ptr());
        let b = create(2, x, y, 0, empty);
        if a == 0 || b == 0 {
            return None;
        }
        let (src, tmp, first, second) = if half {
            pass(3, a, 2, [w as f32, h as f32, x as f32, y as f32])?;
            device.release(1);
            let small = create(1, x, y, 0, empty);
            if small == 0 {
                return None;
            }
            (b, small, 2, 1)
        } else {
            (a, b, 1, 2)
        };
        let rows = [1.0 / x as f32, 0., r as f32, 0.];
        let cols = [0., 1.0 / y as f32, r as f32, 0.];
        pass(kernel, src, second, rows)?;
        pass(kernel, tmp, first, cols)?;
        pass(kernel, src, second, rows)?;
        pass(kernel, tmp, if half { first } else { 0 }, cols)?;
        if half {
            pass(4, src, 0, [x as f32, y as f32, w as f32, h as f32])?;
        }
        (read(pixels.as_mut_ptr().cast(), w * h * 4) == 0 && pixels.iter().all(|p| p >> 24 == 255))
            .then_some(())
    }

    pub(super) fn render(
        &self,
        device: &mut Device2d,
        scene: &[u32],
        pixels: &mut [u32],
        params: &[f32; 12],
    ) -> bool {
        self.draw(device, scene, pixels, params).is_ok()
    }

    fn draw(
        &self,
        device: &mut Device2d,
        scene: &[u32],
        pixels: &mut [u32],
        params: &[f32; 12],
    ) -> Result<(), ProbeFailure> {
        let (w, h) = (params[0] as u32, params[1] as u32);
        if !device.resize(w, h) {
            return Err(ProbeFailure::Resize);
        }
        // Scene keys begin at 3. Keys 1 and 2 were released by the 2D probe.
        let sharp = device.upload(1, scene, w, h);
        let frost = device.upload(2, pixels, w, h);
        let result = if sharp == 0 || frost == 0 {
            Err(ProbeFailure::Upload(sharp, frost))
        } else {
            let g = &self.drv;
            (g.drv_set_viewport)(0, 0, w, h);
            (g.drv_set_blend)(0, 1, 0);
            (g.drv_set_depth_test)(0, 0x0207);
            (g.drv_use_program)(self.handle);
            let bind = g.drv_bind_sampler_filtered.unwrap();
            bind(0, sharp, 0x2601, 0x2601);
            bind(1, frost, 0x2601, 0x2601);
            (g.drv_set_uniform_f32)(0, 3, params.as_ptr());
            Self::quad(g);
            let code = g.drv_readback.unwrap()(pixels.as_mut_ptr().cast(), w * h * 4);
            if code != 0 {
                Err(ProbeFailure::Readback(code))
            } else if let Some(i) = pixels.iter().position(|pixel| pixel >> 24 != 255) {
                Err(ProbeFailure::Alpha(i, pixels[i] >> 24))
            } else {
                Ok(())
            }
        };
        device.release(1);
        device.release(2);
        result
    }
}

impl Program {
    fn open(source: Source, mut device: Option<&mut Renderer>) -> Option<Self> {
        match source {
            Source::Local(info) if info.caps & compute::GPU_COMPUTE_GLASS != 0 => {
                verify_glass(|scene, pixels, params| {
                    compute::gpu_compute_glass(&info, params, scene, pixels)
                        .then_some(())
                        .ok_or(ProbeFailure::Compute)
                })
                .then_some(Self::Native(info))
            }
            Source::Card(_) => device.as_deref()?.glass_ready().then_some(Self::Worker),
            Source::Local(_) => {
                let Renderer::Native(native) = device.as_deref_mut()? else {
                    return None;
                };
                GraphicsProgram::probe(native).map(Self::Graphics)
            }
        }
    }

    fn render(
        &self,
        device: Option<&mut Renderer>,
        scene: &[u32],
        pixels: &mut [u32],
        params: &[f32; 12],
    ) -> bool {
        match self {
            Self::Native(info) => compute::gpu_compute_glass(info, params, scene, pixels),
            Self::Worker => device.is_some_and(|d| d.glass(scene, pixels, params)),
            Self::Graphics(p) => device.is_some_and(|d| {
                let Renderer::Native(native) = d else {
                    return false;
                };
                p.render(native, scene, pixels, params)
            }),
        }
    }
}

impl Glass {
    pub(super) fn new() -> Self {
        Self {
            blur: 25,
            ..Self::default()
        }
    }

    pub(crate) fn set_motion(&mut self, enabled: bool) {
        if self.reduce_motion != !enabled {
            self.reduce_motion = !enabled;
            self.publish(self.published.unwrap_or(0) & 3);
        }
    }

    pub(crate) fn refresh_ui_hints(&mut self) {
        self.publish(self.published.unwrap_or(0) & 3);
    }

    // This word is a UI hint only. The render path never trusts it.
    fn publish(&mut self, state: u32) {
        let state =
            state | ((self.reduce_motion as u32) << 2) | (crate::config::double_click_ms() << 16);
        if self.published != Some(state)
            && anyos_std::dll::set_dll_u32(0x0400_0000, 0x1C, state) == 0
        {
            self.published = Some(state);
        }
    }

    pub(super) fn reset_device(&mut self, layers: &mut [Layer]) {
        self.revoke(layers);
        self.adapter = None;
        self.last_check = None;
    }

    pub(super) fn revoke(&mut self, layers: &mut [Layer]) {
        self.program = None;
        self.active = false;
        self.refresh = true;
        self.publish(0);
        // Keep the failed adapter identity latched until capabilities change.
        for layer in layers {
            if let Some(request) = &mut layer.glass {
                if request.active.take().is_some() {
                    request.strength = 0.;
                    layer.blur_cache = None;
                    layer.dirty = true;
                }
            }
        }
    }
}

impl Compositor {
    pub(crate) fn request_glass_policy(&mut self, mode: u32, blur: u32) {
        // A client cannot turn a missing or failed shader into an active
        // material. Startup profile loading separately retains user intent.
        let mode = glassy_policy::accepted(mode, self.glass.program.is_some());
        self.set_glass_policy(mode, (blur <= 60).then_some(blur));
    }

    pub(crate) fn set_glass_policy(&mut self, mode: Option<u32>, blur: Option<u32>) {
        let g = &mut self.glass;
        if let Some(mode) = mode {
            g.mode = mode;
            g.last_check = None;
        }
        if let Some(amount) = blur {
            g.blur = amount.clamp(10, 60);
        }
        g.refresh = true;
    }

    /// Returns the requested area, or `None` for the whole window or no glass.
    pub(crate) fn request_glass(&mut self, id: u32, xy: u32, wh: u32) -> Option<Rect> {
        let layer = self.get_layer_mut(id)?;
        let local = Rect::new(
            (xy & 0x3fff) as i32,
            ((xy >> 14) & 0x3fff) as i32,
            wh & 0x3fff,
            (wh >> 14) & 0x3fff,
        );
        let radius = (xy >> 28) | ((wh >> 28) << 4);
        let strength = layer.glass.as_ref().map_or(0., |r| r.strength);
        layer.glass = (radius > 0).then_some(Request {
            strength,
            local,
            radius,
            active: None,
        });
        layer.blur_cache = None;
        layer.dirty = true;
        (radius > 0 && local.width > 0 && local.height > 0).then_some(local)
    }

    pub(super) fn update_glass(&mut self) {
        let g = &mut self.glass;
        let now = uptime_ms();
        // A successful shader probe is a prerequisite in every mode.
        // Revalidate active hardware before composition. On unsupported
        // systems only poll for changes twice per second.
        if g.program.is_some() || g.last_check.is_none_or(|t| now.wrapping_sub(t) >= 500) {
            g.last_check = Some(now);
            // A dedicated PCI compute queue can execute the compiled
            // material even when scanout still uses the firmware surface.
            let info = if self.gpu_scene.discovery.draining() {
                None
            } else if self
                .gpu_scene
                .device
                .as_ref()
                .is_some_and(Renderer::uses_vulkan)
            {
                // A virtual renderer never enables the physical-only UI effect.
                match self.gpu_scene.discovery.active() {
                    Some(CompositionTarget::Card(id)) => Some(Source::Card(id)),
                    _ => None,
                }
            } else {
                compute::device_info()
                    .filter(|i| {
                        i.flags & (compute::INFO_PCI | compute::INFO_VIRTUAL) == compute::INFO_PCI
                            && i.pci_id != 0
                            && (i.caps & compute::GPU_COMPUTE_GLASS != 0
                                || (i.flags == compute::INFO_PCI
                                    && self.gpu_scene.device.is_some()
                                    && anyos_std::ui::window::gpu_has_3d()
                                    && libgpu::isolated_contexts()))
                    })
                    .map(Source::Local)
            };
            if info != g.adapter {
                g.revoke(&mut self.layers);
                g.adapter = info;
                g.program = info.and_then(|i| Program::open(i, self.gpu_scene.device.as_mut()));
            }
        }
        let state = glassy_policy::state(g.mode, g.program.is_some());
        g.publish(state);
        if state != glassy_policy::ACTIVE && !g.active {
            return;
        }
        g.active = state == glassy_policy::ACTIVE;
        let dark = !crate::desktop::theme::is_light();
        let theme_changed = core::mem::take(&mut g.refresh) || g.dark != dark;
        g.dark = dark;
        let previous = g.previous;
        let tick = g.active && now.wrapping_sub(g.last_frame) >= 33;
        let animate = tick && (previous != g.pointer || g.movement > 0.);
        if tick {
            let dist = previous
                .0
                .abs_diff(g.pointer.0)
                .saturating_add(previous.1.abs_diff(g.pointer.1));
            g.movement = (dist.min(64) as f32 / 64.).max((g.movement - 0.25).max(0.));
            g.previous = g.pointer;
            g.last_frame = now;
        }
        let output = Rect::new(0, 0, self.fb_width, self.fb_height);
        for layer in &mut self.layers {
            let bounds = layer.bounds();
            let Some(request) = layer.glass.as_mut() else {
                continue;
            };
            let local = request.local;
            let area = if local.width == 0 && local.height == 0 {
                bounds
            } else {
                // Match UI edge rounding at fractional scale factors.
                use crate::desktop::theme::scale_i32;
                let x = scale_i32(local.x);
                let y = scale_i32(local.y);
                Rect::new(
                    bounds.x.saturating_add(x),
                    bounds.y.saturating_add(y),
                    scale_i32(local.right()).abs_diff(x),
                    scale_i32(local.bottom()).abs_diff(y),
                )
            };
            // Bound temporary memory while allowing a full 580x500 Runner
            // at up to 200% scale. Partial scenes retain the base appearance.
            let active = g.active
                && layer.visible
                && !layer.is_vram
                && area.width >= 4
                && area.height >= 4
                && area.width.max(area.height) <= compute::glass::MAX_DIM
                && area.width.saturating_mul(area.height) <= compute::glass::MAX_PIXELS as u32
                && output.fully_contains(&area)
                && bounds.fully_contains(&area);
            let changed = request.active.is_some() != active
                || request.active.is_some_and(|r| {
                    (r.x, r.y, r.width, r.height) != (area.x, area.y, area.width, area.height)
                });
            request.active = active.then_some(area);
            let transition = active && request.strength < 1.0 && (changed || tick);
            if !active {
                request.strength = 0.;
            } else if transition {
                request.strength = (request.strength + 0.2).min(1.0);
            }
            let near = area.expand(180);
            if changed
                || transition
                || active
                    && (theme_changed
                        || animate
                            && (near.contains(previous.0, previous.1)
                                || near.contains(g.pointer.0, g.pointer.1)))
            {
                layer.blur_cache = None;
                layer.dirty = true;
            }
        }
    }

    pub(super) fn draw_glass(&mut self, idx: usize, area: Rect, pixels: &mut [u32]) -> bool {
        self.draw_glass_from(idx, area, pixels, None)
    }

    pub(super) fn draw_glass_from(
        &mut self,
        idx: usize,
        area: Rect,
        pixels: &mut [u32],
        source: Option<&[u32]>,
    ) -> bool {
        let g = &mut self.glass;
        let w = area.width as usize;
        let h = area.height as usize;
        let request = self.layers[idx].glass.as_ref().unwrap();
        let radius =
            crate::desktop::theme::scale(request.radius).min(area.width.min(area.height) / 2);
        let t = request.strength;
        g.original.clear();
        if g.original.try_reserve_exact(w * h).is_err() {
            if matches!(g.adapter, Some(Source::Card(_))) && !self.gpu_scene.discovery.draining() {
                anyos_std::println!("compositor: GPU fallback, glass unavailable");
            }
            g.revoke(&mut self.layers);
            return false;
        }
        if let Some(input) = source {
            g.original.extend_from_slice(input);
        } else {
            for y in 0..h {
                let start = (area.y as usize + y) * self.fb_width as usize + area.x as usize;
                g.original
                    .extend_from_slice(&self.back_buffer[start..start + w]);
            }
        }
        let params = [
            w as f32,
            h as f32,
            radius as f32,
            g.dark as u8 as f32,
            (g.pointer.0 - area.x) as f32,
            (g.pointer.1 - area.y) as f32,
            t * t * (3. - 2. * t),
            g.movement,
            g.blur as f32 * 0.01,
            0.,
            0.,
            0.,
        ];
        if !g.active
            || !g.program.as_ref().is_some_and(|p| {
                p.render(self.gpu_scene.device.as_mut(), &g.original, pixels, &params)
            })
        {
            if matches!(g.adapter, Some(Source::Card(_))) && !self.gpu_scene.discovery.draining() {
                anyos_std::println!("compositor: GPU fallback, glass unavailable");
            }
            g.revoke(&mut self.layers);
            return false;
        }
        #[cfg(feature = "desktop-proof")]
        if matches!(g.adapter, Some(Source::Card(_))) {
            self.photo.glass = true;
        }
        // Restore untouched pixels outside the pill, including the Dock's
        // translucent drop shadow. Use the same coverage as normal windows.
        let r = radius as usize;
        for y in 0..r {
            let (_, solid) = arc::span(y as i32, r as i32);
            for x in 0..solid as usize {
                let alpha = arc::samples(x as i32, y as i32, r as i32) * 255 / 64;
                for row in [y, h - 1 - y] {
                    for col in [x, w - 1 - x] {
                        let i = row * w + col;
                        let sample = (pixels[i] & 0xffffff) | (alpha << 24);
                        pixels[i] = if source.is_some() {
                            sample
                        } else {
                            alpha_blend(sample, g.original[i])
                        };
                    }
                }
            }
        }
        true
    }
}
