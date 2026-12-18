//! VirGL compute transport. Never accept TGSI, handles or addresses from
//! the client. A private compute context is isolated from GL clients. Keep
//! at most one warm job per device, and evict before changing address space.
use super::*;
use alloc::string::String;
use core::fmt::Write;
use libgpu_abi::{grid, Grid};

const COMPUTE: u32 = 5; // PIPE_SHADER_COMPUTE
const SHADER: u32 = 1;

pub(super) struct CachedGrid {
    owner: u64,
    ctx: u32,
    sid: u32,
    bytes: usize,
    code: [u32; grid::MAX_WORDS],
    len: usize,
}

impl CachedGrid {
    fn matches(&self, owner: u64, job: Grid<'_>) -> bool {
        // Literal values are uploaded separately and never baked into TGSI.
        self.owner == owner
            && self.bytes == job.bytes()
            && self.len == job.words().len()
            && self.code[..3] == job.words()[..3]
            && self.code[3..self.len]
                .iter()
                .step_by(2)
                .eq(job.words()[3..].iter().step_by(2))
    }
}

fn packets(job: Grid<'_>, sid: u32) -> Option<Vec<u32>> {
    let code = &job.words()[3..];
    let mut text = String::new();
    text.try_reserve(2048).ok()?;
    writeln!(text, "COMP\nPROPERTY CS_FIXED_BLOCK_WIDTH {}", job.local()).ok()?;
    text.push_str(
        "PROPERTY CS_FIXED_BLOCK_HEIGHT 1\nPROPERTY CS_FIXED_BLOCK_DEPTH 1\n\
                   DCL SV[0], BLOCK_ID\nDCL SV[1], THREAD_ID\nDCL BUFFER[0]\nDCL TEMP[0..16]\n",
    );
    let literals = code
        .chunks_exact(2)
        .filter(|p| p[0] == grid::LITERAL)
        .count();
    if literals > 0 {
        writeln!(text, "DCL CONST[0..{}]", literals - 1).ok()?;
    }
    writeln!(text, "IMM[0] UINT32 {{{}, 2, 31, 0}}", job.local()).ok()?;
    text.push_str(
        "UMUL TEMP[0].x, SV[0].xxxx, IMM[0].xxxx\n\
                   UADD TEMP[0].x, TEMP[0].xxxx, SV[1].xxxx\n\
                   SHL TEMP[16].x, TEMP[0].xxxx, IMM[0].yyyy\n\
                   LOAD TEMP[1].x, BUFFER[0], TEMP[16].xxxx\n",
    );
    let mut imm = 0;
    for (i, pair) in code.chunks_exact(2).enumerate() {
        let dst = i + 2;
        let a = (pair[0] >> 8) & 255;
        let mut b = pair[0] >> 16;
        let op = match pair[0] & 255 {
            grid::LITERAL => {
                writeln!(text, "MOV TEMP[{dst}].x, CONST[{imm}].xxxx").ok()?;
                imm += 1;
                continue;
            }
            grid::ADD => "UADD",
            grid::SUB => {
                writeln!(text, "INEG TEMP[{dst}].x, TEMP[{b}].xxxx").ok()?;
                b = dst as u32;
                "UADD"
            }
            grid::MUL => "UMUL",
            grid::XOR => "XOR",
            grid::AND => "AND",
            grid::OR => "OR",
            grid::SHL | grid::SHR => {
                // Both backends define the shift count modulo 32.
                writeln!(text, "AND TEMP[{dst}].x, TEMP[{b}].xxxx, IMM[0].zzzz").ok()?;
                b = dst as u32;
                if pair[0] & 255 == grid::SHL {
                    "SHL"
                } else {
                    "USHR"
                }
            }
            _ => return None,
        };
        writeln!(text, "{op} TEMP[{dst}].x, TEMP[{a}].xxxx, TEMP[{b}].xxxx").ok()?;
    }
    writeln!(
        text,
        "STORE BUFFER[0].x, TEMP[16].xxxx, TEMP[{}].xxxx\nEND",
        job.output()
    )
    .ok()?;
    text.push('\0');
    let len = text.len().div_ceil(4);
    let mut words = Vec::new();
    words.try_reserve_exact(len + 26).ok()?;
    // CREATE_OBJECT(SHADER), followed by NUL-terminated TGSI, padded to dwords.
    words.extend_from_slice(&[
        ((5 + len as u32) << 16) | (4 << 8) | 1,
        SHADER,
        COMPUTE,
        text.len() as u32,
        1024,
        0,
    ]);
    for part in text.as_bytes().chunks(4) {
        let mut word = [0; 4];
        word[..part.len()].copy_from_slice(part);
        words.push(u32::from_le_bytes(word));
    }
    words.extend_from_slice(&[
        (2 << 16) | 31,
        SHADER,
        COMPUTE, // BIND_SHADER
        (5 << 16) | 34,
        COMPUTE,
        0,
        0,
        job.bytes() as u32,
        sid, // SET_SHADER_BUFFERS
    ]);
    Some(words)
}

fn launch<'a>(job: Grid<'_>, words: &'a mut [u32; 70]) -> &'a [u32] {
    let mut pos = 3;
    for pair in job.words()[3..].chunks_exact(2) {
        if pair[0] == grid::LITERAL {
            words[pos] = pair[1];
            pos += 4;
        }
    }
    if pos > 3 {
        words[..3].copy_from_slice(&[(((pos - 1) as u32) << 16) | 12, COMPUTE, 0]);
    } else {
        pos = 0;
    }
    words[pos..pos + 11].copy_from_slice(&[
        (8 << 16) | 37,
        job.local(),
        1,
        1,
        job.groups(),
        1,
        1,
        0,
        0,
        (1 << 16) | 36,
        (1 << 1) | (1 << 12),
    ]);
    &words[..pos + 11]
}

impl VirtioGpu {
    /// Capset 2 starts with the 77 dwords of v1. Check advertised limits
    /// and then require a real round trip. A 3D feature bit is insufficient.
    pub(super) fn probe_grid(&mut self) -> bool {
        if !self.virgl_capable {
            return false;
        }
        let mut request = [0u64; 4];
        request[0] = VIRTIO_GPU_CMD_GET_CAPSET as u64;
        request[3] = 2 | (2 << 32);
        let mut caps = [0u32; 121];
        let payload = unsafe { self.resp_buf_ptr().add(24) };
        unsafe {
            core::ptr::write_bytes(payload, 0, core::mem::size_of_val(&caps));
        }
        let bytes = unsafe { core::slice::from_raw_parts(request.as_ptr().cast(), 32) };
        if self.send_ctrl_cmd(bytes) != VIRTIO_GPU_RESP_OK_CAPSET {
            return false;
        }
        unsafe {
            core::ptr::copy_nonoverlapping(payload.cast::<u32>(), caps.as_mut_ptr(), caps.len());
        }
        if caps[0] != 2
            || caps[98] & (1 << 7) == 0
            || caps[108] == 0
            || caps[113] < 256
            || caps[115] < 65535
            || caps[118] < 256
        {
            return false;
        }
        // The boot probe has no process owner. Release it unconditionally.
        grid::probe(|job, data| self.dispatch_grid(0, job, data))
    }

    pub(super) fn run_grid(&mut self, job: Grid<'_>, data: &mut [u8]) -> bool {
        let owner = Self::current_owner();
        owner != 0 && self.dispatch_grid(owner, job, data)
    }

    fn send_grid(&mut self, ctx: u32, words: &[u32]) -> bool {
        let bytes = unsafe {
            core::slice::from_raw_parts(words.as_ptr().cast(), core::mem::size_of_val(words))
        };
        self.cmd_submit_3d(bytes, ctx)
    }

    fn prepare_grid(&mut self, owner: u64, job: Grid<'_>) -> Option<CachedGrid> {
        if let Some(old) = self.grid_cache.take() {
            if old.matches(owner, job) {
                return Some(old);
            }
            if !self.drop_grid(old) {
                return None;
            }
        }
        let sid = self.next_resource_id;
        self.next_resource_id = sid.checked_add(1)?;
        let words = packets(job, sid)?;
        let ctx = self.contexts.next_id()?;
        if !self.cmd_ctx_create(ctx) {
            return None;
        }
        if !self.cmd_resource_create_3d(sid, 0, 64, 1 << 14, job.bytes() as u32, 1, 1, 1, 0, 0, 0) {
            self.cmd_ctx_destroy(ctx);
            return None;
        }
        if !self.cmd_ctx_attach_resource(ctx, sid) || !self.send_grid(ctx, &words) {
            self.cmd_ctx_destroy(ctx);
            self.cmd_resource_unref(sid);
            return None;
        }
        if owner != 0 {
            super::super::register_3d_owner(owner);
        }
        let mut code = [0; grid::MAX_WORDS];
        let len = job.words().len();
        code[..len].copy_from_slice(job.words());
        Some(CachedGrid {
            owner,
            ctx,
            sid,
            bytes: job.bytes(),
            code,
            len,
        })
    }

    fn drop_grid(&mut self, cached: CachedGrid) -> bool {
        let detached = self.cmd_ctx_detach_resource(cached.ctx, cached.sid);
        self.cmd_resource_unref(cached.sid);
        self.cmd_ctx_destroy(cached.ctx) && detached
    }

    pub(super) fn release_grid(&mut self, owner: u64) {
        if self.grid_cache.as_ref().is_some_and(|c| c.owner == owner) {
            if let Some(cached) = self.grid_cache.take() {
                self.drop_grid(cached);
            }
        }
    }

    fn dispatch_grid(&mut self, owner: u64, job: Grid<'_>, data: &mut [u8]) -> bool {
        if data.len() != job.bytes() || self.staging_pages == 0 {
            return false;
        }
        let Some(cached) = self.prepare_grid(owner, job) else {
            return false;
        };
        let mut packet = [0; 70];
        // The literal-only program overwrites every word. No input
        // transfer is necessary even when the previous color differs.
        let fill = matches!(job.words(), [grid::MAGIC, _, 2, grid::LITERAL, _]);
        let ok = (fill || self.grid_transfer(cached.ctx, cached.sid, data, true))
            && self.send_grid(cached.ctx, launch(job, &mut packet))
            && self.grid_transfer(cached.ctx, cached.sid, data, false);
        if ok && owner != 0 {
            self.grid_cache = Some(cached);
            true
        } else {
            self.drop_grid(cached) && ok
        }
    }

    // PIPE_BUFFER transfers use byte offsets on X. A synchronous read
    // maps the updated buffer after the barrier and waits for completion.
    fn grid_transfer(&mut self, ctx: u32, sid: u32, data: &mut [u8], upload: bool) -> bool {
        let span = data.len().min(self.staging_pages * 4096);
        if !self.cmd_attach_backing(sid, self.cmd_3d_buf, span.div_ceil(4096)) {
            return false;
        }
        let staging = self.cmd_3d_buf_ptr();
        let ok = data.chunks_mut(span).enumerate().all(|(i, part)| {
            let x = (i * span) as u32;
            let n = part.len() as u32;
            if upload {
                unsafe {
                    core::ptr::copy_nonoverlapping(part.as_ptr(), staging, part.len());
                }
                self.cmd_transfer_to_host_3d(sid, x, 0, 0, n, 1, 1, 0, 0, 0, 0, ctx)
            } else {
                unsafe {
                    core::ptr::write_bytes(staging, 0, part.len());
                }
                if !self.cmd_transfer_from_host_3d(sid, x, 0, 0, n, 1, 1, 0, 0, 0, 0, ctx) {
                    return false;
                }
                unsafe {
                    core::ptr::copy_nonoverlapping(staging, part.as_mut_ptr(), part.len());
                }
                true
            }
        });
        self.cmd_detach_backing(sid) && ok
    }
}
