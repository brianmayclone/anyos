//! Vertex/Index buffer objects (VBO/EBO).
//!
//! Manages named buffer objects: `glGenBuffers`, `glDeleteBuffers`, `glBindBuffer`,
//! `glBufferData`, `glBufferSubData`. Data is stored as raw byte `Vec<u8>`.

use crate::types::*;
use alloc::vec::Vec;

/// GL_MIN_MAP_BUFFER_ALIGNMENT applies to the base address before the
/// requested byte offset. Keep the allocation stable for the storage lifetime.
#[derive(Default)]
pub struct Bytes {
    allocation: Vec<u8>,
    start: usize,
}

impl Bytes {
    fn new(size: usize, source: Option<&[u8]>) -> Result<Self, GLenum> {
        if size == 0 {
            return Ok(Self::default());
        }
        let capacity = size.checked_add(63).ok_or(GL_OUT_OF_MEMORY)?;
        let mut allocation = Vec::new();
        allocation
            .try_reserve_exact(capacity)
            .map_err(|_| GL_OUT_OF_MEMORY)?;
        let start = (allocation.as_ptr() as usize).wrapping_neg() & 63;
        allocation.resize(start, 0);
        match source {
            Some(data) => allocation.extend_from_slice(data),
            None => allocation.resize(start + size, 0),
        }
        Ok(Self { allocation, start })
    }
}
impl core::ops::Deref for Bytes {
    type Target = [u8];
    fn deref(&self) -> &[u8] {
        &self.allocation[self.start..]
    }
}
impl core::ops::DerefMut for Bytes {
    fn deref_mut(&mut self) -> &mut [u8] {
        &mut self.allocation[self.start..]
    }
}

#[derive(Clone, Copy)]
pub struct Mapping {
    pub offset: usize,
    pub length: usize,
    pub access: GLbitfield,
}

impl GlBuffer {
    pub fn busy(&self) -> bool {
        self.mapping
            .is_some_and(|m| m.access & GL_MAP_PERSISTENT_BIT == 0)
    }

    pub fn map(
        &mut self,
        offset: usize,
        length: usize,
        access: GLbitfield,
    ) -> Result<*mut u8, GLenum> {
        let read = access & GL_MAP_READ_BIT != 0;
        let write = access & GL_MAP_WRITE_BIT != 0;
        let invalidate =
            GL_MAP_INVALIDATE_BUFFER_BIT | GL_MAP_INVALIDATE_RANGE_BIT | GL_MAP_UNSYNCHRONIZED_BIT;
        let permissions =
            GL_MAP_READ_BIT | GL_MAP_WRITE_BIT | GL_MAP_PERSISTENT_BIT | GL_MAP_COHERENT_BIT;
        if access & !(permissions | invalidate | GL_MAP_FLUSH_EXPLICIT_BIT) != 0
            || offset
                .checked_add(length)
                .is_none_or(|end| end > self.data.len())
        {
            return Err(GL_INVALID_VALUE);
        }
        let allowed = self.storage.unwrap_or(GL_MAP_READ_BIT | GL_MAP_WRITE_BIT);
        if length == 0
            || self.mapping.is_some()
            || (!read && !write)
            || read && access & invalidate != 0
            || !write && access & GL_MAP_FLUSH_EXPLICIT_BIT != 0
            || access & permissions & !allowed != 0
        {
            return Err(GL_INVALID_OPERATION);
        }
        if write {
            self.invalidate_gpu_copy();
        }
        self.mapping = Some(Mapping {
            offset,
            length,
            access,
        });
        Ok(self.data.as_mut_ptr().wrapping_add(offset))
    }

    pub fn flush(&mut self, offset: usize, length: usize) -> Result<(), GLenum> {
        let m = self.mapping.ok_or(GL_INVALID_OPERATION)?;
        if m.access & GL_MAP_FLUSH_EXPLICIT_BIT == 0 {
            return Err(GL_INVALID_OPERATION);
        }
        if offset.checked_add(length).is_none_or(|end| end > m.length) {
            return Err(GL_INVALID_VALUE);
        }
        // CPU storage is shared directly. No driver resource may survive
        // a write mapping. The next draw uploads the current contents.
        self.invalidate_gpu_copy();
        Ok(())
    }
}

/// A GL buffer object holding raw byte data.
pub struct GlBuffer {
    pub data: Bytes,
    pub mapping: Option<Mapping>,
    pub usage: GLenum,
    pub storage: Option<GLbitfield>,
    /// GPU-side virgl resource ID for persistent VBO (0 = not uploaded).
    pub gpu_res_id: u32,
    gpu_index: bool,
    created: bool,
}

impl GlBuffer {
    pub fn resident(
        &mut self,
        index: bool,
        stride: u32,
        upload: extern "C" fn(*const u8, u32, u32) -> u32,
    ) -> u32 {
        if self
            .mapping
            .is_some_and(|m| m.access & GL_MAP_WRITE_BIT != 0)
            || self.usage != GL_STATIC_DRAW
            || self.data.is_empty()
            || self.data.len() > u32::MAX as usize
        {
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

    /// Gen reserves a name until its first bind. Create makes the object immediately.
    pub fn generate(&mut self, ids: &mut [u32], created: bool) -> Result<(), GLenum> {
        let n = u32::try_from(ids.len()).map_err(|_| GL_OUT_OF_MEMORY)?;
        let end = self.next_id.checked_add(n).ok_or(GL_OUT_OF_MEMORY)?;
        self.slots
            .try_reserve((end as usize).saturating_sub(self.slots.len()))
            .map_err(|_| GL_OUT_OF_MEMORY)?;
        if self.slots.is_empty() {
            self.slots.push(None);
        }
        for id in ids {
            *id = self.next_id;
            self.next_id += 1;
            self.slots.push(Some(GlBuffer {
                data: Bytes::default(),
                mapping: None,
                usage: GL_STATIC_DRAW,
                storage: None,
                gpu_res_id: 0,
                gpu_index: false,
                created,
            }));
        }
        Ok(())
    }

    pub fn instantiate(&mut self, id: u32) -> bool {
        let Some(Some(slot)) = self.slots.get_mut(id as usize) else {
            return false;
        };
        slot.created = true;
        true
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
        if id == 0 {
            return None;
        }
        self.slots
            .get(id as usize)
            .and_then(|s| s.as_ref())
            .filter(|b| b.created)
    }

    /// Get a mutable reference to a buffer by id.
    pub fn get_mut(&mut self, id: u32) -> Option<&mut GlBuffer> {
        if id == 0 {
            return None;
        }
        self.slots
            .get_mut(id as usize)
            .and_then(|s| s.as_mut())
            .filter(|b| b.created)
    }

    pub fn allocate(
        &mut self,
        id: u32,
        size: usize,
        source: Option<&[u8]>,
        usage: GLenum,
        storage: Option<GLbitfield>,
    ) -> Result<(), GLenum> {
        let buf = self.get_mut(id).ok_or(GL_INVALID_OPERATION)?;
        if buf.storage.is_some() {
            return Err(GL_INVALID_OPERATION);
        }
        if source.is_some_and(|s| s.len() != size) {
            return Err(GL_INVALID_VALUE);
        }
        // Keep the old contents and resident VBO intact on allocation failure.
        let bytes = Bytes::new(size, source)?;
        buf.mapping = None;
        buf.invalidate_gpu_copy();
        buf.data = bytes;
        buf.usage = usage;
        buf.storage = storage;
        Ok(())
    }

    pub fn buffer_sub_data(&mut self, id: u32, offset: usize, data: &[u8]) -> Result<(), GLenum> {
        let buf = self.get_mut(id).ok_or(GL_INVALID_OPERATION)?;
        if buf.busy()
            || buf
                .storage
                .is_some_and(|flags| flags & GL_DYNAMIC_STORAGE_BIT == 0)
        {
            return Err(GL_INVALID_OPERATION);
        }
        let end = offset.checked_add(data.len()).ok_or(GL_INVALID_VALUE)?;
        let dst = buf.data.get_mut(offset..end).ok_or(GL_INVALID_VALUE)?;
        if !data.is_empty() {
            dst.copy_from_slice(data);
            buf.invalidate_gpu_copy();
        }
        Ok(())
    }

    // Server-side copies are legal even without DYNAMIC_STORAGE_BIT.
    pub fn copy(
        &mut self,
        read: u32,
        write: u32,
        src: usize,
        dst: usize,
        len: usize,
    ) -> Result<(), GLenum> {
        let input = self.get(read).ok_or(GL_INVALID_OPERATION)?;
        let output = self.get(write).ok_or(GL_INVALID_OPERATION)?;
        if input.busy() || output.busy() {
            return Err(GL_INVALID_OPERATION);
        }
        let end = src.checked_add(len).ok_or(GL_INVALID_VALUE)?;
        let limit = dst.checked_add(len).ok_or(GL_INVALID_VALUE)?;
        if end > input.data.len()
            || limit > output.data.len()
            || (read == write && src < limit && dst < end)
        {
            return Err(GL_INVALID_VALUE);
        }
        if len == 0 {
            return Ok(());
        }
        if read == write {
            self.get_mut(write).unwrap().data.copy_within(src..end, dst);
        } else {
            let (low, high) = self.slots.split_at_mut(read.max(write) as usize);
            let a = low[read.min(write) as usize].as_mut().unwrap();
            let b = high[0].as_mut().unwrap();
            let (from, to) = if read < write { (a, b) } else { (b, a) };
            to.data[dst..limit].copy_from_slice(&from.data[src..end]);
        }
        self.get_mut(write).unwrap().invalidate_gpu_copy();
        Ok(())
    }
}
