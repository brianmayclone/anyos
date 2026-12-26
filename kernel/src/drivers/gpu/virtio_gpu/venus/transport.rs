//! Isolated HOST3D storage. Slot 0 is reserved for kernel diagnostics.
//! No process can choose its aperture offset, device ID or context ID.
use super::*;

use super::aperture::Aperture;
#[derive(Default)]
pub(crate) struct Transport {
    pub(crate) bytes: u64,
    busy: u128,
    clients: Vec<Client>,
    /// Counts ended programs that had memory here.
    ended: u64,
}
impl Transport {
    pub(crate) fn has_leftovers(&self) -> bool {
        self.clients.iter().any(Client::ended)
    }
}
struct Client {
    /// The address space, always even. Odd once the program has ended.
    owner: u64,
    aperture: Aperture,
    quarantine: bool,
    blobs: Vec<Blob>,
    rings: Vec<(u64, u32, u32)>,
    /// The log already says that this program got no more rings.
    refused: bool,
    instances: Vec<u32>,
}
impl Client {
    fn ended(&self) -> bool {
        self.owner & 1 != 0
    }
}
struct Blob {
    id: u32,
    context: u32,
    shareable: bool,
    attached: Vec<u32>,
    ring_capacity: u32,
    mapped: bool,
    offset: u64,
    size: u64,
    /// Where the program sees it, 0 before that.
    address: u64,
    state: State,
}
#[derive(Clone, Copy, PartialEq)]
enum State {
    Used,
    /// The program is giving it back. Some of its pages may be gone already.
    Leaving,
    /// No page shows it any more, the host still has it.
    Gone,
}
/// Resources of one program.
const BLOBS: usize = 1024;
/// Command rings of one program. Mesa makes one for every thread that creates
/// pipelines, and the host runs a thread for each.
const RINGS: usize = 64;
fn bytes(words: &[u64]) -> &[u8] {
    unsafe { core::slice::from_raw_parts(words.as_ptr().cast(), core::mem::size_of_val(words)) }
}
impl VirtioGpu {
    fn venus_client(&mut self, owner: u64) -> Option<&mut Client> {
        let pool = &mut self.venus_transport;
        if !pool.clients.iter().any(|c| c.owner == owner) {
            pool.clients.push(Client {
                owner,
                aperture: Aperture::default(),
                quarantine: false,
                blobs: Vec::new(),
                rings: Vec::new(),
                refused: false,
                instances: Vec::new(),
            });
        }
        pool.clients.iter_mut().find(|c| c.owner == owner)
    }

    // Legacy operations use the process default. Additional instances must
    // always match a live renderer in this address space.
    fn venus_context(&mut self, owner: u64, instance: u32) -> Option<u32> {
        if instance == 0 {
            self.venus_contexts.find(owner).map(|c| c.id)
        } else {
            self.venus_transport
                .clients
                .iter()
                .find(|c| c.owner == owner)?
                .instances
                .contains(&instance)
                .then_some(instance)
        }
    }

    pub(in super::super) fn venus_renderer(&mut self, destroy: u32) -> Option<u32> {
        if self.venus_version == 0 {
            return None;
        }
        let owner = Self::current_owner();
        if destroy != 0 {
            self.venus_context(owner, destroy)?;
            if !self.cmd_ctx_destroy(destroy) {
                return None;
            }
            let c = self.venus_client(owner)?;
            c.instances.retain(|&id| id != destroy);
            c.rings.retain(|r| r.2 != destroy);
            for b in &mut c.blobs {
                b.attached.retain(|&id| id != destroy);
                if b.context == destroy {
                    b.context = 0;
                }
            }
            return Some(1);
        }
        if self.venus_client(owner)?.instances.len() >= 4 {
            return None;
        }
        super::super::super::register_3d_owner(owner);
        let id = self.contexts.next_id()?;
        if !self.cmd_ctx_create(id, VENUS_CAPSET) {
            return None;
        }
        self.venus_client(owner)?.instances.push(id);
        Some(id)
    }

    pub(in super::super) fn venus_share(&mut self, instance: u32, id: u32) -> Option<()> {
        let owner = Self::current_owner();
        let ctx = self.venus_context(owner, instance)?;
        let blobs = &self.venus_client(owner)?.blobs;
        let i = blobs.iter().position(|b| b.id == id && b.shareable && b.state == State::Used)?;
        if blobs[i].context == ctx || blobs[i].attached.contains(&ctx) {
            return Some(());
        }
        if !self.cmd_ctx_attach_resource(ctx, id) {
            return None;
        }
        self.venus_client(owner)?.blobs[i].attached.push(ctx);
        Some(())
    }

    pub(in super::super) fn venus_allocate(
        &mut self,
        instance: u32,
        size: u32,
        memory: u64,
        export: Option<bool>,
    ) -> Option<(u64, u32)> {
        if size == 0 || size > 256 << 20 || (memory == 0 && size > 4 << 20) {
            return None;
        }
        let size = (size as u64 + 4095) & !4095;
        let mapped = export.unwrap_or(true);
        let owner = Self::current_owner();
        let ctx = self.venus_context(owner, instance)?;
        self.venus_client(owner)?;
        let start = virtual_mem::virt_to_phys(VirtAddr::new(self.venus_aperture))?;
        if size > Aperture::longest(self.venus_transport.bytes) {
            return None;
        }
        while self.venus_client(owner)?.blobs.len() >= BLOBS {
            if !self.venus_client(owner)?.blobs.iter().any(|b| b.state == State::Gone) {
                return None;
            }
            // The number is free even if the place in the window is not.
            self.venus_reap(owner);
        }
        let offset = loop {
            let pool = &mut self.venus_transport;
            let client = pool.clients.iter_mut().find(|c| c.owner == owner)?;
            if let Some(offset) = client.aperture.reserve(&mut pool.busy, pool.bytes, size) {
                break offset;
            }
            if !self.venus_reap(owner) {
                return None;
            }
        };
        let phys = start.checked_add(offset)?;
        phys.checked_add(size)?;
        let id = self.next_resource_id;
        self.next_resource_id = id.checked_add(1)?;
        if self.send_ctrl_cmd(bytes(&[
            CREATE_BLOB,
            0,
            ctx as u64,
            id as u64 | 2 << 32,
            // HOST3D device-local exports only need SHAREABLE.
            mapped as u64 | (export.is_some() as u64) << 1,
            memory,
            size,
        ])) != VIRTIO_GPU_RESP_OK_NODATA
        {
            return None;
        }
        if mapped && self.ctrl_reply(bytes(&[MAP_BLOB, 0, 0, id as u64, offset])) != (MAP_INFO, 32)
        {
            // A short response does not establish whether the host installed
            // the mapping. Never reuse this slot if cleanup is uncertain.
            let unmapped = self.send_ctrl_cmd(bytes(&[UNMAP_BLOB, 0, 0, id as u64]))
                == VIRTIO_GPU_RESP_OK_NODATA;
            let released = self.cmd_resource_unref(id);
            if !unmapped || !released {
                self.venus_transport
                    .clients
                    .iter_mut()
                    .find(|c| c.owner == owner)?
                    .quarantine = true;
            }
            return None;
        }
        // Published resources stay until the program gives them back or ends.
        let client = self
            .venus_transport
            .clients
            .iter_mut()
            .find(|c| c.owner == owner)?;
        client.blobs.push(Blob {
            id,
            context: ctx,
            shareable: export.is_some(),
            attached: Vec::new(),
            ring_capacity: 0,
            mapped,
            offset,
            size,
            address: 0,
            state: State::Used,
        });
        if !self.cmd_ctx_attach_resource(ctx, id) {
            return None;
        }
        if !mapped {
            return Some((0, id));
        }
        // Programs of 32 bits can only address the region below 4 GiB.
        use crate::task::abi::AbiPersonality::{LinuxI386, WindowsI386};
        let pd = PhysAddr::new(owner);
        let addr = if matches!(crate::task::scheduler::current_thread_abi(), WindowsI386 | LinuxI386) {
            crate::memory::vma::alloc_region(pd, u32::try_from(size).ok()?)? as u64
        } else {
            crate::memory::vma::alloc_region64(pd, size)?
        };
        for off in (0..size).step_by(4096) {
            if !virtual_mem::map_private_device_page(
                VirtAddr::new(addr + off),
                PhysAddr::new(phys + off),
            ) {
                return None;
            }
        }
        // Only a fully attached and mapped resource may be used for a ring.
        let client = self
            .venus_transport
            .clients
            .iter_mut()
            .find(|c| c.owner == owner)?;
        let blob = client.blobs.last_mut()?;
        blob.address = addr;
        if memory == 0 {
            blob.ring_capacity = size as u32;
        }
        Some((addr, id))
    }

    /// First half of giving memory back. Returns its place in the window and
    /// its size. The caller then takes the pages out of the program, without
    /// the GPU lock, and calls `venus_drop`. If the program ends in between,
    /// `venus_retire` cleans up.
    pub(in super::super) fn venus_leave(&mut self, instance: u32, id: u32, address: u64) -> Option<(u64, u64)> {
        let owner = Self::current_owner();
        let ctx = self.venus_context(owner, instance)?;
        let start = virtual_mem::virt_to_phys(VirtAddr::new(self.venus_aperture))?;
        let client = self.venus_client(owner)?;
        if client.rings.iter().any(|r| r.1 == id) {
            return None;
        }
        let blob = client.blobs.iter_mut().find(|b| {
            b.id == id && b.context == ctx && b.mapped && b.state == State::Used && address != 0 && b.address == address
        })?;
        blob.state = State::Leaving;
        Some((start + blob.offset, blob.size))
    }

    /// Where in the window the memory is that the current program got at this
    /// address, and how much follows. Not for the memory of rings.
    pub(in super::super) fn venus_place(&mut self, address: u64) -> Option<(u64, u64)> {
        let start = virtual_mem::virt_to_phys(VirtAddr::new(self.venus_aperture))?;
        let client = self.venus_client(Self::current_owner())?;
        let blob = client.blobs.iter().find(|b| b.mapped && b.state == State::Used && b.address != 0 && (b.address..b.address + b.size).contains(&address))?;
        let inside = address - blob.address;
        (!client.rings.iter().any(|r| r.1 == blob.id)).then_some((start + blob.offset + inside, blob.size - inside))
    }

    /// Second half. `gone`: no page of the program shows this memory any more.
    pub(in super::super) fn venus_drop(&mut self, id: u32, gone: bool) -> bool {
        let owner = Self::current_owner();
        let Some(client) = self.venus_client(owner) else { return false };
        let Some(blob) = client.blobs.iter_mut().find(|b| b.id == id && b.state == State::Leaving) else {
            return false;
        };
        if !gone {
            // Something else lies there or the program has moved parts. Host
            // memory and place stay until the program ends.
            return false;
        }
        blob.state = State::Gone;
        true
    }

    /// Let the host drop memory that a program has given back, that of `owner`
    /// first. Returns whether a place in the window became free. QEMU takes
    /// milliseconds to take a mapping out, because it waits until none of its
    /// threads uses it, and answers nobody meanwhile. So this only happens
    /// when a place or a number is needed.
    fn venus_reap(&mut self, owner: u64) -> bool {
        // Every round takes one resource off a list.
        loop {
            let clients = &mut self.venus_transport.clients;
            let gone = |c: &Client| c.blobs.iter().position(|b| b.state == State::Gone);
            let own = clients.iter().position(|c| c.owner == owner && gone(c).is_some());
            let Some(at) = own.or_else(|| clients.iter().position(|c| gone(c).is_some())) else { return false };
            let Some(i) = gone(&clients[at]) else { return false };
            if self.venus_take_back(at, i) {
                return true;
            }
        }
    }

    /// Let the host drop one block. Returns whether its place became free.
    fn venus_take_back(&mut self, at: usize, i: usize) -> bool {
        let blob = self.venus_transport.clients[at].blobs.remove(i);
        let mut ok = true;
        for ctx in blob.attached.into_iter().chain([blob.context]).filter(|&ctx| ctx != 0) {
            ok &= self.cmd_ctx_detach_resource(ctx, blob.id);
        }
        ok &= !blob.mapped
            || self.send_ctrl_cmd(bytes(&[UNMAP_BLOB, 0, 0, blob.id as u64])) == VIRTIO_GPU_RESP_OK_NODATA;
        ok &= self.cmd_resource_unref(blob.id);
        let pool = &mut self.venus_transport;
        let client = &mut pool.clients[at];
        // The host may still show the old memory there.
        client.quarantine |= !ok;
        // If a renderer of an ended program did not go, none of its places is safe.
        if !ok || client.ended() && client.quarantine {
            return false;
        }
        client.aperture.give_back(&mut pool.busy, pool.bytes, blob.offset, blob.size);
        true
    }

    /// The program has ended. Its renderers go now, its memory follows block by
    /// block in `venus_leftovers`, or earlier if someone needs the place.
    pub(in super::super) fn venus_retire(&mut self, owner: u64, mut ok: bool) {
        let pool = &mut self.venus_transport;
        let Some(at) = pool.clients.iter().position(|c| c.owner == owner) else { return };
        // The next program may get the same address space.
        pool.ended += 2;
        let client = &mut pool.clients[at];
        client.owner = pool.ended | 1;
        client.rings.clear();
        for blob in &mut client.blobs {
            blob.context = 0;
            blob.attached.clear();
            blob.state = State::Gone;
        }
        for ctx in core::mem::take(&mut client.instances) {
            ok &= self.cmd_ctx_destroy(ctx);
        }
        self.venus_transport.clients[at].quarantine |= !ok;
    }

    /// Take back blocks of ended programs for about 8 ms. Returns whether there
    /// may be more.
    pub(in super::super) fn venus_leftovers(&mut self) -> bool {
        use crate::arch::hal;
        let start = hal::timer_current_ticks();
        while let Some(at) = self.venus_transport.clients.iter().position(Client::ended) {
            if hal::timer_current_ticks().wrapping_sub(start) >= (hal::timer_frequency_hz() as u32 / 125).max(1) {
                return true;
            }
            if !self.venus_transport.clients[at].blobs.is_empty() {
                self.venus_take_back(at, 0);
                continue;
            }
            let pool = &mut self.venus_transport;
            let client = pool.clients.swap_remove(at);
            if !client.quarantine {
                client.aperture.release(&mut pool.busy);
            }
        }
        false
    }

    pub(in super::super) fn venus_submit(&mut self, instance: u32, w: &[u32]) -> bool {
        let owner = Self::current_owner();
        let Some(ctx) = self.venus_context(owner, instance) else {
            return false;
        };
        let Some(c) = self
            .venus_transport
            .clients
            .iter_mut()
            .find(|c| c.owner == owner)
        else {
            return false;
        };
        if w.len() < 4 || w[1] != 0 {
            return false;
        }
        let ring = w[2] as u64 | (w[3] as u64) << 32;
        let pos = c.rings.iter().position(|v| v.0 == ring && v.2 == ctx);
        if w[0] == 188 && pos.is_none() && c.rings.len() >= RINGS {
            // The driver gives the thread an error instead of a ring.
            if !core::mem::replace(&mut c.refused, true) {
                crate::serial_println!("venus: a program already has {RINGS} command rings, it gets no more");
            }
            return false;
        }
        match (w[0], w.len(), pos) {
            (188, 35, None) if ring != 0 => {
                let n = w[29];
                if !n.is_power_of_two()
                    || !(4096..=1 << 20).contains(&n)
                    || w[4..12] != [1, 0, 1000384000, 1, 0, 1000384006, 0, 0]
                    || w[12] == 0
                    || w[13] != 0
                    || !c
                        .blobs
                        .iter()
                        .any(|b| b.context == ctx && b.id == w[14] && b.state == State::Used && b.ring_capacity >= n + 196)
                    || c.rings.iter().any(|v| v.1 == w[14])
                    || w[15..]
                        != [
                            0,
                            0,
                            n + 196,
                            0,
                            1000000,
                            0,
                            0,
                            0,
                            64,
                            0,
                            128,
                            0,
                            192,
                            0,
                            n,
                            0,
                            n + 192,
                            0,
                            4,
                            0,
                        ]
                {
                    return false;
                }
            }
            (189, 4, Some(_)) => {}
            (190, 6, Some(_)) if w[5] == 0 => {}
            (251, 6, Some(_)) => {}
            _ => return false,
        }
        let data =
            unsafe { core::slice::from_raw_parts(w.as_ptr().cast(), core::mem::size_of_val(w)) };
        if !self.cmd_submit_3d(data, ctx) {
            return false;
        }
        let Some(c) = self
            .venus_transport
            .clients
            .iter_mut()
            .find(|c| c.owner == owner)
        else {
            return false;
        };
        match (w[0], pos) {
            (188, None) => c.rings.push((ring, w[14], ctx)),
            (189, Some(i)) => {
                c.rings.swap_remove(i);
            }
            _ => {}
        }
        true
    }
}
