//! Per-address-space rendering state. The device mutex serializes all access.
//! Device resource IDs include the cursor and scanout. Only explicitly
//! attached 3D surfaces belong in a process's list.
use alloc::vec::Vec;

pub(super) struct Resource {
    pub id: u32,
    pub texel: usize,
    pub width: u32,
    pub height: u32,
    /// `None` for formats that only the 3D commands can write.
    pub shape: Option<libgpu_abi::texture::Shape>,
}

pub(super) struct Context {
    owner: u64,
    pub id: u32,
    pub resources: Vec<Resource>,
}

impl Context {
    pub fn forget(&mut self, resource: u32) -> bool {
        let Some(i) = self.resources.iter().position(|r| r.id == resource) else {
            return false;
        };
        self.resources.swap_remove(i);
        true
    }
}

#[derive(Default)]
pub(super) struct Contexts {
    last_id: u32,
    live: Vec<Context>,
}

impl Contexts {
    pub fn find(&mut self, owner: u64) -> Option<&mut Context> {
        self.live.iter_mut().find(|c| c.owner == owner)
    }

    /// Do not reuse even a failed context ID. A late host response must
    /// never name a newly created process after a page-directory recycle.
    pub fn next_id(&mut self) -> Option<u32> {
        self.last_id = self.last_id.checked_add(1)?;
        Some(self.last_id)
    }

    pub fn insert(&mut self, owner: u64, id: u32) {
        debug_assert!(self.find(owner).is_none());
        self.live.push(Context {
            owner,
            id,
            resources: Vec::new(),
        });
    }

    pub fn take(&mut self, owner: u64) -> Option<Context> {
        let i = self.live.iter().position(|c| c.owner == owner)?;
        Some(self.live.swap_remove(i))
    }
}
