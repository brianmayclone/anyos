//! A device is owned by the display process, independently of client GL.
//! Optional entry points and correct pixels are both required to use 2D.
use super::{resolve, Adapter, Draw2d, Strip, Vertex, SOURCE_OVER};

macro_rules! diagnostic {
    ($fmt:literal $(, $arg:expr)* $(,)?) => {{
        #[cfg(not(test))]
        libsyscall::serial_println!(concat!("[libgpu] 2D ", $fmt) $(, $arg)*);
        #[cfg(test)]
        {
            extern crate std;
            std::println!(concat!("[libgpu] 2D ", $fmt) $(, $arg)*);
        }
    }};
}
#[allow(unused_imports)]
pub(super) use diagnostic;

fn required<T>(entry: Option<T>, name: &str) -> Option<T> {
    if entry.is_none() {
        diagnostic!("missing {}", name);
    }
    entry
}

mod strips;
mod target;
pub use target::CompositionTarget;

#[cfg(test)]
mod tests;

enum Draw {
    Native(Draw2d),
    Vulkan(strips::Strips),
}

pub(super) struct Functions {
    draw: Draw,
    // If absent, even a full replacement requires a working rect upload.
    replace: Option<extern "C" fn(u32, *const u8, u32, u32, u32) -> u32>,
    paints: Option<extern "C" fn() -> u32>,
    stop: extern "C" fn(),
    update: Option<super::UpdateRect2d>,
    prefer_rect: Option<super::PreferRect2d>,
    upload: extern "C" fn(u32, *const u8, u32, u32, u32) -> u32,
    release: extern "C" fn(u32),
    resize: extern "C" fn(u32, u32) -> u32,
    readback: extern "C" fn(*mut u8, u32) -> u32,
}

pub struct Device2d {
    api: Functions,
    width: u32,
    height: u32,
    paints: u32,
}

pub(super) struct Plugin {
    start: extern "C" fn(u32, u32) -> u32,
    init: extern "C" fn() -> u32,
    api: Functions,
}

impl Adapter {
    pub(super) fn composition(&self) -> Option<Plugin> {
        if !self.isolated || self.features & SOURCE_OVER == 0 {
            return None;
        }
        let h = self.driver.as_ref()?;
        unsafe {
            Some(Plugin {
                start: resolve(h, "drv_init")?,
                init: resolve(h, "drv_init_2d")?,
                api: Functions {
                    paints: resolve(h, "drv_enable_paints_2d"),
                    stop: resolve(h, "drv_deinit")?,
                    draw: Draw::Native(resolve(h, "drv_draw_2d")?),
                    replace: Some(resolve(h, "drv_surface_upload")?),
                    update: resolve(h, "drv_replace_rect_2d"),
                    prefer_rect: resolve(h, "drv_prefer_rect_2d"),
                    upload: resolve(h, "drv_upload_texture")?,
                    release: resolve(h, "drv_release_texture")?,
                    resize: resolve(h, "drv_resize")?,
                    readback: resolve(h, "drv_readback")?,
                },
            })
        }
    }
}

impl Device2d {
    /// One device per process. Resolve the 2D entry points
    /// independently of shader support.
    pub fn open() -> Option<Self> {
        let Plugin { start, init, api } = Adapter::detect().composition()?;
        if start(1, 1) == 0 {
            return None;
        }
        Self::checked(api, init() != 0)
    }

    /// Probe the selected Vulkan renderer on a worker thread.
    pub fn open_vulkan_2d(
        target: CompositionTarget,
        vertex: &[u32],
        fragment: &[u32],
    ) -> Option<Self> {
        let drv = target.driver()?;
        // Older drivers have a single uncached target.
        let resize = required(
            unsafe { resolve(&drv._handle, "drv_resize_2d_v1") }.or(drv.drv_resize),
            "drv_resize",
        )?;
        let readback = required(drv.drv_readback, "drv_readback")?;
        let upload = required(drv.drv_upload_texture, "drv_upload_texture")?;
        let release = required(drv.drv_release_texture, "drv_release_texture")?;
        let stop = drv.drv_deinit;
        let update = drv.drv_replace_rect;
        diagnostic!("starting drv_init(1,1) target={:x?}", target);
        if (drv.drv_init)(1, 1) == 0 {
            diagnostic!("drv_init(1,1) failed");
            return None;
        }
        diagnostic!("checking opened card");
        if !target.matches_opened(
            |name| unsafe { resolve(&drv._handle, name) },
            CompositionTarget::current,
        ) {
            target.explain_fallback();
            stop();
            return None;
        }
        diagnostic!("creating strip shaders");
        let Some(renderer) = strips::Strips::new(drv, vertex, fragment) else {
            stop();
            return None;
        };
        Self::checked(
            Functions {
                draw: Draw::Vulkan(renderer),
                replace: None,
                paints: None,
                stop,
                update,
                prefer_rect: None,
                upload,
                release,
                resize,
                readback,
            },
            true,
        )
    }

    pub fn uses_vulkan(&self) -> bool {
        matches!(self.api.draw, Draw::Vulkan(_))
    }

    /// Extra passes must use the context owning the retained textures.
    pub fn graphics(&self) -> Option<super::GpuDrv> {
        match &self.api.draw {
            Draw::Native(_) => Adapter::detect().graphics(),
            Draw::Vulkan(renderer) => {
                let mut driver = super::resolve_graphics(renderer.drv._handle)?;
                driver.spirv = true;
                Some(driver)
            }
        }
    }

    fn checked(api: Functions, ready: bool) -> Option<Self> {
        let mut dev = Self {
            api,
            width: 1,
            height: 1,
            paints: 0,
        };
        // Include a resize in the probe. It must preserve the viewport origin.
        if !ready {
            diagnostic!("drv_init_2d failed");
            return None;
        }
        diagnostic!("starting pixel probe");
        if !dev.resize(4, 2) || !dev.probe() {
            return None;
        }
        Some(dev)
    }

    /// Lazily prepare the additional modes. Old drivers remain eligible
    /// for the compositor but cannot receive an unsupported paint command.
    pub fn enable_paints(&mut self) -> bool {
        if self.paints == 0 {
            self.paints = self.api.paints.map_or(0, |start| start());
        }
        self.paints & 1 != 0
    }

    pub fn filtered_paints(&self) -> bool {
        self.paints & super::PAINT_FILTERED != 0
    }

    /// Check sampler coordinates, BGRA ordering and source-over including
    /// transparent, partially transparent and opaque texels. A one-channel
    /// unit difference is allowed for fixed-point rounding.
    fn probe(&mut self) -> bool {
        let bottom = [0xff406080; 8];
        let top = [
            0xffff0000, 0x8000ff00, 0x0000ffff, 0xff0000ff, 0x40000000, 0xc0ffffff, 0xffcc8030,
            0xff234567,
        ];
        diagnostic!("probe upload 4x2");
        let a = self.upload(1, &bottom, 4, 2);
        let b = self.upload(2, &top, 4, 2);
        let strips = [
            Strip {
                texture: a,
                first: 0,
                count: 4,
                mode: super::MODE_COPY,
            },
            Strip {
                texture: b,
                first: 4,
                count: 6,
                mode: super::MODE_OVER,
            },
        ];
        let vertices = [
            [-1., 1., 0., 0.],
            [1., 1., 1., 0.],
            [-1., -1., 0., 1.],
            [1., -1., 1., 1.],
            [-1., 1., 0., 0.],
            [1., 1., 1., 0.],
            [-1., 0., 0., 0.5],
            [1., 0., 1., 0.5],
            [-1., -1., 0., 1.],
            [1., -1., 1., 1.],
        ];
        let mut out = [0; 8];
        // Retain both textures across a resize. Every scaled sample must
        // still use the same nearest texel, including both sides of the strip seam.
        let mut scaled = [0; 32];
        if a == 0 || b == 0 {
            diagnostic!("probe upload failed bottom={} top={}", a, b);
        }
        diagnostic!("probe source-over and scale");
        let ok = a != 0
            && b != 0
            && self.render(&strips, &vertices, &mut out)
            && self.resize(8, 4)
            && self.render(&strips, &vertices, &mut scaled)
            && self.resize(4, 2);
        // A nonzero offset and unrelated surrounding source pixels catch
        // origin, stride, channel and accidental full-texture writes.
        if ok && self.supports_updates() {
            diagnostic!("probe partial upload");
            let mut source = [0xff112233; 8];
            source[6] = 0xff0a57b2;
            let mut expected = bottom;
            expected[5..7].copy_from_slice(&source[5..7]);
            let rect = super::Update2d {
                width: 4,
                height: 2,
                x: 1,
                y: 1,
                w: 2,
                h: 1,
            };
            let mut after = [0; 8];
            let replaced = self.replace_rect(a, &source, &rect);
            if !replaced {
                diagnostic!("probe drv_replace_rect failed");
            }
            if !replaced || !self.render(&strips[..1], &vertices[..4], &mut after) {
                self.api.update = None;
            } else if let Some(i) = (0..8).find(|&i| after[i] != expected[i]) {
                diagnostic!(
                    "probe patch pixel={} expected={:08x} actual={:08x}",
                    i,
                    expected[i],
                    after[i]
                );
                self.api.update = None;
            }
        }
        self.release(1);
        self.release(2);
        if !ok {
            return false;
        }
        if self.api.replace.is_none() && !self.supports_updates() {
            diagnostic!("no verified full upload");
            return false;
        }
        for (index, &pixel) in out.iter().chain(&scaled).enumerate() {
            let i = if index < 8 {
                index
            } else {
                let pos = index - 8;
                (pos / 16) * 4 + (pos % 8) / 2
            };
            let alpha = top[i] >> 24;
            let mut reference = 0u32;
            let mut wrong = false;
            for shift in [0, 8, 16, 24] {
                let src = if shift == 24 {
                    255
                } else {
                    (top[i] >> shift) & 255
                };
                let expected = (src * alpha + ((bottom[i] >> shift) & 255) * (255 - alpha)) / 255;
                reference |= expected << shift;
                wrong |= ((pixel >> shift) & 255).abs_diff(expected) > 1;
            }
            if wrong {
                let (stage, pos) = if index < 8 {
                    ("4x2", index)
                } else {
                    ("8x4", index - 8)
                };
                diagnostic!(
                    "probe {} pixel={} expected={:08x} actual={:08x}",
                    stage,
                    pos,
                    reference,
                    pixel
                );
                return false;
            }
        }
        true
    }

    pub fn resize(&mut self, w: u32, h: u32) -> bool {
        if self.width == w && self.height == h {
            return true;
        }
        if w == 0 || h == 0 || (self.api.resize)(w, h) == 0 {
            diagnostic!("resize {}x{} failed", w, h);
            return false;
        }
        self.width = w;
        self.height = h;
        true
    }

    pub fn supports_updates(&self) -> bool {
        self.api.update.is_some()
    }

    /// The backend knows its transfer overhead, packet size and row padding.
    /// Older modules keep the existing conservative 96 KiB / 25% policy.
    pub fn prefers_rect(&self, rect: &super::Update2d) -> bool {
        let Some(n) = rect.width.checked_mul(rect.height) else {
            return false;
        };
        if !self.supports_updates() || !rect.valid(n as usize) {
            return false;
        }
        if let Some(prefer) = self.api.prefer_rect {
            return prefer(rect.width, rect.height, rect.w, rect.h) == 1;
        }
        let count = rect.w * rect.h;
        count <= 24 * 1024 && count * 4 <= n
    }

    /// Queue a partial upload for the next render. A failed render invalidates
    /// the upload as well. Older drivers only support full replacement.
    pub fn replace_rect(&mut self, handle: u32, pixels: &[u32], rect: &super::Update2d) -> bool {
        handle != 0
            && rect.valid(pixels.len())
            && self.api.update.is_some_and(|update| unsafe {
                update(handle, pixels.as_ptr(), pixels.len() as u32, rect) != 0
            })
    }

    /// Replace the contents of a retained texture without reallocating its
    /// image or sampler view. The size must match the initial upload.
    pub fn replace(&mut self, handle: u32, pixels: &[u32], w: u32, h: u32) -> bool {
        let Some(count) = w.checked_mul(h) else {
            return false;
        };
        if handle == 0 || count == 0 || count as usize != pixels.len() || count > u32::MAX / 4 {
            return false;
        }
        match self.api.replace {
            Some(replace) => replace(handle, pixels.as_ptr().cast(), count * 4, w, h) == 0,
            None => strips::replace(self.api.update, handle, pixels, w, h),
        }
    }

    /// Keys identify retained textures. Release the old key before resizing.
    pub fn upload(&mut self, key: u32, pixels: &[u32], w: u32, h: u32) -> u32 {
        let Some(count) = w.checked_mul(h) else {
            return 0;
        };
        if count as usize != pixels.len() || count > u32::MAX / 4 {
            return 0;
        }
        (self.api.upload)(key, pixels.as_ptr().cast(), count * 4, w, h)
    }

    pub fn release(&mut self, key: u32) {
        (self.api.release)(key)
    }

    pub fn render(&mut self, strips: &[Strip], vertices: &[Vertex], out: &mut [u32]) -> bool {
        let Some(bytes) = self
            .width
            .checked_mul(self.height)
            .and_then(|n| n.checked_mul(4))
        else {
            diagnostic!("readback size overflow {}x{}", self.width, self.height);
            return false;
        };
        if out.len() != bytes as usize / 4
            || strips.is_empty()
            || strips.iter().any(|d| {
                d.mode > super::MODE_FILTERED
                    || (self.paints == 0 && d.mode > super::MODE_COPY)
                    || (d.mode == super::MODE_FILTERED && !self.filtered_paints())
            })
            || vertices.is_empty()
            || strips.len() > u32::MAX as usize
            || vertices.len() > u32::MAX as usize
        {
            diagnostic!(
                "invalid draw {}x{} strips={} vertices={} pixels={}",
                self.width,
                self.height,
                strips.len(),
                vertices.len(),
                out.len()
            );
            return false;
        }
        let drawn = match &self.api.draw {
            Draw::Vulkan(renderer) => renderer.draw(self.width, self.height, strips, vertices),
            Draw::Native(draw) => unsafe {
                draw(
                    strips.as_ptr(),
                    strips.len() as u32,
                    vertices.as_ptr(),
                    vertices.len() as u32,
                ) != 0
            },
        };
        if !drawn {
            diagnostic!(
                "draw {}x{} strips={} failed",
                self.width,
                self.height,
                strips.len()
            );
            return false;
        }
        let status = (self.api.readback)(out.as_mut_ptr().cast(), bytes);
        if status != 0 {
            diagnostic!(
                "readback {}x{} strips={} status={}",
                self.width,
                self.height,
                strips.len(),
                status
            );
        }
        status == 0
    }
}

impl Drop for Device2d {
    fn drop(&mut self) {
        (self.api.stop)();
    }
}
