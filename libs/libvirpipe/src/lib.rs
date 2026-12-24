// SPDX-License-Identifier: MIT
//! Optional in-guest Mesa virpipe endpoint. Mesa owns the GL context and
//! produces Gallium packets. The native process owns the VirGL resources.
//! Each vtest v0/v2 stream has its own resource handles and VirGL subcontexts.
#![no_std]
extern crate alloc;
use alloc::{collections::BTreeMap, vec, vec::Vec};
use anyos_std::{fs, net::{LxeMapping, LxeStream}};
use libsyscall as gpu;
mod wire;
use wire::*;

type Result<T> = core::result::Result<T, &'static str>;
const TRACE: bool = option_env!("LXE_VIRGL_TRACE").is_some();

struct Resource {
    charge: u32,
    id: u32,
    target: u32,
    format: u32,
    bind: u32,
    w: u32,
    h: u32,
    slices: u32,
    last: u32,
    shared: Option<(u32, u32)>,
    mapped: Option<LxeMapping>,
    persistent: Vec<u8>,
}

impl Drop for Resource {
    fn drop(&mut self) {
        if let Some((fd, _)) = self.shared.take() {
            fs::close(fd);
        }
        gpu::gpu_3d_resource_destroy(self.id);
    }
}

pub struct Server {
    listener: LxeStream,
    caps: Caps,
    clients: Vec<Client<LxeStream>>,
}

// A Chromium GPU process may probe GL while the toolkit keeps its Mesa
// descriptor open. Never wait for an unrelated X11 display to disconnect.
const MAX_CLIENTS: u8 = 8;
// Large scenes keep many mip chains resident. Bound aggregate mappings per
// stream separately from the 64 MiB limit on individual shared objects.
const SHARED_BUDGET: u64 = 512 << 20;

struct Client<T> {
    client: T,
    slot: u8,
    contexts: alloc::collections::BTreeSet<u32>,
    queries: Queries,
    closed: bool,
    resources: BTreeMap<u32, Resource>,
    budget: ResourceBudget,
    initialized: bool,
    shared: bool,
    small_mappings: bool,
    blob: Option<Blob>,
    publish: Option<u32>,
    input: Vec<u8>,
    decoded: Vec<u32>,
    output: Vec<u8>,
    sent: usize,
    stalls: u8,
    front: DisplayReply,
    inline: InlineUpload,
    upload: Vec<u8>,
    bands: Option<Bands>,
}

fn append(out: &mut Vec<u8>, values: &[u32]) {
    for v in values {
        out.extend_from_slice(&v.to_le_bytes());
    }
}

fn capabilities() -> Result<Caps> {
    let caps = gpu::gpu_3d_virgl_caps().ok_or("VirGL capset 1 unavailable")?;
    if !gpu::gpu_3d_isolated() {
        return Err("VirGL requires an isolated context");
    }
    let mut extended = [0; 512];
    let n = gpu::gpu_3d_virgl_caps2(&mut extended);
    if TRACE {
        anyos_std::println!(
            "virpipe raw flags={:#x} 3d={} cube={} layers={} feature={}",
            extended[98],
            extended[122],
            extended[123],
            extended[67],
            extended[139]
        );
    }
    let mut caps = Caps::new(caps, &mut extended[..n]);
    caps.submit_words = submit_limit(gpu::gpu_3d_virgl_submit_words());
    Ok(caps)
}

pub trait Stream {
    fn read(&self, out: &mut [u8]) -> i32;
    fn write(&self, data: &[u8]) -> i32;
    fn supports_buffers(&self) -> bool {
        false
    }
    fn supports_mappings(&self) -> bool { false }
    fn share_mapping(&self, _bytes: usize) -> core::result::Result<LxeMapping, i32> { Err(-22) }
    fn share_buffer(&self, _bytes: usize) -> core::result::Result<u32, i32> {
        Err(-22)
    }
}

impl Stream for LxeStream {
    fn read(&self, out: &mut [u8]) -> i32 {
        self.read(out)
    }
    fn write(&self, data: &[u8]) -> i32 {
        self.write(data)
    }
    fn supports_buffers(&self) -> bool {
        self.supports_buffers()
    }
    fn supports_mappings(&self) -> bool {
        self.supports_mappings()
    }
    fn share_mapping(&self, bytes: usize) -> core::result::Result<LxeMapping, i32> {
        self.share_mapping(bytes)
    }
    fn share_buffer(&self, bytes: usize) -> core::result::Result<u32, i32> {
        self.share_buffer(bytes)
    }
}

/// One isolated native context and stream, without an endpoint listener.
pub struct Session<T> {
    client: Client<T>,
    caps: Caps,
}

impl<T: Stream> Session<T> {
    pub fn new(stream: T) -> Result<Self> {
        let caps = capabilities()?;
        Ok(Self {
            client: Client::new(1, stream, caps.submit_words),
            caps,
        })
    }

    pub fn poll(&mut self, scratch: &mut [u8]) -> Result<bool> {
        self.client.poll(scratch, &self.caps)
    }
}

impl Server {
    pub fn new() -> Result<Self> {
        let caps = capabilities()?;
        let listener =
            LxeStream::listen("/tmp/.virgl_test").map_err(|_| "Mesa socket unavailable")?;
        if TRACE {
            anyos_std::println!(
                "virpipe listening GLSL {} caps2={} bytes",
                caps.legacy[66],
                caps.extended.len().saturating_sub(8)
            );
        }
        Ok(Self {
            listener,
            caps,
            clients: Vec::new(),
        })
    }

    pub fn poll(&mut self, scratch: &mut [u8]) -> Result<bool> {
        if let Some(slot) = (1..=MAX_CLIENTS).find(|s| !self.clients.iter().any(|c| c.slot == *s)) {
            if let Some(client) = self.listener.accept().map_err(|_| "Mesa accept failed")? {
                if TRACE {
                    anyos_std::println!("virpipe accepted client {}", slot);
                }
                self.clients
                    .push(Client::new(slot, client, self.caps.submit_words));
            }
        }
        let mut busy = false;
        self.clients.retain_mut(|client| {
            match client.poll(scratch, &self.caps) {
                Ok(work) => busy |= work,
                Err(reason) => {
                    anyos_std::println!("virpipe: closed client {} ({})", client.slot, reason);
                    return false;
                }
            }
            !client.closed
        });
        Ok(busy)
    }
}

impl<T> Drop for Client<T> {
    fn drop(&mut self) {
        for &id in &self.contexts {
            gpu::gpu_3d_submit(&[1 << 16 | 30, id]);
        }
    }
}

impl<T: Stream> Client<T> {
    fn new(slot: u8, client: T, submit_words: usize) -> Self {
        Self {
            client,
            slot,
            closed: false,
            contexts: alloc::collections::BTreeSet::new(),
            queries: Queries::new(),
            resources: BTreeMap::new(),
            budget: ResourceBudget::default(),
            initialized: false,
            shared: false,
            small_mappings: false,
            blob: None,
            publish: None,
            input: Vec::new(),
            decoded: Vec::new(),
            output: Vec::new(),
            sent: 0,
            stalls: 0,
            front: DisplayReply::default(),
            inline: InlineUpload::new(submit_words),
            upload: Vec::new(),
            bands: None,
        }
    }

    fn poll(&mut self, scratch: &mut [u8], caps: &Caps) -> Result<bool> {
        let mut busy = false;
        for _ in 0..64 {
            let client = &self.client;
            let header = self.sent < self.output.len();
            let reply = if header {
                &self.output[self.sent..]
            } else {
                self.front.remaining()
            };
            if !reply.is_empty() {
                let written = client.write(reply);
                if written == -11 || written == -4 {
                    break;
                }
                if written <= 0 || written as usize > reply.len() {
                    return Err("Mesa write failed");
                }
                if header {
                    self.sent += written as usize;
                } else {
                    self.front.advance(written as usize);
                }
                busy = true;
                continue;
            }
            // The client consumes the response words with read(), then
            // calls recvmsg() for exactly one byte carrying the shared FD.
            if let Some(handle) = self.publish.take() {
                let res = self
                    .resources
                    .get_mut(&handle)
                    .ok_or("missing shared allocation")?;
                let fd = client
                    .share_buffer(res.w as usize)
                    .map_err(|_| "blob descriptor failed")?;
                res.shared = Some((fd, res.w));
            }
            self.output.clear();
            self.sent = 0;
            if self.bands.is_none() {
                self.bands = Bands::begin(&self.input)?;
                if self.bands.is_some() {
                    self.input.drain(..Bands::HEADER);
                }
            }
            let ready = match &mut self.bands {
                Some(bands) => match bands.next(self.input.len()) {
                    Some((band, size)) => {
                        if bands.done() {
                            self.bands = None;
                        }
                        let mut input = core::mem::take(&mut self.input);
                        self.handle(PUT, &mut band.to_vec(), &input[..size], caps)?;
                        input.drain(..size);
                        self.input = input;
                        busy = true;
                        continue;
                    }
                    None => None,
                },
                None => frame(&self.input)?,
            };
            if let Some((op, size)) = ready {
                let mut input = core::mem::take(&mut self.input);
                let body = &input[8..size];
                // A draw stream can exceed 256 KiB. Reuse its aligned
                // allocation across frames, even between short fence requests.
                let mut words = core::mem::take(&mut self.decoded);
                words.clear();
                let header = &body[..if op == PUT { 44 } else { body.len() }];
                words.extend(header.chunks_exact(4).map(word));
                if TRACE {
                    anyos_std::println!(
                        "virpipe op={} size={} {:?}",
                        op,
                        size,
                        &words[..words.len().min(12)]
                    );
                }
                self.handle(op, &mut words, body.get(44..).unwrap_or(&[]), caps)?;
                self.decoded = words;
                input.drain(..size);
                self.input = input;
            } else {
                let read = client.read(scratch);
                if read == -11 || read == -4 {
                    break;
                }
                if read < 0 {
                    return Err("Mesa read failed");
                }
                if read == 0 {
                    self.closed = true;
                    if !self.input.is_empty() || self.bands.is_some() || self.front.waiting() || self.blob.is_some() {
                        return Err("truncated Mesa stream");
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
        if !busy
            && (self.sent < self.output.len() || !self.front.remaining().is_empty())
            && self.stalls < 4
        {
            self.stalls += 1;
            // A full pipe means the peer must run before the next write.
            anyos_std::process::yield_cpu();
            return Ok(true);
        }
        Ok(busy)
    }

    fn handle(&mut self, op: u32, words: &mut [u32], data: &[u8], caps: &Caps) -> Result<()> {
        if !self.initialized && op != INIT {
            return Err("expected Mesa handshake");
        }
        if self.front.waiting() && op != WAIT {
            return Err("expected front-buffer fence");
        }
        if self.blob.is_some() && op != CREATE_BLOB {
            return Err("unmatched blob allocation");
        }
        self.front.request(op, words);
        match op {
            INIT if !self.initialized => self.initialized = true,
            PING => {
                if self.client.supports_buffers() {
                    append(&mut self.output, &[0, PING]);
                }
            }
            VERSION if self.resources.is_empty() => {
                self.shared = words[0] >= 2 && self.client.supports_buffers();
                self.small_mappings = self.shared && self.client.supports_mappings();
                append(
                    &mut self.output,
                    &[1, VERSION, if self.shared { 2 } else { 0 }],
                );
            }
            9 => caps.reply(&mut self.output, self.shared),
            1 => {
                append(&mut self.output, &[309, 1]);
                append(&mut self.output, &caps.legacy);
            }
            WAIT => {
                if words[0] != 0 {
                    if !self.resources.contains_key(&words[0]) {
                        return Err("unknown fence");
                    }
                    gpu::gpu_3d_sync();
                }
                append(&mut self.output, &[1, WAIT, 0]);
                self.front.release();
            }
            CREATE | CREATE2 if self.shared == (op == CREATE2) => {
                let bytes = words.get(10).copied().unwrap_or(0);
                let [handle, target, format, bind, w, h, depth, array, last, samples] = words[..10]
                else {
                    return Err("invalid resource description");
                };
                // Mesa's synthetic fence is an eight-byte buffer without a layer count.
                let layers = if target == 0 && array == 0 { 1 } else { array };
                let desc = [target, format, bind, w, h, depth, layers, last, samples];
                let mapped = self.small_mappings && small_mapping(&desc, bytes);
                let charge = if mapped {
                    mapped_charge()
                } else {
                    resource_charge(self.shared && bytes != 0, &desc)
                };
                let reject = if !shared_size_fits(target, bytes) {
                    Some("shared resource too large")
                } else if !self.can_share(bytes) {
                    Some("shared resource budget exceeded")
                } else if handle == 0 {
                    Some("zero VirGL resource handle")
                } else if self.resources.contains_key(&handle) {
                    Some("duplicate VirGL resource handle")
                } else if !gpu::valid_resource_shape(&desc) {
                    Some("invalid VirGL resource shape")
                } else if !self.budget.fits(charge) {
                    Some("VirGL resource budget exceeded")
                } else {
                    None
                };
                if let Some(reason) = reject {
                    anyos_std::println!(
                        "virpipe: rejected resource handle={} live={} units={} charge={} shared={} bytes={} desc={:?}",
                        handle, self.resources.len(), self.budget.used(), charge, self.shared, bytes, desc
                    );
                    return Err(reason);
                }
                let id = gpu::gpu_3d_resource_create_ext(&desc);
                if id == u32::MAX {
                    return Err("VirGL allocation failed");
                }
                let mut resource = Resource {
                    charge,
                    id,
                    target,
                    format,
                    bind,
                    w,
                    h,
                    slices: if target == 3 { depth } else { layers },
                    last,
                    shared: None,
                    mapped: None,
                    persistent: Vec::new(),
                };
                if mapped {
                    resource.mapped = Some(self.client.share_mapping(bytes as usize)
                        .map_err(|_| "VirGL shared mapping failed")?);
                } else if bytes != 0 {
                    let fd = self
                        .client
                        .share_buffer(bytes as usize)
                        .map_err(|_| "VirGL shared descriptor failed")?;
                    resource.shared = Some((fd, bytes));
                }
                self.resources.insert(handle, resource);
                self.budget.record(charge);
            }
            UNREF => {
                let released = self.resources
                    .remove(&words[0])
                    .ok_or("unknown VirGL release")?;
                self.budget.release(released.charge);
                self.queries.remove(&released.id);
            }
            SUBMIT if self.shared && caps.storage && words[0] == (11 << 16 | 48) => {
                self.blob = Some(Blob::parse(words)?);
            }
            CREATE_BLOB if self.shared && caps.storage => {
                let blob = self
                    .blob
                    .take()
                    .filter(|b| b.matches(words))
                    .ok_or("invalid blob request")?;
                let used: usize = self.resources.values().map(|r| r.persistent.len()).sum();
                if !self.budget.fits(FULL_CHARGE)
                    || blob.bytes as usize > MAX_TRANSFER.saturating_sub(used)
                    || !self.can_share(blob.bytes)
                {
                    return Err("persistent buffer budget exceeded");
                }
                let handle = self
                    .resources
                    .keys()
                    .next_back()
                    .copied()
                    .unwrap_or(0)
                    .checked_add(1)
                    .ok_or("blob handle exhausted")?;
                // vtest blobs use Gallium format numbering. PIPE_BUFFER is byte-addressed.
                let desc = [0, 64, blob.bind, blob.bytes, 1, 1, 1, 0, 0];
                let id = gpu::gpu_3d_resource_create_ext(&desc);
                if id == u32::MAX {
                    return Err("persistent allocation failed");
                }
                self.resources.insert(
                    handle,
                    Resource {
                        charge: FULL_CHARGE,
                        id,
                        target: 0,
                        format: 64,
                        bind: blob.bind,
                        w: blob.bytes,
                        h: 1,
                        slices: 1,
                        last: 0,
                        shared: None,
                        mapped: None,
                        persistent: vec![0; blob.bytes as usize],
                    },
                );
                self.budget.record(FULL_CHARGE);
                append(&mut self.output, &[1, CREATE_BLOB, handle]);
                self.publish = Some(handle);
            }
            SUBMIT => {
                relocate(words, caps.submit_words, |handle| {
                    self.resources.get(&handle).map(|r| r.id)
                })?;
                scope_contexts(words, self.slot, &mut self.contexts)?;
                track_queries(words, &mut self.queries);
                for res in self
                    .resources
                    .values_mut()
                    .filter(|r| !r.persistent.is_empty())
                {
                    res.upload_mapping()?;
                }
                submit_batch(words, caps.submit_words, |chunk| {
                    gpu::gpu_3d_submit(chunk) == 0
                })?;
                for res in self.resources.values().filter(|r| !r.persistent.is_empty()) {
                    res.publish_mapping()?;
                }
            }
            GET | PUT if !self.shared => self.transfer(op, words, data)?,
            GET2 | PUT2 if self.shared => self.transfer_shared(op, words)?,

            _ => return Err("unexpected vtest operation"),
        }
        Ok(())
    }

    fn can_share(&self, bytes: u32) -> bool {
        if bytes == 0 { return true; }
        let used: u64 = self
            .resources
            .values()
            .filter_map(|r| r.capacity().map(u64::from))
            .sum();
        used + u64::from(bytes) <= SHARED_BUDGET
    }

    fn transfer_shared(&mut self, op: u32, words: &[u32]) -> Result<()> {
        let [id, level, x, y, z, w, h, d, size, offset] = *words else {
            return Err("short shared transfer");
        };
        let res = self.resources.get(&id).ok_or("unknown shared resource")?;
        let capacity = res.capacity().ok_or("missing shared buffer")?;
        let (cols, rows, texel) = match bc_bytes(res.target, res.format) {
            Some(bytes) if op == PUT2 => (w.div_ceil(4), h.div_ceil(4), bytes),
            _ => (
                w,
                h,
                gpu::virgl_texel_bytes(res.target, res.format).ok_or_else(|| {
                    anyos_std::println!(
                        "virpipe: unsupported transfer format={} target={} {}x{} bytes={} live={}",
                        res.format, res.target, w, h, size, self.resources.len()
                    );
                    "unsupported VirGL transfer format"
                })?,
            ),
        };
        let size = if op == GET2
            && res.bind & ((1 << 7) | (1 << 18)) != 0
            && level == 0
            && z == 0
            && d == 1
            && h > 1
        {
            display_read_size(res.w, texel, [x, y], h, offset, size).unwrap_or(size)
        } else {
            size
        };
        let (pitch, layer, row_bytes, span) = if d == 1 {
            let (pitch, row, span) =
                shared_rows(capacity, offset, size, cols, rows, texel).ok_or("invalid shared range")?;
            (pitch, 0, row, span)
        } else {
            if op != PUT2 || res.target != 3 || level >= 32 || bc_bytes(res.target, res.format).is_some() {
                return Err("unsupported shared volume");
            }
            let mip = [(res.w >> level).max(1), (res.h >> level).max(1)];
            let (pitch, layer, span) =
                shared_volume(capacity, offset, size, [w, h, d], mip, texel)
                    .ok_or("invalid shared volume")?;
            (pitch, layer, w * texel, span)
        };
        let args = [id, level, pitch, layer, x, y, z, w, h, d, size];
        if op == PUT2 {
            let mut data = core::mem::take(&mut self.upload);
            data.resize(size as usize, 0);
            if !res.read_at(offset, &mut data[..span as usize]) {
                return Err("shared upload failed");
            }
            self.transfer(PUT, &args, &data)?;
            // Retain small streaming buffers, not large one-off textures.
            if data.capacity() <= 1024 * 1024 {
                self.upload = data;
            }
        } else {
            self.transfer(GET, &args, &[])?;
            let res = self.resources.get(&id).ok_or("missing shared resource")?;
            let bytes = &mut self.output;
            if bytes.len() != size as usize {
                return Err("unexpected shared download size");
            }
            if pitch == row_bytes {
                if !res.write_at(offset, bytes) {
                    return Err("shared download failed");
                }
            } else {
                // A cropped read must not overwrite neighbouring texels.
                for (y, row) in bytes.chunks_exact(pitch as usize).enumerate() {
                    let pos = offset + y as u32 * pitch;
                    if !res.write_at(pos, &row[..row_bytes as usize]) {
                        return Err("shared row download failed");
                    }
                }
            }
            bytes.clear();
        }
        Ok(())
    }

    fn transfer(&mut self, op: u32, words: &[u32], data: &[u8]) -> Result<()> {
        let [handle, level, stride, layer, x, y, z, w, h, d, size] = *words else {
            return Err("invalid transfer");
        };
        let res = self
            .resources
            .get(&handle)
            .ok_or("unknown transfer resource")?;
        if (d != 1 && (op != PUT || res.target != 3))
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
            if TRACE {
                anyos_std::println!(
                    "virpipe: rejected transfer op={} target={} format={} extent={}x{}x{} last={} request={:?}",
                    op, res.target, res.format, res.w, res.h, res.slices, res.last, words
                );
            }
            return Err("invalid transfer bounds");
        }
        // The host looks at pending queries only on request or when a fence
        // completes. Mesa polls the result by reading, without either.
        if op == GET {
            if let Some(&(context, query)) = self.queries.get(&res.id) {
                gpu::gpu_3d_submit(&query_result(context, query));
            }
        }
        if let Some(bytes) = bc_bytes(res.target, res.format) {
            if op != PUT || d != 1
                || (w % 4 != 0 && x + w != (res.w >> level).max(1))
                || (h % 4 != 0 && y + h != (res.h >> level).max(1))
            {
                return Err("unsupported compressed texture region");
            }
            let pitch = if stride == 0 {
                w.div_ceil(4) * bytes
            } else {
                stride
            };
            return self.inline.upload_blocks(
                res.id,
                level,
                [x, y, z],
                [w, h],
                pitch,
                bytes,
                4,
                data,
                |cmd| gpu::gpu_3d_submit(cmd) == 0,
            );
        }
        let texel = gpu::virgl_texel_bytes(res.target, res.format)
            .ok_or("unsupported VirGL transfer format")?;
        let pitch = if h == 1 || stride == 0 {
            w * texel
        } else {
            stride
        };
        if d > 1 {
            if size as usize != data.len() {
                return Err("invalid volume size");
            }
            return self.inline.upload_volume(
                res.id, level, [x, y, z], [w, h, d], pitch, layer, texel, data,
                |cmd| gpu::gpu_3d_submit(cmd) == 0,
            );
        }
        if pitch < w * texel || pitch.checked_mul(h) != Some(size) {
            return Err("invalid transfer pitch");
        }
        let full = level == 0 && z == 0 && res.w == w && res.h == h;
        let packed = full && pitch == w * texel;
        if op == PUT && (res.target == 0 || !packed) {
            // Inline writes include the actual mip level and texel offsets.
            // Pack only the requested rows so a sub-rectangle never requires
            // a read/modify/write of the entire texture.
            return self.inline.upload_blocks(
                res.id,
                level,
                [x, y, z],
                [w, h],
                pitch,
                texel,
                1,
                data,
                |cmd| gpu::gpu_3d_submit(cmd) == 0,
            );
        }
        if level != 0 || z != 0 {
            // Native surface DMA reads only level zero, layer zero. Stage
            // exactly one validated rectangle in the same isolated context.
            let desc = [2, res.format, 1 << 3, w, h, 1, 1, 0, 0];
            if op != GET || !self.budget.fits(FULL_CHARGE)
                || !gpu::valid_resource_shape(&desc)
            {
                return Err("invalid VirGL layer transfer");
            }
            self.output.resize(size as usize, 0);
            let scratch = gpu::gpu_3d_resource_create_ext(&desc);
            if scratch == u32::MAX {
                return Err("VirGL layer allocation failed");
            }
            // VIRGL_CCMD_RESOURCE_COPY_REGION, destination then source box.
            let cmd = [13 << 16 | 17, scratch, 0, 0, 0, 0,
                       res.id, level, x, y, z, w, h, 1];
            let row = (w * texel) as usize;
            let packed_size = row * h as usize;
            let read = gpu::gpu_3d_submit(&cmd) == 0 &&
                gpu::gpu_3d_surface_dma_read(scratch, &mut self.output[..packed_size], w, h) == 0;
            let released = gpu::gpu_3d_resource_destroy(scratch) == 0;
            if !read || !released {
                return Err("VirGL layer readback failed");
            }
            // Expand in reverse so destination padding cannot clobber
            // packed rows that have not yet been copied.
            let stride = pitch as usize;
            if stride != row {
                for i in (0..h as usize).rev() {
                    let dst = i * stride;
                    self.output.copy_within(i * row..(i + 1) * row, dst);
                    self.output[dst + row..dst + stride].fill(0);
                }
            }
            return Ok(());
        }
        let bytes = res.w * res.h * texel;
        if bytes > MAX_TRANSFER as u32 {
            return Err("VirGL transfer too large");
        }
        // Mesa waits for the display fence before it reads the image.
        let scanout = op == GET && res.bind & ((1 << 7) | (1 << 18)) != 0 && full;
        let result = if scanout && !self.shared {
            self.front.prepare(size as usize, packed)
        } else {
            if op == GET {
                self.output.resize(size as usize, 0);
            }
            self.output.as_mut_slice()
        };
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

impl Resource {
    fn capacity(&self) -> Option<u32> {
        self.mapped.as_ref().map(|m| m.len() as u32).or_else(|| self.shared.map(|(_, bytes)| bytes))
    }

    fn read_at(&self, pos: u32, dest: &mut [u8]) -> bool {
        if let Some(mapping) = &self.mapped {
            return mapping.read_at(pos as usize, dest);
        }
        let Some((fd, _)) = self.shared else { return false; };
        fs::lseek(fd, pos as i32, 0) == pos && fs::read(fd, dest) as usize == dest.len()
    }

    fn write_at(&self, pos: u32, src: &[u8]) -> bool {
        if let Some(mapping) = &self.mapped {
            return mapping.write_at(pos as usize, src);
        }
        let Some((fd, _)) = self.shared else { return false; };
        fs::lseek(fd, pos as i32, 0) == pos && fs::write(fd, src) as usize == src.len()
    }

    // At each submission boundary, snapshot the CPU-visible mapping before
    // running GPU commands. A readback completes before any client fence.
    fn upload_mapping(&mut self) -> Result<()> {
        let (fd, bytes) = self.shared.ok_or("missing persistent fd")?;
        if fs::lseek(fd, 0, 0) != 0 || fs::read(fd, &mut self.persistent) != bytes {
            return Err("cannot read mapped storage");
        }
        if gpu::gpu_3d_surface_dma(self.id, &self.persistent, bytes, 1) != 0 {
            return Err("mapped GPU upload failed");
        }
        Ok(())
    }

    fn publish_mapping(&self) -> Result<()> {
        let (fd, bytes) = self.shared.ok_or("missing persistent fd")?;
        let mut result = vec![0; bytes as usize];
        if gpu::gpu_3d_surface_dma_read(self.id, &mut result, bytes, 1) != 0 {
            return Err("mapped GPU download failed");
        }
        // Do not overwrite CPU stores to disjoint ranges while a packet is
        // in flight. Publish only changed runs from the device.
        let mut start = 0;
        while start < result.len() {
            if result[start] == self.persistent[start] {
                start += 1;
                continue;
            }
            let mut end = start + 1;
            while end < result.len() && result[end] != self.persistent[end] {
                end += 1;
            }
            if fs::lseek(fd, start as i32, 0) != start as u32
                || fs::write(fd, &result[start..end]) as usize != end - start
            {
                return Err("mapped GPU publication failed");
            }
            start = end;
        }
        Ok(())
    }
}
