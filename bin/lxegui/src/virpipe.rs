// SPDX-License-Identifier: MIT
//! Optional in-guest Mesa virpipe endpoint. Mesa owns the GL context and
//! produces Gallium packets. The native process owns the VirGL resources.
//! One active client at a time, vtest v0 only (no shared file descriptors).
use alloc::{collections::BTreeMap, vec, vec::Vec};
use anyos_std::net::LxeStream;
use libsyscall as gpu;
mod wire;
use wire::*;

type Result<T> = core::result::Result<T, &'static str>;
const TRACE: bool = option_env!("LXE_VIRGL_TRACE").is_some();

struct Resource {
    id: u32,
    target: u32,
    format: u32,
    bind: u32,
    w: u32,
    h: u32,
    slices: u32,
    last: u32,
}

impl Drop for Resource {
    fn drop(&mut self) {
        gpu::gpu_3d_resource_destroy(self.id);
    }
}

pub struct Server {
    listener: LxeStream,
    client: Option<LxeStream>,
    caps: [u32; 77],
    resources: BTreeMap<u32, Resource>,
    initialized: bool,
    display_closed: bool,
    input: Vec<u8>,
    output: Vec<u8>,
    sent: usize,
    stalls: u8,
    front: Vec<u8>,
}

fn append(out: &mut Vec<u8>, values: &[u32]) {
    for v in values {
        out.extend_from_slice(&v.to_le_bytes());
    }
}

impl Server {
    pub fn new() -> Result<Self> {
        let mut caps = gpu::gpu_3d_virgl_caps().ok_or("VirGL capset 1 unavailable")?;
        if !gpu::gpu_3d_isolated() {
            return Err("VirGL requires an isolated context");
        }
        caps[67] = caps[67].min(256);
        caps[71] = caps[71].min(8);
        let listener =
            LxeStream::listen("/tmp/.virgl_test").map_err(|_| "Mesa socket unavailable")?;
        if TRACE {
            anyos_std::println!("virpipe listening GLSL {}", caps[66]);
        }
        Ok(Self {
            listener,
            client: None,
            caps,
            resources: BTreeMap::new(),
            initialized: false,
            display_closed: false,
            input: Vec::new(),
            output: Vec::new(),
            sent: 0,
            stalls: 0,
            front: Vec::new(),
        })
    }

    pub fn display_closed(&mut self) {
        self.display_closed = self.client.is_some();
    }

    /// Keep X11 events flowing even when a client stops reading mid-frame.
    pub fn poll(&mut self, scratch: &mut [u8]) -> Result<bool> {
        if self.client.is_none() {
            self.client = self.listener.accept().map_err(|_| "Mesa accept failed")?;
            if self.client.is_none() {
                return Ok(false);
            }
            if TRACE {
                anyos_std::println!("virpipe accepted client");
            }
        }
        let mut busy = false;
        for _ in 0..64 {
            let Some(client) = self.client.as_ref() else {
                break;
            };
            if self.sent < self.output.len() {
                let written = client.write(&self.output[self.sent..]);
                if written == -11 || written == -4 {
                    break;
                }
                if written <= 0 {
                    return Err("Mesa write failed");
                }
                self.sent += written as usize;
                busy = true;
                continue;
            }
            self.output.clear();
            self.sent = 0;
            if let Some((op, size)) = frame(&self.input)? {
                let mut input = core::mem::take(&mut self.input);
                let body = &input[8..size];
                let words: Vec<u32> = body[..if op == PUT { 44 } else { body.len() }]
                    .chunks_exact(4)
                    .map(word)
                    .collect();
                if TRACE {
                    anyos_std::println!(
                        "virpipe op={} size={} {:?}",
                        op,
                        size,
                        &words[..words.len().min(12)]
                    );
                }
                self.handle(op, words, body.get(44..).unwrap_or(&[]))?;
                input.drain(..size);
                self.input = input;
            } else {
                let read = client.read(scratch);
                if read == -11
                    && self.display_closed
                    && self.resources.is_empty()
                    && self.input.is_empty()
                    && self.front.is_empty()
                {
                    // Mesa can retain an idle descriptor until process exit.
                    // Hand off only after XCloseDisplay, the final UNREF and
                    // all replies, and only if a replacement is waiting.
                    if let Some(next) = self.listener.accept().map_err(|_| "Mesa accept failed")? {
                        self.client = Some(next);
                        self.initialized = false;
                        self.display_closed = false;
                        self.stalls = 0;
                        continue;
                    }
                }
                if read == -11 || read == -4 {
                    break;
                }
                if read < 0 {
                    return Err("Mesa read failed");
                }
                if read == 0 {
                    self.client = None;
                    self.resources.clear();
                    if !self.input.is_empty() || !self.front.is_empty() {
                        return Err("truncated Mesa stream");
                    }
                    // Closing a splash display may tear down Gallium before
                    // another client in the same process tree reconnects.
                    self.initialized = false;
                    self.display_closed = false;
                    self.stalls = 0;
                    if TRACE {
                        anyos_std::println!("virpipe closed client");
                    }
                    break;
                }
                self.input.extend_from_slice(&scratch[..read as usize]);
            }
            busy = true;
        }
        if busy {
            self.stalls = 0;
        }
        if !busy && self.sent < self.output.len() && self.stalls < 4 {
            self.stalls += 1;
            // A full pipe means the peer must run before the next write.
            anyos_std::process::yield_cpu();
            return Ok(true);
        }
        Ok(busy)
    }

    fn handle(&mut self, op: u32, mut words: Vec<u32>, data: &[u8]) -> Result<()> {
        if !self.initialized && op != INIT {
            return Err("expected Mesa handshake");
        }
        if !self.front.is_empty() && op != WAIT {
            return Err("expected front-buffer fence");
        }
        match op {
            INIT if !self.initialized => self.initialized = true,
            9 | 10 => (), // v0 clients also send the corresponding legacy query.
            1 => {
                append(&mut self.output, &[309, 1]);
                append(&mut self.output, &self.caps);
            }
            WAIT => {
                if words[0] != 0 {
                    if !self.resources.contains_key(&words[0]) {
                        return Err("unknown fence");
                    }
                    gpu::gpu_3d_sync();
                }
                append(&mut self.output, &[1, WAIT, 0]);
                self.output.append(&mut self.front);
            }
            CREATE => {
                let [handle, target, format, bind, w, h, depth, array, last, samples] = words[..]
                else {
                    return Err("invalid resource description");
                };
                // Mesa's synthetic fence is an eight-byte buffer without a layer count.
                let layers = if target == 0 && array == 0 { 1 } else { array };
                let desc = [target, format, bind, w, h, depth, layers, last, samples];
                if handle == 0
                    || self.resources.contains_key(&handle)
                    || self.resources.len() >= 512
                    || !gpu::valid_resource_shape(&desc)
                {
                    return Err("unsupported VirGL resource");
                }
                let id = gpu::gpu_3d_resource_create_ext(&desc);
                if id == u32::MAX {
                    return Err("VirGL allocation failed");
                }
                self.resources.insert(
                    handle,
                    Resource {
                        id,
                        target,
                        format,
                        bind,
                        w,
                        h,
                        slices: if target == 3 { depth } else { layers },
                        last,
                    },
                );
            }
            UNREF => {
                self.resources
                    .remove(&words[0])
                    .ok_or("unknown VirGL release")?;
            }
            SUBMIT => {
                relocate(&mut words, |handle| {
                    self.resources.get(&handle).map(|r| r.id)
                })?;
                if gpu::gpu_3d_submit(&words) != 0 {
                    return Err("VirGL submit failed");
                }
            }
            GET | PUT => self.transfer(op, &words, data)?,
            _ => return Err("unexpected vtest operation"),
        }
        Ok(())
    }

    fn transfer(&mut self, op: u32, words: &[u32], data: &[u8]) -> Result<()> {
        let [handle, level, stride, _, x, y, z, w, h, d, size] = *words else {
            return Err("invalid transfer");
        };
        let res = self
            .resources
            .get(&handle)
            .ok_or("unknown transfer resource")?;
        if d != 1
            || size as usize > MAX_TRANSFER
            || !transfer_fits(
                [res.w, res.h, res.slices],
                res.last,
                res.target == 3,
                level,
                [x, y, z],
                [w, h, d],
            )
        {
            return Err("invalid transfer bounds");
        }
        let texel = gpu::virgl_texel_bytes(res.target, res.format)
            .ok_or("unsupported VirGL transfer format")?;
        let pitch = if h == 1 || stride == 0 {
            w * texel
        } else {
            stride
        };
        if pitch < w * texel || pitch.checked_mul(h) != Some(size) {
            return Err("invalid transfer pitch");
        }
        let full = level == 0 && z == 0 && res.w == w && res.h == h;
        let packed = full && pitch == w * texel;
        if op == PUT && (res.target == 0 || !packed) {
            // Inline writes include the actual mip level and texel offsets.
            // Pack only the requested rows so a sub-rectangle never requires
            // a read/modify/write of the entire texture.
            return upload_region(
                res.id,
                level,
                [x, y, z],
                [w, h],
                pitch,
                texel,
                data,
                |cmd| gpu::gpu_3d_submit(cmd) == 0,
            );
        }
        if level != 0 || z != 0 {
            return Err("unsupported layered VirGL readback");
        }
        let bytes = res.w * res.h * texel;
        if bytes > MAX_TRANSFER as u32 {
            return Err("VirGL transfer too large");
        }
        // Mesa waits for the display fence before it reads the image.
        let scanout = op == GET && res.bind & ((1 << 7) | (1 << 18)) != 0 && full;
        let result = if scanout {
            &mut self.front
        } else {
            &mut self.output
        };
        if op == GET {
            result.resize(size as usize, 0);
        }
        if packed {
            let rc = if op == GET {
                gpu::gpu_3d_surface_dma_read(res.id, result, w, h)
            } else {
                gpu::gpu_3d_surface_dma(res.id, data, w, h)
            };
            return if rc == 0 {
                Ok(())
            } else {
                Err("VirGL surface DMA failed")
            };
        }

        // A padded or cropped read has a different destination stride.
        let mut image = vec![0; bytes as usize];
        if gpu::gpu_3d_surface_dma_read(res.id, &mut image, res.w, res.h) != 0 {
            return Err("VirGL readback failed");
        }
        for row in 0..h {
            let src = (((y + row) * res.w + x) * texel) as usize;
            let dst = (row * pitch) as usize;
            let len = (w * texel) as usize;
            result[dst..dst + len].copy_from_slice(&image[src..src + len]);
        }
        Ok(())
    }
}
