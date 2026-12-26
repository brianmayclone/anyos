// SPDX-License-Identifier: MIT

use super::VIRGL_CCMD_RESOURCE_INLINE_WRITE;
use alloc::vec::Vec;

// The syscall accepts 64 KiB, but VirtIO reserves 32 bytes of that
// transaction for Submit3d (GpuCtrlHdr, size and padding).
pub(super) const SUBMIT_WORDS: usize = (64 * 1024 - 32) / 4;
const PIXELS_PER_PACKET: u32 = SUBMIT_WORDS as u32 - 12;
pub(super) struct CmdBuf {
    pub(super) words: Vec<u32>,
    failed: bool,
    /// Batches that have left. Commands in `words` belong to the next one.
    pub(super) batches: u64,
    pub(super) submitter: fn(&[u32]) -> u32,
}

impl CmdBuf {
    pub(super) fn new() -> Self {
        Self {
            words: Vec::with_capacity(1024),
            failed: false,
            batches: 0,
            submitter: libsyscall::gpu_3d_submit,
        }
    }

    /// Encode a virgl command header: (length << 16) | (object << 8) | cmd
    pub(super) fn push_cmd(&mut self, cmd: u32, object: u32, length: u32) {
        // Implicit boundaries are allowed only between packets. Keep
        // earlier failures visible until the next explicit synchronization.
        if self.words.len() + 1 + length as usize > SUBMIT_WORDS {
            self.flush();
        }
        self.words.push((length << 16) | (object << 8) | cmd);
    }

    pub(super) fn push(&mut self, val: u32) {
        self.words.push(val);
    }

    pub(super) fn push_f32(&mut self, val: f32) {
        self.words.push(val.to_bits());
    }

    /// Callers with a void ABI cannot report failure. Preserve the error
    /// through flush and present for the next fallible call (e.g. readback).
    pub(super) fn flush(&mut self) -> bool {
        self.failed = self.submit() != 0;
        !self.failed
    }

    /// Teardown must reach the host even if the last draw or texture
    /// release failed. Never append it to a failed (discarded) batch.
    pub(super) fn destroy_subcontext(&mut self, id: u32) -> bool {
        self.submit();
        self.push_cmd(super::VIRGL_CCMD_SET_SUB_CTX, 0, 1);
        self.push(0);
        self.push_cmd(super::VIRGL_CCMD_DESTROY_SUB_CTX, 0, 1);
        self.push(id);
        self.submit() == 0
    }

    pub(super) fn submit(&mut self) -> u32 {
        if core::mem::take(&mut self.failed) || self.words.len() > SUBMIT_WORDS {
            self.words.clear();
            self.batches += 1;
            return u32::MAX;
        }
        if self.words.is_empty() {
            return 0;
        }
        let result = (self.submitter)(&self.words);
        self.words.clear();
        self.batches += 1;
        result
    }
}

/// Upload raw bytes to a resource via RESOURCE_INLINE_WRITE.
/// Split large writes on packet boundaries. Small writes can share a
/// submission with the draw consuming them, in protocol order.
pub(super) fn inline_write(cmd: &mut CmdBuf, res_handle: u32, data: &[u8]) -> bool {
    const MAX_CHUNK: usize = 48 * 1024;
    let mut offset = 0usize;

    while offset < data.len() {
        let chunk_len = (data.len() - offset).min(MAX_CHUNK);
        let chunk_words = (chunk_len + 3) / 4;

        cmd.push_cmd(VIRGL_CCMD_RESOURCE_INLINE_WRITE, 0, 11 + chunk_words as u32);
        cmd.push(res_handle);
        cmd.push(0); // level
        cmd.push(0); // usage
        cmd.push(0); // stride
        cmd.push(0); // layer_stride
        cmd.push(offset as u32); // x = byte offset
        cmd.push(0); // y
        cmd.push(0); // z
        cmd.push(chunk_len as u32); // width = byte count
        cmd.push(1); // height
        cmd.push(1); // depth

        // A byte stream need not be u32 aligned. Copy into the command
        // buffer once and pad only the last partial dword.
        let base = cmd.words.len();
        cmd.words.resize(base + chunk_words, 0);
        unsafe {
            core::ptr::copy_nonoverlapping(
                data.as_ptr().add(offset),
                cmd.words.as_mut_ptr().add(base).cast::<u8>(),
                chunk_len,
            );
        }

        if cmd.failed {
            return false;
        }
        offset += chunk_len;
    }
    true
}

/// VirGL has independent 32-bit shader handles. A user program is a
/// driver-local pair, including when a long-running renderer has allocated
/// more than 65535 blend states, views and other objects.
#[derive(Default)]
pub(super) struct Programs(Vec<Option<(u32, u32)>>);

impl Programs {
    pub(super) fn link(&mut self, vs: u32, fs: u32) -> u32 {
        if vs == 0 || fs == 0 {
            return 0;
        }
        let pair = Some((vs, fs));
        if let Some(i) = self.0.iter().position(|p| *p == pair) {
            return i as u32 + 1;
        }
        if self.0.len() >= (u32::MAX - 1) as usize || self.0.try_reserve(1).is_err() {
            return 0;
        }
        self.0.push(pair);
        self.0.len() as u32
    }

    pub(super) fn shaders(&self, id: u32) -> Option<(u32, u32)> {
        if id == 0 {
            return Some((0, 0));
        }
        self.0.get(id as usize - 1).copied().flatten()
    }

    pub(super) fn remove_shader(&mut self, shader: u32) {
        for program in &mut self.0 {
            if program.is_some_and(|(v, f)| v == shader || f == shader) {
                *program = None;
            }
        }
    }
}

/// Only small regions amortize command-buffer copying compared to full DMA.
/// Account for the row stride instead of assuming every packet is full.
pub(super) fn prefer_rect(width: u32, height: u32, w: u32, h: u32) -> bool {
    if w == 0 || w > width || w > PIXELS_PER_PACKET || h == 0 || h > height {
        return false;
    }
    let rows = PIXELS_PER_PACKET / w;
    h <= 4 * rows && u64::from(w) * u64::from(h) * 4 <= u64::from(width) * u64::from(height)
}

/// Keep small RGBA32F activation vectors in the draw's command buffer.
/// Larger transfers use normal DMA. Width is in texels, not scalar floats.
pub(super) const INLINE_INPUT_BYTES: u32 = 48 * 1024;

pub(super) fn inline_input(
    cmd: &mut CmdBuf,
    resource: u32,
    data: &[u32],
    width: u32,
    height: u32,
) -> bool {
    if resource == 0
        || data.is_empty()
        || data.len() > (INLINE_INPUT_BYTES / 4) as usize
        || width.checked_mul(height).and_then(|n| n.checked_mul(4)) != Some(data.len() as u32)
    {
        return false;
    }
    cmd.push_cmd(VIRGL_CCMD_RESOURCE_INLINE_WRITE, 0, 11 + data.len() as u32);
    if cmd.failed {
        return false;
    }
    cmd.words.extend_from_slice(&[
        resource,
        0,
        0,
        width * 16,
        data.len() as u32 * 4,
        0,
        0,
        0,
        width,
        height,
        1,
    ]);
    cmd.words.extend_from_slice(data);
    true
}

/// Encode packed ARGB rows. Unlike buffer updates, texture box coordinates
/// are texels and the source stride is the packed row size in bytes.
pub(super) fn inline_pixels(
    cmd: &mut CmdBuf,
    resource: u32,
    pixels: &[u32],
    rect: &super::abi::Update2d,
) -> bool {
    inline_rect(cmd, resource, 0, pixels, rect)
}

/// The same for any level. `pixels` is the whole level.
pub(super) fn inline_rect(
    cmd: &mut CmdBuf, resource: u32, level: u32, pixels: &[u32], rect: &super::abi::Update2d,
) -> bool {
    if resource == 0 || !rect.valid(pixels.len()) || rect.w > PIXELS_PER_PACKET {
        return false;
    }
    let mut y = rect.y;
    let end = y + rect.h;
    while y < end {
        let rows = (end - y).min(PIXELS_PER_PACKET / rect.w);
        cmd.push_cmd(VIRGL_CCMD_RESOURCE_INLINE_WRITE, 0, 11 + rows * rect.w);
        if cmd.failed {
            return false;
        }
        cmd.words.extend_from_slice(&[
            resource,
            level,
            0,
            rect.w * 4,
            rect.w * rows * 4,
            rect.x,
            y,
            0,
            rect.w,
            rows,
            1,
        ]);
        for row in y..y + rows {
            let start = (row * rect.width + rect.x) as usize;
            cmd.words
                .extend_from_slice(&pixels[start..start + rect.w as usize]);
        }
        y += rows;
    }
    true
}

/// Write one packed level of a texture in packets of whole rows.
pub(super) fn inline_level(
    cmd: &mut CmdBuf, resource: u32, level: u32, pixels: &[u32], width: u32,
) -> bool {
    if resource == 0 || width == 0 || width > PIXELS_PER_PACKET {
        return false;
    }
    let rows = PIXELS_PER_PACKET / width;
    for (i, part) in pixels.chunks((rows * width) as usize).enumerate() {
        let height = part.len() as u32 / width;
        cmd.push_cmd(VIRGL_CCMD_RESOURCE_INLINE_WRITE, 0, 11 + part.len() as u32);
        if cmd.failed {
            return false;
        }
        cmd.words.extend_from_slice(&[
            resource, level, 0, width * 4, part.len() as u32 * 4,
            0, i as u32 * rows, 0, width, height, 1,
        ]);
        cmd.words.extend_from_slice(part);
    }
    true
}
