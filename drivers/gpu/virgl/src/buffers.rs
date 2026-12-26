// SPDX-License-Identifier: MIT
//! Large vertex and index buffers. A program that replaces one in each
//! picture gets the same few resources in turn, and the contents travel as a
//! transfer of memory instead of commands.

use super::commands::{inline_write, CmdBuf};
use super::{PIPE_BUFFER, PIPE_FORMAT_R8_UNORM};
use alloc::vec::Vec;

/// Smaller ones share a submission with the commands and are not kept.
const LARGE: u32 = 64 * 1024;
const PIECE: usize = 1 << 20;
const MAX_IDLE: usize = 8;
const MAX_IDLE_BYTES: u64 = 32 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Buffer {
    id: u32,
    bytes: u32,
    bind: u32,
}

#[derive(Default)]
pub(super) struct Buffers {
    used: Vec<Buffer>,
    /// Oldest first, with the number of batches after which no command
    /// that names the buffer is waiting here any more.
    idle: Vec<(Buffer, u64)>,
}

/// Room for a bit more, so a slightly different length finds a buffer too.
fn room(len: u32) -> Option<u32> {
    len.checked_next_multiple_of(len.checked_next_power_of_two()? / 8)
}

fn create(bytes: u32, bind: u32) -> Option<u32> {
    let id = libsyscall::gpu_3d_resource_create(PIPE_BUFFER, PIPE_FORMAT_R8_UNORM, bind, bytes, 1);
    (id != u32::MAX && id != 0).then_some(id)
}

/// The kernel copies the data and answers when the card has it.
fn transfer(resource: u32, data: &[u8]) -> bool {
    data.chunks(PIECE).enumerate().all(|(i, part)| {
        let w = part.len() as u32;
        let x = (i * PIECE) as u32;
        libsyscall::gpu_3d_surface_write(&libsyscall::SurfaceWrite { resource, x, w, h: 1, stride: w, ..Default::default() }, part)
    })
}

impl Buffers {
    /// A resource with this content, or 0.
    pub fn upload(&mut self, cmd: &mut CmdBuf, data: &[u8], bind: u32) -> u32 {
        let Ok(len) = u32::try_from(data.len()) else { return 0 };
        let large = len >= LARGE;
        let Some(bytes) = (if large { room(len) } else { Some(len) }) else { return 0 };
        let Some(id) = self.take(bytes, bind, cmd.batches).or_else(|| create(bytes, bind)) else { return 0 };
        // Not every kernel or card takes the transfer.
        if !(large && transfer(id, data)) && (!inline_write(cmd, id, data) || cmd.submit() != 0) {
            libsyscall::gpu_3d_resource_destroy(id);
            return 0;
        }
        if large {
            self.used.push(Buffer { id, bytes, bind });
        }
        id
    }

    fn take(&mut self, bytes: u32, bind: u32, batches: u64) -> Option<u32> {
        let mut fitting = self.idle.iter().enumerate()
            .filter(|(_, (b, after))| (b.bytes, b.bind) == (bytes, bind) && *after <= batches)
            .map(|(i, _)| i);
        // The two newest stay aside, so the card has time to finish with them.
        let oldest = fitting.next()?;
        fitting.nth(1)?;
        Some(self.idle.remove(oldest).0.id)
    }

    /// The program is done with it, but waiting commands may still name it.
    pub fn release(&mut self, cmd: &mut CmdBuf, id: u32) {
        let Some(i) = self.used.iter().position(|b| b.id == id) else {
            cmd.flush();
            libsyscall::gpu_3d_resource_destroy(id);
            return;
        };
        self.idle.push((self.used.swap_remove(i), cmd.batches + !cmd.words.is_empty() as u64));
        while self.idle.len() > MAX_IDLE || self.idle.iter().map(|(b, _)| b.bytes as u64).sum::<u64>() > MAX_IDLE_BYTES {
            let (old, after) = self.idle.remove(0);
            if after > cmd.batches {
                cmd.flush();
            }
            libsyscall::gpu_3d_resource_destroy(old.id);
        }
    }

    /// After the subcontext is gone. Buffers in use belong to libgl.
    pub fn destroy_idle(&mut self) {
        for (buffer, _) in self.idle.drain(..) {
            libsyscall::gpu_3d_resource_destroy(buffer.id);
        }
    }
}
