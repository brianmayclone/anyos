// SPDX-License-Identifier: MIT
//! Mesa vtest uses byte counts for CREATE_RENDERER, dword counts for
//! other requests, and an unpadded final payload for TRANSFER_PUT.
use super::Result;

pub const MAX_TRANSFER: usize = 32 * 1024 * 1024;

/// Non-buffer resources may need a full 4096² RGBA8 shared backing
/// even when the GPU renders into it without a CPU upload. The mapping
/// size is distinct from the per-message byte limit in shared_rows.
pub fn shared_size_fits(target: u32, bytes: u32) -> bool {
    let limit = if target == 0 { MAX_TRANSFER } else { 64 << 20 };
    bytes as usize <= limit
}
pub const CREATE: u32 = 2;
pub const UNREF: u32 = 3;
pub const GET: u32 = 4;
pub const PUT: u32 = 5;
pub const SUBMIT: u32 = 6;
// Mesa can append state packets beyond the nominal 64K-word command
// buffer. A batch can span several submits, each bounded by the device.
const MAX_SUBMIT_WORDS: usize = 65_536;
const MAX_BATCH_WORDS: usize = 2 * MAX_SUBMIT_WORDS;
// Older kernels expose no limit query and reserve a 32-byte Submit3d header.
pub const LEGACY_WORDS: usize = (64 * 1024 - 32) / 4;

pub fn submit_limit(reported: u32) -> usize {
    match reported as usize {
        0 => LEGACY_WORDS,
        n => n.min(MAX_SUBMIT_WORDS),
    }
}
pub const WAIT: u32 = 7;
pub const INIT: u32 = 8;
pub const PING: u32 = 10;
pub const VERSION: u32 = 11;
pub const CREATE2: u32 = 12;
pub const GET2: u32 = 13;
pub const PUT2: u32 = 14;
pub const CREATE_BLOB: u32 = 18;

/// A vtest v0 display download is sent immediately after its fence reply.
/// Keep the pixels in the DMA destination through partial stream writes.
#[derive(Default)]
pub struct DisplayReply {
    pixels: alloc::vec::Vec<u8>,
    waiting: bool,
    synchronized: Option<u32>,
    readback: bool,
    offset: usize,
}

impl DisplayReply {
    /// Mesa vtest v0 uses WAIT then GET for synchronous CPU reads, but
    /// GET then WAIT for presentation. Only an immediately preceding
    /// blocking fence for this same resource can satisfy the CPU read.
    pub fn request(&mut self, op: u32, words: &[u32]) {
        self.readback = op == GET
            && self.synchronized.is_some()
            && self.synchronized == words.first().copied();
        self.synchronized = match (op, words) {
            (WAIT, &[handle, 1]) if handle != 0 && !self.waiting => Some(handle),
            _ => None,
        };
    }

    pub fn prepare(&mut self, size: usize, packed: bool) -> &mut [u8] {
        // A packed DMA overwrites every byte. Never reuse padding from a
        // previous frame when copying rows with a different pitch.
        if !packed {
            self.pixels.clear();
        }
        self.pixels.resize(size, 0);
        self.offset = 0;
        self.waiting = !self.readback;
        &mut self.pixels
    }

    pub fn waiting(&self) -> bool {
        self.waiting
    }

    pub fn release(&mut self) {
        self.waiting = false;
    }

    pub fn remaining(&self) -> &[u8] {
        if self.waiting {
            &[]
        } else {
            &self.pixels[self.offset..]
        }
    }

    pub fn advance(&mut self, n: usize) {
        self.offset += n;
    }
}

pub struct Caps {
    pub legacy: [u32; 77],
    pub storage: bool,
    pub submit_words: usize,
    pub extended: alloc::vec::Vec<u8>,
}

impl Caps {
    pub fn new(mut legacy: [u32; 77], data: &mut [u32]) -> Self {
        // Restrict both replies to the resources supported by this endpoint.
        legacy[67] = legacy[67].min(2048);
        legacy[71] = legacy[71].min(8);
        let mut extended = alloc::vec::Vec::new();
        let mut storage = false;
        // vtest v0 requests both capsets. If v2 is absent the v1 response
        // alone completes negotiation. Send only the known virgl_caps_v2 ABI.
        if (99..=512).contains(&data.len()) && data[0] == 2 {
            let count = data.len().min(344);
            let caps = &mut data[..count];
            caps[67] = caps[67].min(2048);
            caps[71] = caps[71].min(8);
            // Transfers use the vtest channel, not encoded VirGL DMA.
            // The Linux client cannot enable logging on the renderer.
            const HOST_LOG: u32 = 1 << 14;
            const TRANSFERS: u32 = (1 << 17) | (1 << 26);
            const BUFFER_STORAGE: u32 = 1 << 31;
            storage = count > 139 && caps[139] >= 4 && caps[98] & BUFFER_STORAGE != 0;
            caps[98] &= !(HOST_LOG | TRANSFERS);
            if !storage {
                caps[98] &= !BUFFER_STORAGE;
            }
            for (index, limit) in [(121, 16384), (122, 2048), (123, 16384)] {
                if let Some(value) = caps.get_mut(index) {
                    *value = (*value).min(limit);
                }
            }
            if let Some(bits) = caps.get_mut(172) {
                // Blend equation, video memory, string markers, SSO, shadow LOD, mirror clamp.
                *bits &= 1 | (1 << 2) | (1 << 4) | (1 << 9) | (1 << 10) | (1 << 16) | (1 << 17);
            }
            if let Some(last) = caps.get_mut(189) {
                *last &= 0x00ff_ffff;
            }
            if count > 214 {
                // No video codec commands. Preserve max_uniform_block_size.
                caps[214..count.min(343)].fill(0);
            }
            // The vtest response header carries payload bytes plus one.
            extended.extend_from_slice(&(count as u32 * 4 + 1).to_le_bytes());
            extended.extend_from_slice(&2u32.to_le_bytes());
            for w in caps {
                extended.extend_from_slice(&w.to_le_bytes());
            }
        }
        Self {
            legacy,
            extended,
            storage,
            submit_words: LEGACY_WORDS,
        }
    }

    pub fn reply(&self, out: &mut alloc::vec::Vec<u8>, shared: bool) {
        let start = out.len();
        out.extend_from_slice(&self.extended);
        // Keep the device bit only after negotiating shared mappings.
        if self.storage && !shared {
            out[start + 8 + 98 * 4 + 3] &= 0x7f;
        }
    }
}

pub fn word(b: &[u8]) -> u32 {
    u32::from_le_bytes(b[..4].try_into().unwrap())
}

pub fn frame(input: &[u8]) -> Result<Option<(u32, usize)>> {
    if input.len() < 8 {
        return Ok(None);
    }
    let count = word(input) as usize;
    let op = word(&input[4..]);
    let size = match (op, count) {
        (INIT, 1..=64) => count,
        (1 | 9 | PING, 0)
        | (VERSION, 1)
        | (CREATE2, 11)
        | (CREATE_BLOB, 6)
        | (GET2, 10)
        | (CREATE, 10)
        | (UNREF, 1)
        | (GET, 11)
        | (SUBMIT, 1..=MAX_BATCH_WORDS)
        | (WAIT, 2) => count * 4,
        (PUT2, 10..) => {
            // Mesa includes the rounded byte count in its header even
            // though the payload lives in a separate MAP_SHARED object.
            if input.len() < 48 {
                return Ok(None);
            }
            let bytes = word(&input[40..]) as usize;
            if bytes > MAX_TRANSFER || count != 10 + bytes.div_ceil(4) {
                return Err("invalid shared upload size");
            }
            40
        }
        (PUT, 11..) => {
            if input.len() < 52 {
                return Ok(None);
            }
            let bytes = word(&input[48..]) as usize;
            if bytes > MAX_TRANSFER || count != 11 + bytes.div_ceil(4) {
                return Err("invalid transfer size");
            }
            44 + bytes
        }
        _ => return Err("invalid vtest request"),
    };
    Ok((input.len() >= 8 + size).then_some((op, 8 + size)))
}

/// An image upload beyond MAX_TRANSFER, such as a 4096² or 8192² RGBA8 atlas. It goes
/// to the device in bands of rows while its bytes arrive, so that neither the
/// stream buffer nor a single submission has to hold the whole image.
pub struct Bands {
    words: [u32; 11],
    pitch: u32,
}

impl Bands {
    const BYTES: u32 = 1 << 20;
    /// An 8192² RGBA8 image, the largest that a resource may have.
    const MAX: u32 = 256 << 20;
    /// Bytes of the request in front of its pixels.
    pub const HEADER: usize = 52;

    pub fn begin(input: &[u8]) -> Result<Option<Self>> {
        if input.len() < Self::HEADER || word(&input[4..]) != PUT {
            return Ok(None);
        }
        let words: [u32; 11] = core::array::from_fn(|i| word(&input[8 + i * 4..]));
        let [_, _, stride, _, _, _, _, _, height, depth, size] = words;
        if size as usize <= MAX_TRANSFER {
            return Ok(None);
        }
        if size > Self::MAX
            || size % 4 != 0
            || word(input) != 11 + size.div_ceil(4)
            || depth != 1
            || height < 2
            || size % height != 0
            || (stride != 0 && stride != size / height)
        {
            return Err("invalid transfer size");
        }
        Ok(Some(Self { words, pitch: size / height }))
    }

    pub fn done(&self) -> bool {
        self.words[8] == 0
    }

    /// The next band as a request of its own and its size in bytes, as soon as
    /// `available` covers it. A padded pitch has no meaning for a single row,
    /// so no band consists of one.
    pub fn next(&mut self, available: usize) -> Option<([u32; 11], usize)> {
        let left = self.words[8];
        let mut rows = (Self::BYTES / self.pitch).max(2);
        if left <= rows + 1 {
            rows = left;
        }
        let bytes = rows * self.pitch;
        if rows == 0 || available < bytes as usize {
            return None;
        }
        let mut band = self.words;
        band[8] = rows;
        band[10] = bytes;
        self.words[5] = self.words[5].checked_add(rows)?;
        self.words[8] = left - rows;
        Some((band, bytes as usize))
    }
}

/// Split a fully relocated and scoped Mesa command buffer at packet
/// boundaries. Preflight every packet before sending any of the batch.
/// The caller keeps exclusive use of its VirGL context between submits.
pub fn submit_batch(
    words: &[u32],
    limit: usize,
    mut submit: impl FnMut(&[u32]) -> bool,
) -> Result<()> {
    if words.is_empty() || words.len() > MAX_BATCH_WORDS {
        return Err("invalid VirGL batch");
    }
    if words.len() <= limit {
        return submit(words).then_some(()).ok_or("VirGL submit failed");
    }
    let mut ends = alloc::vec::Vec::new();
    let mut start = 0;
    let mut cursor = 0;
    while cursor < words.len() {
        let size = (words[cursor] >> 16) as usize + 1;
        if size > limit || cursor + size > words.len() {
            return Err("invalid VirGL packet size");
        }
        if cursor + size - start > limit {
            ends.push(cursor);
            start = cursor;
        }
        cursor += size;
    }
    start = 0;
    for end in ends.into_iter().chain(core::iter::once(words.len())) {
        if !submit(&words[start..end]) {
            return Err("VirGL submit failed");
        }
        start = end;
    }
    Ok(())
}

/// Remap only resource IDs. Object IDs are already local to the VirGL
/// context. Unknown packets must never reach the native queue.
pub fn relocate(
    mut words: &mut [u32],
    limit: usize,
    lookup: impl Fn(u32) -> Option<u32>,
) -> Result<()> {
    while !words.is_empty() {
        let header = words[0];
        let op = header & 255;
        let object = (header >> 8) & 255;
        let count = (header >> 16) as usize;
        if count >= words.len() {
            return Err("short VirGL packet");
        }
        // Reject indivisible packets before committing subcontext changes.
        if count >= limit {
            return Err("oversized VirGL packet");
        }
        let (packet, rest) = words.split_at_mut(count + 1);
        let mut remap = |i: usize| -> Result<()> {
            let id = packet.get_mut(i).ok_or("short VirGL resource field")?;
            if *id != 0 {
                *id = lookup(*id).ok_or("unknown VirGL resource")?;
            }
            Ok(())
        };
        match op {
            1 => match object {
                6 | 8 | 10 | 11 => remap(2)?,
                9 => remap(4)?,
                1..=5 | 7 => (),
                _ => return Err("unsupported VirGL object"),
            },
            6 if count % 3 == 0 => {
                for i in (3..=count).step_by(3) {
                    remap(i)?;
                }
            }
            8 if count == 20 => {
                remap(15)?;
                remap(20)?;
            }
            8 if count == 12 || count == 14 => (),
            9 => remap(1)?,
            11 if count == 0 => (),
            11 => remap(1)?,
            16 => {
                remap(4)?;
                remap(13)?;
            }
            17 => {
                remap(1)?;
                remap(6)?;
            }
            27 => remap(5)?,
            // Shader buffer, image and atomic bindings end each entry with
            // a resource handle. Shader and query object IDs stay local.
            34 | 35 | 40 => {
                let (prefix, stride) = match op {
                    34 => (2, 3),
                    35 => (2, 5),
                    _ => (1, 3),
                };
                if count < prefix || (count - prefix) % stride != 0 {
                    return Err("invalid VirGL binding list");
                }
                for i in (prefix + stride..=count).step_by(stride) {
                    remap(i)?;
                }
            }
            37 if count == 8 => remap(7)?,  // indirect grid
            42 if count == 6 => remap(2)?,  // query result buffer
            47 if count == 12 => remap(1)?, // clear texture
            51 if count >= 2 && (packet[1] as usize).div_ceil(4) == count - 1 => (),
            52 if count == 6 => (),
            62 if count == 10 => (), // clear surface, a context-local object
            0 | 2..=5 | 7 | 10 | 12..=15 | 18..=26 | 28..=33 | 36 | 38 | 39 | 46 => (),
            _ => return Err("unsupported VirGL command"),
        }
        words = rest;
    }
    Ok(())
}

/// Mesa vtest GET2 reports the 64-byte-aligned display-target stride,
/// then copies from the tightly packed shared mapping to that target.
/// Recognize only the exact scanout layout and expected box offset.
pub fn display_read_size(
    width: u32,
    texel: u32,
    origin: [u32; 2],
    height: u32,
    offset: u32,
    reported: u32,
) -> Option<u32> {
    let pitch = width.checked_mul(texel)?;
    let aligned = pitch.checked_add(63)? & !63;
    let expected = origin[1]
        .checked_mul(pitch)?
        .checked_add(origin[0].checked_mul(texel)?)?;
    if expected != offset || reported != aligned.checked_mul(height)? {
        return None;
    }
    pitch.checked_mul(height)
}

/// Vtest sends pitch * height, but the mapping starts at the first
/// requested texel. The final row has no trailing padding requirement.
pub fn shared_rows(
    capacity: u32,
    offset: u32,
    size: u32,
    width: u32,
    height: u32,
    texel: u32,
) -> Option<(u32, u32, u32)> {
    if height == 0 || size as usize > MAX_TRANSFER || size % height != 0 {
        return None;
    }
    let pitch = size / height;
    let row = width.checked_mul(texel)?;
    if row == 0 || row > pitch || (height == 1 && row != pitch) {
        return None;
    }
    let span = size - pitch + row;
    (offset.checked_add(span)? <= capacity).then_some((pitch, row, span))
}

/// Vtest 2 sends the total byte count without explicit volume strides.
/// Mesa uses a packed box or the full mip's layer stride for sub-boxes.
/// Return row pitch, layer stride and span through the last requested texel.
pub fn shared_volume(
    capacity: u32,
    offset: u32,
    size: u32,
    [width, height, depth]: [u32; 3],
    [full_width, full_height]: [u32; 2],
    texel: u32,
) -> Option<(u32, u32, u32)> {
    if depth < 2 || width == 0 || height == 0 || texel == 0
        || width > full_width || height > full_height
        || size as usize > MAX_TRANSFER || size % depth != 0
    {
        return None;
    }
    let layer = size / depth;
    let row = width.checked_mul(texel)?;
    let pitch = if row.checked_mul(height)? == layer {
        row
    } else {
        let pitch = full_width.checked_mul(texel)?;
        if pitch.checked_mul(full_height)? != layer {
            return None;
        }
        pitch
    };
    let span = size - layer + pitch * (height - 1) + row;
    (offset.checked_add(span)? <= capacity).then_some((pitch, layer, span))
}

/// Resolve a transfer at the requested mip level. Each dimension clamps
/// independently to one texel. Array and cube layers do not shrink.
pub fn transfer_fits(
    extent: [u32; 3],
    last: u32,
    volume: bool,
    level: u32,
    origin: [u32; 3],
    region: [u32; 3],
) -> bool {
    if level > last || level >= 32 {
        return false;
    }
    for i in 0..3 {
        let n = if i < 2 || volume {
            (extent[i] >> level).max(1)
        } else {
            extent[i]
        };
        if region[i] == 0 || origin[i] >= n || region[i] > n - origin[i] {
            return false;
        }
    }
    true
}

/// BC1..BC7 and their sRGB variants store one 4x4 block per 8 or 16 bytes.
/// Buffers remain byte-addressed even with a typed resource format.
pub fn bc_bytes(target: u32, format: u32) -> Option<u32> {
    if target == 0 { return None; }
    match format {
        105 | 106 | 109 | 110 | 113 | 114 => Some(8),
        107 | 108 | 111 | 112 | 115 | 116 => Some(16),
        // VIRGL_FORMAT_BPTC_RGBA_UNORM, SRGBA, RGB_FLOAT and RGB_UFLOAT.
        255..=258 => Some(16),
        _ => None,
    }
}

/// Keep the packet header and payload within both the device submission
/// limit and the 16-bit VirGL payload count. One instance per client.
pub struct InlineUpload {
    limit: u32,
    cmd: alloc::vec::Vec<u32>,
}

impl InlineUpload {
    pub fn new(words: usize) -> Self {
        Self {
            limit: (words.min(MAX_SUBMIT_WORDS).saturating_sub(12) * 4) as u32,
            cmd: alloc::vec::Vec::new(),
        }
    }

    /// Split a 3D box into depth-one inline writes. Validate the entire source
    /// range first so a malformed final slice cannot trigger a partial upload.
    pub fn upload_volume(
        &mut self,
        id: u32,
        level: u32,
        [x, y, z]: [u32; 3],
        [width, height, depth]: [u32; 3],
        pitch: u32,
        layer_stride: u32,
        texel: u32,
        data: &[u8],
        mut submit: impl FnMut(&[u32]) -> bool,
    ) -> Result<()> {
        let bytes = pitch.checked_mul(height).ok_or("volume pitch overflow")?;
        let layer = if layer_stride == 0 { bytes } else { layer_stride };
        if bytes == 0 || depth == 0 || layer < bytes || z.checked_add(depth).is_none()
            || data.len() > MAX_TRANSFER
            || layer.checked_mul(depth).map(|v| v as usize) != Some(data.len())
        {
            return Err("invalid volume stride");
        }
        for (index, slice) in data.chunks_exact(layer as usize).enumerate() {
            self.upload_blocks(
                id, level, [x, y, z + index as u32], [width, height],
                pitch, texel, 1, &slice[..bytes as usize], &mut submit,
            )?;
        }
        Ok(())
    }

    /// Source strides are in bytes per block row. VirGL boxes still use pixels,
    /// including for mip tails smaller than one compression block.
    pub fn upload_blocks(
        &mut self,
        id: u32,
        level: u32,
        [x, y, z]: [u32; 3],
        [pixels, lines]: [u32; 2],
        pitch: u32,
        texel: u32,
        block: u32,
        data: &[u8],
        mut submit: impl FnMut(&[u32]) -> bool,
    ) -> Result<()> {
        let limit = self.limit;
        if !matches!(block, 1 | 4) || x % block != 0 || y % block != 0 {
            return Err("invalid block alignment");
        }
        let width = pixels.div_ceil(block);
        let height = lines.div_ceil(block);
        if !(1..=16).contains(&texel) || texel > limit
            || width == 0
            || height == 0
            || width.checked_mul(texel).is_none_or(|n| n > pitch)
            || pitch.checked_mul(height).map(|v| v as usize) != Some(data.len())
            || x.checked_add(pixels).is_none()
            || y.checked_add(lines).is_none()
        {
            return Err("invalid inline transfer");
        }
        let cmd = &mut self.cmd;
        for left in (0..width).step_by((limit / texel) as usize) {
            let w = (width - left).min(limit / texel);
            let stride = w * texel;
            for top in (0..height).step_by((limit / stride) as usize) {
                let h = (height - top).min(limit / stride);
                let len = h * stride;
                cmd.resize(12 + len.div_ceil(4) as usize, 0u32);
                cmd[..12].copy_from_slice(&[
                    ((11 + len.div_ceil(4)) << 16) | 9,
                    id,
                    level,
                    0,
                    stride,
                    len,
                    x + left * block,
                    y + top * block,
                    z,
                    (pixels - left * block).min(w.saturating_mul(block)),
                    (lines - top * block).min(h.saturating_mul(block)),
                    1,
                ]);
                // A shorter upload can reuse a previous nonzero final word.
                if len % 4 != 0 {
                    *cmd.last_mut().unwrap() = 0;
                }
                // SAFETY: the initialized payload is at least len bytes long.
                let dst = unsafe {
                    core::slice::from_raw_parts_mut(cmd[12..].as_mut_ptr().cast::<u8>(), len as usize)
                };
                for (row, line) in dst.chunks_exact_mut(stride as usize).enumerate() {
                    let src = ((top + row as u32) * pitch + left * texel) as usize;
                    line.copy_from_slice(&data[src..src + stride as usize]);
                }
                if !submit(cmd) {
                    return Err("VirGL inline upload failed");
                }
            }
        }
        Ok(())
    }
}

/// Host resource of a query result, with the subcontext and handle of the query.
pub type Queries = alloc::collections::BTreeMap<u32, (u32, u32)>;

/// Follow queries through a batch that has been validated and scoped.
pub fn track_queries(mut words: &[u32], live: &mut Queries) {
    let mut context = 0;
    while let Some(&header) = words.first() {
        let Some((packet, rest)) = words.split_at_checked((header >> 16) as usize + 1) else {
            return;
        };
        match (header & 0xffff, packet) {
            (28, [_, id]) => context = *id,
            (30, [_, id]) => live.retain(|_, query| query.0 != *id),
            // Create and destroy a query object.
            (0x901, [_, handle, _, _, resource]) => {
                live.insert(*resource, (context, *handle));
            }
            (0x903, [_, handle]) => live.retain(|_, query| *query != (context, *handle)),
            _ => (),
        }
        words = rest;
    }
}

/// Ask for the result of a query without waiting for it.
pub fn query_result(context: u32, query: u32) -> [u32; 5] {
    [1 << 16 | 28, context, 2 << 16 | 21, query, 0]
}

/// Mesa selects its subcontext at the start of each command buffer. IDs
/// restart at 1 per process. Reserve a byte for the nonzero stream slot.
/// Keep changes local until every packet in the batch has been validated.
pub fn scope_contexts(
    mut words: &mut [u32],
    slot: u8,
    live: &mut alloc::collections::BTreeSet<u32>,
) -> Result<()> {
    let mut changes = None;
    let mut selected = None;
    while let Some(&header) = words.first() {
        let count = (header >> 16) as usize;
        if count >= words.len() {
            return Err("short VirGL packet");
        }
        let (packet, rest) = words.split_at_mut(count + 1);
        let op = header & 255;
        if matches!(op, 28..=30) {
            if slot == 0 || count != 1 || packet[1] == 0 || packet[1] >= 1 << 24 {
                return Err("invalid VirGL subcontext");
            }
            let id = (slot as u32) << 24 | packet[1];
            match op {
                28 if changes.as_ref().unwrap_or(live).contains(&id) => selected = Some(id),
                29 => {
                    let ids = changes.get_or_insert_with(|| live.clone());
                    if ids.len() >= 64 || !ids.insert(id) {
                        return Err("invalid VirGL subcontext creation");
                    }
                }
                30 if changes.get_or_insert_with(|| live.clone()).remove(&id) => {
                    if selected == Some(id) {
                        selected = None;
                    }
                }
                _ => return Err("unknown VirGL subcontext"),
            }
            packet[1] = id;
        } else if selected.is_none() {
            return Err("missing VirGL subcontext selection");
        }
        words = rest;
    }
    if let Some(ids) = changes {
        *live = ids;
    }
    Ok(())
}

/// Only persistent, linear, single-level PIPE_BUFFER allocations can
/// become shared vtest blobs. Never forward a client-selected blob ID to
/// the GPU, which also serves other streams.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Blob {
    pub id: u32,
    pub bind: u32,
    pub bytes: u32,
}

impl Blob {
    pub fn parse(words: &[u32]) -> Result<Self> {
        let [header, 0, _format, bind, bytes, 1, 1, 1, 0, 0, flags, id] = *words else {
            return Err("invalid blob packet");
        };
        if header != (11 << 16 | 48)
            || !matches!(flags, 2 | 6)
            || bytes == 0
            || bytes % 4096 != 0
            || bytes as usize > MAX_TRANSFER
            || id == 0
        {
            return Err("invalid persistent allocation");
        }
        Ok(Self { id, bind, bytes })
    }

    pub fn matches(self, words: &[u32]) -> bool {
        words == [2, 1, self.bytes, 0, self.id, 0]
    }
}

/// Count up to eight 1024² textures or 1 MiB buffers per slot. Their
/// combined size stays below a full 16M-texel image or 32 MiB buffer.
/// Shared v2 textures and buffers also consume one descriptor each. Give
/// tiny single-level icons at most 4096 / 5 = 819 slots, leaving over
/// 200 of 1024 descriptors for other uses on a single stream. The
/// independent byte budget still applies to every shared mapping.
pub const FULL_CHARGE: u32 = 8 * SMALL_CHARGE;
pub const RESOURCE_BUDGET: u32 = 512 * FULL_CHARGE;
/// Price of a small object, in units of 64 KiB.
const SMALL_CHARGE: u32 = 16;

pub fn resource_charge(shared: bool, desc: &[u32; 9]) -> u32 {
    let class = SMALL_CHARGE * resource_class(shared, desc);
    if shared || class != SMALL_CHARGE {
        return class;
    }
    // A Direct3D 9 game keeps thousands of small vertex buffers and textures.
    // They hold no descriptor or mapping here, so charge their size only.
    let texels = desc[3] as u64 * desc[4] as u64;
    let bytes = if desc[0] == 0 { texels } else { texels * if desc[7] == 0 { 4 } else { 6 } };
    (bytes.div_ceil(65536) as u32).clamp(1, SMALL_CHARGE)
}

/// Every mapping takes address space in both processes, whatever its size.
pub fn mapped_charge() -> u32 {
    SMALL_CHARGE
}

fn resource_class(shared: bool, desc: &[u32; 9]) -> u32 {
    match *desc {
        [0, _, _, 1..=1_048_576, 1, 1, 1, 0, 0] if !shared => 1,
        [2, _, _, 1..=1024, 1..=1024, 1, 1, _, 0 | 1] if !shared => 1,
        [2, _, _, 1..=64, 1..=64, 1, 1, 0, 0] if shared => 5,
        [0, _, _, 1..=262_144, 1, 1, 1, 0, 0]
        | [2, _, _, 1..=512, 1..=512, 1, 1, _, 0 | 1] if shared => 6,
        [2, _, _, w, h, ..] => {
            8 * (w as u64 * h as u64).div_ceil(1 << 24).clamp(1, 4) as u32
        }
        _ => 8,
    }
}

/// Small mip chains and linear objects qualify for direct shared
/// mappings. Their residency remains bounded by the aggregate byte limit,
/// and they no longer need descriptors in the native endpoint.
pub fn small_mapping(desc: &[u32; 9], bytes: u32) -> bool {
    (1..=1_048_576).contains(&bytes) && resource_class(false, desc) == 1
}

/// Live resource charges for one vtest stream. Scratch reads only check
/// capacity since their temporary image is destroyed in the same request.
#[derive(Default)]
pub struct ResourceBudget(u32);

impl ResourceBudget {
    pub fn used(&self) -> u32 {
        self.0
    }

    pub fn fits(&self, charge: u32) -> bool {
        charge <= RESOURCE_BUDGET - self.0
    }

    /// Called only after a successful create and insertion into the handle map.
    pub fn record(&mut self, charge: u32) {
        debug_assert!(self.fits(charge));
        self.0 += charge;
    }

    pub fn release(&mut self, charge: u32) {
        self.0 -= charge;
    }
}
