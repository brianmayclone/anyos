//! Vertex/Index buffer objects (VBO/EBO).
//!
//! Manages named buffer objects: `glGenBuffers`, `glDeleteBuffers`, `glBindBuffer`,
//! `glBufferData`, `glBufferSubData`. Data is stored as raw byte `Vec<u8>`.

use alloc::vec::Vec;
use crate::types::*;

/// A GL buffer object holding raw byte data.
pub struct GlBuffer {
    pub data: Vec<u8>,
    pub usage: GLenum,
    /// GPU-side virgl resource ID for persistent VBO (0 = not uploaded).
    pub gpu_res_id: u32,
    gpu_index: bool,
}

impl GlBuffer {
    pub fn resident(
        &mut self, index: bool, stride: u32, upload: extern "C" fn(*const u8, u32, u32) -> u32,
    ) -> u32 {
        if self.usage != GL_STATIC_DRAW || self.data.is_empty() || self.data.len() > u32::MAX as usize {
            return 0;
        }
        // A GL name can switch between ARRAY_BUFFER and ELEMENT_ARRAY_BUFFER.
        // Host resources have a bind type, so recreate them in that case.
        if self.gpu_index != index {
            self.invalidate_gpu_copy();
            self.gpu_index = index;
        }
        if self.gpu_res_id == 0 {
            self.gpu_res_id = upload(self.data.as_ptr(), self.data.len() as u32, stride);
        }
        self.gpu_res_id
    }

    fn invalidate_gpu_copy(&mut self) {
        let handle = core::mem::take(&mut self.gpu_res_id);
        if handle != 0 {
            if let Some(destroy) = crate::drv_loader::drv().and_then(|d| d.drv_destroy_vbo) {
                destroy(handle);
            }
        }
    }
}

impl Drop for GlBuffer {
    fn drop(&mut self) {
        self.invalidate_gpu_copy();
    }
}

/// Storage for all buffer objects.
pub struct BufferStore {
    /// Slot 0 is unused (id 0 = unbound). Slots 1..N hold buffer objects.
    slots: Vec<Option<GlBuffer>>,
    next_id: u32,
}

impl BufferStore {
    /// Create an empty buffer store.
    pub fn new() -> Self {
        Self {
            slots: Vec::new(),
            next_id: 1,
        }
    }

    /// Generate `n` buffer names, writing them to `ids`.
    pub fn gen(&mut self, n: i32, ids: &mut [u32]) {
        for i in 0..(n as usize).min(ids.len()) {
            let id = self.next_id;
            self.next_id += 1;
            // Ensure slot exists
            while self.slots.len() <= id as usize {
                self.slots.push(None);
            }
            self.slots[id as usize] = Some(GlBuffer {
                data: Vec::new(),
                usage: GL_STATIC_DRAW,
                gpu_res_id: 0,
                gpu_index: false,
            });
            ids[i] = id;
        }
    }

    /// Delete buffer objects by id.
    pub fn delete(&mut self, n: i32, ids: &[u32]) {
        for i in 0..(n as usize).min(ids.len()) {
            let id = ids[i] as usize;
            if id > 0 && id < self.slots.len() {
                self.slots[id] = None;
            }
        }
    }

    /// Get a reference to a buffer's data by id.
    pub fn get(&self, id: u32) -> Option<&GlBuffer> {
        if id == 0 { return None; }
        self.slots.get(id as usize).and_then(|s| s.as_ref())
    }

    /// Get a mutable reference to a buffer by id.
    pub fn get_mut(&mut self, id: u32) -> Option<&mut GlBuffer> {
        if id == 0 { return None; }
        self.slots.get_mut(id as usize).and_then(|s| s.as_mut())
    }

    /// Upload data into a buffer (glBufferData).
    /// Invalidates any existing GPU resource so it gets re-uploaded on next draw.
    pub fn buffer_data(&mut self, id: u32, data: &[u8], usage: GLenum) {
        if let Some(buf) = self.get_mut(id) {
            buf.data.clear();
            buf.data.extend_from_slice(data);
            buf.usage = usage;
            // Mark GPU resource as stale — will be re-uploaded on next draw
            buf.invalidate_gpu_copy();
        }
    }

    /// Update a sub-region of a buffer (glBufferSubData).
    pub fn buffer_sub_data(&mut self, id: u32, offset: usize, data: &[u8]) {
        if let Some(buf) = self.get_mut(id) {
            let Some(end) = offset.checked_add(data.len()) else { return; };
            if end <= buf.data.len() && !data.is_empty() {
                buf.data[offset..end].copy_from_slice(data);
                buf.invalidate_gpu_copy();
            }
        }
    }
}
