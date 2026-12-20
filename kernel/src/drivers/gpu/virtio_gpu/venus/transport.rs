//! Isolated HOST3D storage. Slot 0 is reserved for kernel diagnostics.
//! No process can choose its aperture offset, device ID or context ID.
use super::*;

const SLOT: u64 = 16 << 20;
#[derive(Default)]
pub(crate) struct Transport {
    pub(crate) bytes: u64,
    busy: u32,
    clients: Vec<Client>,
}
struct Client {
    owner: u64,
    slot: u32,
    used: u64,
    quarantine: bool,
    blobs: Vec<Blob>,
    rings: Vec<(u64, u32)>,
}
struct Blob {
    id: u32,
    ring_capacity: u32,
    mapped: bool,
}
fn bytes(words: &[u64]) -> &[u8] {
    unsafe { core::slice::from_raw_parts(words.as_ptr().cast(), core::mem::size_of_val(words)) }
}
impl VirtioGpu {
    pub(in super::super) fn venus_allocate(
        &mut self,
        size: u32,
        memory: u64,
        export: Option<bool>,
    ) -> Option<(u64, u32)> {
        if size == 0 || size > 4 << 20 {
            return None;
        }
        let size = (size as u64 + 4095) & !4095;
        let mapped = export.unwrap_or(true);
        let owner = Self::current_owner();
        let ctx = self.venus_contexts.find(owner)?.id;
        let start = virtual_mem::virt_to_phys(VirtAddr::new(self.venus_aperture))?;
        let pool = &mut self.venus_transport;
        if !pool.clients.iter().any(|c| c.owner == owner) {
            let slot = (1..32)
                .find(|i| pool.busy & (1 << i) == 0 && (*i as u64 + 1) * SLOT <= pool.bytes)?;
            pool.busy |= 1 << slot;
            pool.clients.push(Client {
                owner,
                slot,
                used: 0,
                quarantine: false,
                blobs: Vec::new(),
                rings: Vec::new(),
            });
        }
        let client = pool.clients.iter_mut().find(|c| c.owner == owner)?;
        if client.blobs.len() >= 64 || client.used + size > SLOT {
            return None;
        }
        let offset = SLOT * client.slot as u64 + client.used;
        let phys = start.checked_add(offset)?;
        phys.checked_add(size)?;
        let id = self.next_resource_id;
        self.next_resource_id = id.checked_add(1)?;
        client.used += size;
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
        // Keep all published resources reserved until the last thread exits.
        let client = self
            .venus_transport
            .clients
            .iter_mut()
            .find(|c| c.owner == owner)?;
        client.blobs.push(Blob {
            id,
            ring_capacity: 0,
            mapped,
        });
        if !self.cmd_ctx_attach_resource(ctx, id) {
            return None;
        }
        if !mapped {
            return Some((0, id));
        }
        let addr = crate::memory::vma::alloc_region64(PhysAddr::new(owner), size)?;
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
        if memory == 0 {
            client.blobs.last_mut()?.ring_capacity = size as u32;
        }
        Some((addr, id))
    }
    pub(in super::super) fn venus_retire(&mut self, owner: u64, mut ok: bool) {
        let Some(i) = self
            .venus_transport
            .clients
            .iter()
            .position(|c| c.owner == owner)
        else {
            return;
        };
        let c = self.venus_transport.clients.swap_remove(i);
        for Blob { id, mapped, .. } in c.blobs {
            ok &= !mapped
                || self.send_ctrl_cmd(bytes(&[UNMAP_BLOB, 0, 0, id as u64]))
                    == VIRTIO_GPU_RESP_OK_NODATA;
            ok &= self.cmd_resource_unref(id);
        }
        if ok && !c.quarantine {
            self.venus_transport.busy &= !(1 << c.slot);
        }
    }
    pub(in super::super) fn venus_submit(&mut self, w: &[u32]) -> bool {
        let owner = Self::current_owner();
        let Some(ctx) = self.venus_contexts.find(owner).map(|c| c.id) else {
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
        let pos = c.rings.iter().position(|v| v.0 == ring);
        match (w[0], w.len(), pos) {
            (188, 35, None) if ring != 0 && c.rings.len() < 16 => {
                let n = w[29];
                if !n.is_power_of_two()
                    || !(4096..=1 << 20).contains(&n)
                    || w[4..12] != [1, 0, 1000384000, 1, 0, 1000384006, 0, 0]
                    || w[12] == 0
                    || w[13] != 0
                    || !c
                        .blobs
                        .iter()
                        .any(|b| b.id == w[14] && b.ring_capacity >= n + 196)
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
            (188, None) => c.rings.push((ring, w[14])),
            (189, Some(i)) => {
                c.rings.swap_remove(i);
            }
            _ => {}
        }
        true
    }
}
