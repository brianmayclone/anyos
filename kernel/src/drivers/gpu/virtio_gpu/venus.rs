//! Fixed Venus wire v1 discovery requests. No caller-supplied wire data or shared mappings.
use super::*;
use crate::arch::x86::pit;

const CREATE_BLOB: u64 = 0x010c;
const MAP_BLOB: u64 = 0x0208;
const UNMAP_BLOB: u64 = 0x0209;
const MAP_INFO: u32 = 0x1106;
const CREATE_INSTANCE: u32 = 0;
const DESTROY_INSTANCE: u32 = 1;
const ENUMERATE_PHYSICAL_DEVICES: u32 = 2;
const GET_PHYSICAL_DEVICE_PROPERTIES: u32 = 6;
const SET_REPLY_STREAM: u32 = 178;
const ENUMERATE_INSTANCE_VERSION: u32 = 137;

impl VirtioGpu {
    /// Use a disposable context. The first page in the host-visible aperture
    /// is mapped to a fresh HOST3D blob only while this request is running.
    pub(super) fn probe_venus(
        &mut self,
        base: u64,
        queue: Option<usize>,
    ) -> Option<(u32, Vec<u8>)> {
        if !self.venus_caps.starts_with(&1u32.to_le_bytes()) {
            return None;
        }
        let id = self.next_resource_id;
        self.next_resource_id = id.checked_add(1)?;
        let ctx = self.contexts.next_id()?;
        if !self.cmd_ctx_create(ctx, VENUS_CAPSET) {
            return None;
        }
        let result = self.venus_blob_version(ctx, id, base, queue);
        self.cmd_ctx_destroy(ctx).then_some(result).flatten()
    }

    fn venus_blob_version(
        &mut self,
        ctx: u32,
        id: u32,
        base: u64,
        queue: Option<usize>,
    ) -> Option<(u32, Vec<u8>)> {
        fn bytes(words: &[u64]) -> &[u8] {
            unsafe {
                core::slice::from_raw_parts(words.as_ptr().cast(), core::mem::size_of_val(words))
            }
        }

        // HOST3D (2), MAPPABLE (1), no guest backing, blob ID zero.
        let create = [
            CREATE_BLOB,
            0,
            ctx as u64,
            id as u64 | (2 << 32),
            1,
            0,
            4096,
        ];
        let created = self.send_ctrl_cmd(bytes(&create));
        if created != VIRTIO_GPU_RESP_OK_NODATA {
            return None;
        }
        let map = [MAP_BLOB, 0, 0, id as u64, 0];
        let mapped = self.ctrl_reply(bytes(&map));
        let mut result = None;
        if mapped.0 == MAP_INFO {
            if mapped.1 == 32 && self.cmd_ctx_attach_resource(ctx, id) {
                let mut stream = Probe {
                    ctx,
                    id,
                    base,
                    start: pit::get_ticks(),
                    spins: 40_000_000,
                };
                result = stream.discover(self, queue);
                if !self.cmd_ctx_detach_resource(ctx, id) {
                    result = None;
                }
            }
            let unmap = [UNMAP_BLOB, 0, 0, id as u64];
            if self.send_ctrl_cmd(bytes(&unmap)) != VIRTIO_GPU_RESP_OK_NODATA {
                result = None;
            }
        }
        self.cmd_resource_unref(id);
        result
    }
}

// The GPU lock and the lifetime of the mapped blob cover this entire probe.
// The bounded polling budget is shared across all requests, including on
// early boot systems whose PIT clock is not yet advancing.
struct Probe {
    ctx: u32,
    id: u32,
    base: u64,
    start: u32,
    spins: u32,
}

impl Probe {
    /// Each request finishes with vkEnumerateInstanceVersion in the last
    /// 32 bytes of the page. A successful SUBMIT_3D only queues work in the
    /// render server. Wait for the final word before reading the reply.
    fn request(&mut self, gpu: &mut VirtioGpu, words: &[u32]) -> Option<(u32, [u32; 40])> {
        let reply = self.base as *mut [u32; 40];
        let tail = (self.base + 4064) as *mut [u32; 5];
        unsafe {
            reply.write_volatile([0; 40]);
            tail.write_volatile([0; 5]);
        }
        let mut request = Vec::with_capacity(words.len() + 22);
        if !words.is_empty() {
            request.extend_from_slice(&[SET_REPLY_STREAM, 0, 1, 0, self.id, 0, 0, 4064, 0]);
            request.extend_from_slice(words);
        }
        request.extend_from_slice(&[SET_REPLY_STREAM, 0, 1, 0, self.id, 4064, 0, 32, 0]);
        request.extend_from_slice(&[ENUMERATE_INSTANCE_VERSION, 1, 1, 0]);
        let bytes =
            unsafe { core::slice::from_raw_parts(request.as_ptr().cast(), request.len() * 4) };
        if !gpu.cmd_submit_3d(bytes, self.ctx) {
            return None;
        }
        while self.spins != 0 && pit::get_ticks().wrapping_sub(self.start) < pit::TICK_HZ {
            self.spins -= 1;
            if unsafe { tail.cast::<u32>().add(4).read_volatile() } != 0 {
                core::sync::atomic::fence(core::sync::atomic::Ordering::Acquire);
                let [ENUMERATE_INSTANCE_VERSION, 0, 1, 0, version] =
                    (unsafe { tail.read_volatile() })
                else {
                    return None;
                };
                if version >> 22 != 1 {
                    return None;
                }
                return Some((version, unsafe { reply.read_volatile() }));
            }
            core::hint::spin_loop();
        }
        None
    }

    fn discover(&mut self, gpu: &mut VirtioGpu, queue: Option<usize>) -> Option<(u32, Vec<u8>)> {
        let (version, _) = self.request(gpu, &[])?;
        // A loader can report an instance version even with no working ICD.
        let devices = match self.devices(gpu, version, queue) {
            Some(data) => data,
            None if queue.is_none() => Vec::new(),
            None => return None,
        };
        Some((version, devices))
    }

    fn devices(
        &mut self,
        gpu: &mut VirtioGpu,
        version: u32,
        queue: Option<usize>,
    ) -> Option<Vec<u8>> {
        let expected = queue.map(|_| gpu.venus_device_data.clone());
        let mut send = |words: &[u32]| {
            let (v, reply) = self.request(gpu, words)?;
            (v == version).then_some(reply)
        };
        // Venus object IDs are assigned by the guest within this temporary
        // context. ID 1 is the instance, IDs 2..17 are physical devices.
        let create = [
            CREATE_INSTANCE,
            1,
            1,
            0, // command, reply, pCreateInfo
            1,
            0,
            0,
            0,
            0,
            0, // sType, pNext, flags, pApplicationInfo
            0,
            0,
            0,
            0,
            0,
            0, // layers and extensions
            0,
            0,
            1,
            0,
            1,
            0, // allocator, pointer, instance ID
        ];
        if send(&create)?[..6] != [CREATE_INSTANCE, 0, 1, 0, 1, 0] {
            return None;
        }
        let mut enumerate = alloc::vec![ENUMERATE_PHYSICAL_DEVICES, 1, 1, 0, 1, 0, 16, 16, 0];
        for i in 0..16 {
            enumerate.extend_from_slice(&[i + 2, 0]);
        }
        let result = send(&enumerate)?;
        let count = result[4] as usize;
        if count > 16
            || result[..4] != [ENUMERATE_PHYSICAL_DEVICES, 0, 1, 0]
            || result[5..7] != [count as u32, 0]
        {
            return None;
        }
        let mut out = Vec::with_capacity(count * 16);
        for i in 0..count {
            let device = i as u32 + 2;
            if result[7 + i * 2..9 + i * 2] != [device, 0] {
                return None;
            }
            let properties = send(&[GET_PHYSICAL_DEVICE_PROPERTIES, 1, device, 0, 1, 0])?;
            if properties[..3] != [GET_PHYSICAL_DEVICE_PROPERTIES, 1, 0]
                || properties[8..10] != [256, 0]
                || properties[3] >> 22 != 1
                || properties[7] > 4
            {
                return None;
            }
            // Preserve the actual Vulkan type, including CPU, and expose
            // neither renderer object IDs nor uninitialized name padding.
            for word in [properties[3], properties[5], properties[6], properties[7]] {
                out.extend_from_slice(&word.to_le_bytes());
            }
        }
        if let Some(index) = queue {
            if index >= count || Some(&out) != expected.as_ref() {
                return None;
            }
            Self::queue_test(&mut send, index as u32 + 2)?;
        }
        send(&[DESTROY_INSTANCE, 0, 1, 0, 0, 0])?;
        Some(out)
    }
}

mod queue;

mod aperture;
mod transport;
pub(super) use transport::Transport;
