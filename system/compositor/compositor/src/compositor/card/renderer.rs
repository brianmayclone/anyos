//! Keep the native path synchronous. Vulkan jobs own all their input so that
//! a late driver cannot touch a layer or the back buffer after a timeout.
#[cfg(feature = "desktop-proof")]
use crate::compositor::cost;
use super::Client;
use crate::compositor::glass::GraphicsProgram;
use alloc::vec::Vec;
use libgpu::{Device2d, Strip, Update2d, Vertex};

pub(crate) enum Renderer {
    Native(Device2d),
    Worker(Batch),
}

pub(crate) struct Batch {
    client: Client,
    size: (u32, u32),
    changes: Vec<Change>,
    failed: bool,
}

pub(super) enum Change {
    Upload(u32, u32, u32, Vec<u32>),
    Release(u32),
    Replace(u32, u32, u32, Vec<u32>),
    Patch(u32, Update2d, Vec<u32>),
}

pub(super) enum Job {
    Surface {
        size: (u32, u32),
        changes: Vec<Change>,
        strips: Vec<Strip>,
        vertices: Vec<Vertex>,
    },
    Blur {
        pixels: Vec<u32>,
        w: u32,
        h: u32,
        radius: u32,
    },
    Glass {
        scene: Vec<u32>,
        pixels: Vec<u32>,
        params: [f32; 12],
    },
}

fn copy<T: Copy>(source: &[T]) -> Option<Vec<T>> {
    let mut owned = Vec::new();
    owned.try_reserve_exact(source.len()).ok()?;
    owned.extend_from_slice(source);
    Some(owned)
}

fn count(w: u32, h: u32) -> Option<usize> {
    let n = w.checked_mul(h)?;
    (n != 0 && n <= u32::MAX / 4).then_some(n as usize)
}

impl Batch {
    fn push(&mut self, change: Change) -> bool {
        if self.failed || self.changes.try_reserve(1).is_err() {
            self.failed = true;
            return false;
        }
        self.changes.push(change);
        true
    }

    fn submit(&mut self, job: Job, target: &mut [u32]) -> bool {
        if self.failed {
            return false;
        }
        let Some(result) = self.client.call(job).filter(|v| v.len() == target.len()) else {
            // The worker might already have applied some of our changes.
            self.failed = true;
            return false;
        };
        target.copy_from_slice(&result);
        true
    }
}

impl Renderer {
    pub(crate) fn worker(client: Client) -> Self {
        Self::Worker(Batch {
            client,
            size: (0, 0),
            changes: Vec::new(),
            failed: false,
        })
    }

    pub(crate) fn uses_vulkan(&self) -> bool {
        matches!(self, Self::Worker(_))
    }

    pub(crate) fn glass_ready(&self) -> bool {
        matches!(self, Self::Worker(batch) if batch.client.link.glass_ready.load(core::sync::atomic::Ordering::Relaxed))
    }

    pub(crate) fn begin(&mut self) {
        if let Self::Worker(batch) = self {
            batch.client.begin();
        }
    }

    pub(crate) fn resize(&mut self, w: u32, h: u32) -> bool {
        match self {
            Self::Native(device) => device.resize(w, h),
            Self::Worker(batch) => {
                batch.size = (w, h);
                !batch.failed && count(w, h).is_some()
            }
        }
    }

    pub(crate) fn release(&mut self, key: u32) {
        match self {
            Self::Native(device) => device.release(key),
            Self::Worker(batch) => {
                // release has no error return. A failed enqueue rejects the batch.
                batch.push(Change::Release(key));
            }
        }
    }

    pub(crate) fn upload(&mut self, key: u32, pixels: &[u32], w: u32, h: u32) -> u32 {
        match self {
            Self::Native(device) => device.upload(key, pixels, w, h),
            Self::Worker(batch) => {
                // Keys 1 and 2 belong to glass. The scene uses the key as its
                // logical handle; only the worker sees the physical handle.
                if key >= 3
                    && count(w, h) == Some(pixels.len())
                    && copy(pixels).is_some_and(|p| batch.push(Change::Upload(key, w, h, p)))
                {
                    key
                } else {
                    0
                }
            }
        }
    }

    pub(crate) fn replace(&mut self, key: u32, pixels: &[u32], w: u32, h: u32) -> bool {
        match self {
            Self::Native(device) => device.replace(key, pixels, w, h),
            Self::Worker(batch) => {
                count(w, h) == Some(pixels.len())
                    && copy(pixels).is_some_and(|p| batch.push(Change::Replace(key, w, h, p)))
            }
        }
    }

    pub(crate) fn prefers_rect(&self, rect: &Update2d) -> bool {
        match self {
            Self::Native(device) => device.prefers_rect(rect),
            // Send only changed rows across the thread boundary. The worker
            // independently asks the driver how to transfer them to the GPU.
            Self::Worker(_) => rect.w < rect.width || rect.h < rect.height,
        }
    }

    pub(crate) fn replace_rect(&mut self, key: u32, pixels: &[u32], rect: &Update2d) -> bool {
        let batch = match self {
            Self::Native(device) => return device.replace_rect(key, pixels, rect),
            Self::Worker(batch) => batch,
        };
        let mut patch = Vec::new();
        if !rect.valid(pixels.len()) || patch.try_reserve_exact((rect.w * rect.h) as usize).is_err()
        {
            return false;
        }
        for y in rect.y..rect.y + rect.h {
            let at = (y * rect.width + rect.x) as usize;
            patch.extend_from_slice(&pixels[at..at + rect.w as usize]);
        }
        batch.push(Change::Patch(key, *rect, patch))
    }

    pub(crate) fn render(
        &mut self,
        strips: &[Strip],
        vertices: &[Vertex],
        out: &mut [u32],
    ) -> bool {
        match self {
            Self::Native(device) => device.render(strips, vertices, out),
            Self::Worker(batch) => {
                if count(batch.size.0, batch.size.1) != Some(out.len()) {
                    return false;
                }
                let (Some(strips), Some(vertices)) = (copy(strips), copy(vertices)) else {
                    return false;
                };
                let job = Job::Surface {
                    size: batch.size,
                    changes: core::mem::take(&mut batch.changes),
                    strips,
                    vertices,
                };
                batch.submit(job, out)
            }
        }
    }

    /// Input and output cover the same full-resolution capture. A failed
    /// job leaves the original pixels available to the CPU filter.
    pub(crate) fn blur(&mut self, pixels: &mut [u32], w: u32, h: u32, radius: u32) -> bool {
        let Self::Worker(batch) = self else {
            return false;
        };
        if count(w, h) != Some(pixels.len()) || radius == 0 {
            return false;
        }
        let half = radius >= 8 && pixels.len() >= 240_000;
        if radius > if half { 64 } else { 32 } {
            return false;
        }
        let Some(input) = copy(pixels) else {
            return false;
        };
        batch.submit(
            Job::Blur {
                pixels: input,
                w,
                h,
                radius,
            },
            pixels,
        )
    }

    pub(crate) fn glass(&mut self, scene: &[u32], pixels: &mut [u32], params: &[f32; 12]) -> bool {
        let Self::Worker(batch) = self else {
            return false;
        };
        if count(params[0] as u32, params[1] as u32) != Some(pixels.len())
            || scene.len() != pixels.len()
        {
            return false;
        }
        let (Some(scene), Some(frost)) = (copy(scene), copy(pixels)) else {
            return false;
        };
        batch.submit(
            Job::Glass {
                scene,
                pixels: frost,
                params: *params,
            },
            pixels,
        )
    }
}

struct Texture {
    key: u32,
    handle: u32,
    size: (u32, u32),
    // Keep the original upload for the full-stride Update2d ABI and the
    // full replacement fallback when partial transfers are unavailable.
    pixels: Vec<u32>,
}

pub(super) struct Context {
    // Fields drop in declaration order. Destroy shaders before the driver.
    filters: [Option<GraphicsProgram>; 5],
    glass: Option<GraphicsProgram>,
    device: Device2d,
    textures: Vec<Texture>,
}

impl Context {
    pub(super) fn new(device: Device2d) -> Self {
        Self {
            filters: core::array::from_fn(|_| None),
            glass: None,
            device,
            textures: Vec::new(),
        }
    }

    pub(super) fn probe_glass(&mut self) -> bool {
        self.glass = GraphicsProgram::probe(&mut self.device);
        self.glass.is_some()
    }

    pub(super) fn clear_textures(&mut self) {
        for t in self.textures.drain(..) {
            self.device.release(t.key);
        }
    }

    fn apply(&mut self, change: Change) -> Option<()> {
        #[cfg(feature = "desktop-proof")]
        match &change { Change::Upload(..) => &cost::UPLOADS, Change::Release(..) => &cost::RELEASES, _ => &cost::PATCHES }.add(1);
        match change {
            Change::Upload(key, w, h, pixels) => {
                if self.textures.iter().any(|t| t.key == key) {
                    return None;
                }
                self.textures.try_reserve(1).ok()?;
                let handle = self.device.upload(key, &pixels, w, h);
                if handle == 0 {
                    return None;
                }
                self.textures.push(Texture {
                    key,
                    handle,
                    size: (w, h),
                    pixels,
                });
            }
            Change::Release(key) => {
                let i = self.textures.iter().position(|t| t.key == key)?;
                self.device.release(key);
                self.textures.swap_remove(i);
            }
            Change::Replace(key, w, h, pixels) => {
                let t = self
                    .textures
                    .iter_mut()
                    .find(|t| t.key == key && t.size == (w, h))?;
                self.device.replace(t.handle, &pixels, w, h).then_some(())?;
                t.pixels = pixels;
            }
            Change::Patch(key, rect, patch) => {
                let t = self
                    .textures
                    .iter_mut()
                    .find(|t| t.key == key && t.size == (rect.width, rect.height))?;
                if !rect.valid(t.pixels.len()) || patch.len() != (rect.w * rect.h) as usize {
                    return None;
                }
                for (y, row) in (rect.y..rect.y + rect.h).zip(patch.chunks_exact(rect.w as usize)) {
                    let at = (y * rect.width + rect.x) as usize;
                    t.pixels[at..at + row.len()].copy_from_slice(row);
                }
                let ok = if self.device.prefers_rect(&rect) {
                    self.device.replace_rect(t.handle, &t.pixels, &rect)
                } else {
                    self.device
                        .replace(t.handle, &t.pixels, rect.width, rect.height)
                };
                ok.then_some(())?;
            }
        }
        Some(())
    }

    pub(super) fn execute(&mut self, job: Job) -> Option<Vec<u32>> {
        #[cfg(feature = "desktop-proof")]
        let _worker = cost::WORK_MS.start();
        #[cfg(feature = "desktop-proof")]
        let _filter = (!matches!(&job, Job::Surface { .. })).then(|| { cost::FILTERS.add(1); cost::FILTER_MS.start() });
        match job {
            Job::Surface {
                size: (w, h),
                changes,
                mut strips,
                vertices,
            } => {
                let n = count(w, h)?;
                let mut out = Vec::new();
                out.try_reserve_exact(n).ok()?;
                out.resize(n, 0);
                #[cfg(feature = "desktop-proof")]
                let apply = cost::APPLY_MS.start();
                for change in changes {
                    self.apply(change)?;
                }
                #[cfg(feature = "desktop-proof")]
                drop(apply);
                for strip in &mut strips {
                    strip.texture = self
                        .textures
                        .iter()
                        .find(|t| t.key == strip.texture)?
                        .handle;
                }
                #[cfg(feature = "desktop-proof")]
                let resize = cost::RESIZE_MS.start();
                self.device.resize(w, h).then_some(())?;
                #[cfg(feature = "desktop-proof")]
                drop(resize);
                #[cfg(feature = "desktop-proof")]
                let _draw = cost::DRAW_MS.start();
                self.device
                    .render(&strips, &vertices, &mut out)
                    .then_some(out)
            }
            Job::Blur {
                mut pixels,
                w,
                h,
                radius,
            } => GraphicsProgram::blur(
                &mut self.filters,
                &mut self.device,
                &mut pixels,
                w,
                h,
                radius,
            )
            .then_some(pixels),
            Job::Glass {
                scene,
                mut pixels,
                params,
            } => self
                .glass
                .as_ref()?
                .render(&mut self.device, &scene, &mut pixels, &params)
                .then_some(pixels),
        }
    }
}
