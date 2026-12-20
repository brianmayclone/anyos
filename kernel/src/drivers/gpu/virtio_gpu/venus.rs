//! Fixed Venus wire v1 request. No caller-supplied wire data or shared mappings.
use super::*;

const CREATE_BLOB: u64 = 0x010c;
const MAP_BLOB: u64 = 0x0208;
const UNMAP_BLOB: u64 = 0x0209;
const MAP_INFO: u32 = 0x1106;
const SET_REPLY_STREAM: u32 = 178;
const ENUMERATE_INSTANCE_VERSION: u32 = 137;

impl VirtioGpu {
    /// Use a disposable context. The first page in the host-visible aperture
    /// is mapped to a fresh HOST3D blob only while this request is running.
    pub(super) fn probe_venus_version(&mut self, base: u64) -> Option<u32> {
        if !self.venus_caps.starts_with(&1u32.to_le_bytes()) {
            return None;
        }
        let id = self.next_resource_id;
        self.next_resource_id = id.checked_add(1)?;
        let ctx = self.contexts.next_id()?;
        if !self.cmd_ctx_create(ctx, VENUS_CAPSET) {
            return None;
        }
        let result = self.venus_blob_version(ctx, id, base);
        self.cmd_ctx_destroy(ctx).then_some(result).flatten()
    }

    fn venus_blob_version(&mut self, ctx: u32, id: u32, base: u64) -> Option<u32> {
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
                result = self.venus_version_command(ctx, id, base);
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

    fn venus_version_command(&mut self, ctx: u32, id: u32, base: u64) -> Option<u32> {
        let reply = base as *mut [u32; 5];
        unsafe { reply.write_volatile([0; 5]) };
        let request = [
            SET_REPLY_STREAM,
            0,
            1,
            0,
            id,
            0,
            0,
            4096,
            0,
            ENUMERATE_INSTANCE_VERSION,
            1,
            1,
            0,
        ];
        let bytes = unsafe {
            core::slice::from_raw_parts(request.as_ptr().cast(), core::mem::size_of_val(&request))
        };
        if !self.cmd_submit_3d(bytes, ctx) {
            return None;
        }
        // The separate render server can complete after the control queue
        // returns. Wait for the final word, with a second bound for early boot
        // systems whose PIT clock is not yet advancing.
        use crate::arch::x86::pit;
        let start = pit::get_ticks();
        for _ in 0..4_000_000 {
            if unsafe { reply.cast::<u32>().add(4).read_volatile() } != 0 {
                core::sync::atomic::fence(core::sync::atomic::Ordering::Acquire);
                break;
            }
            if pit::get_ticks().wrapping_sub(start) >= pit::TICK_HZ / 4 {
                return None;
            }
            core::hint::spin_loop();
        }
        let words = unsafe { reply.read_volatile() };
        match words {
            [ENUMERATE_INSTANCE_VERSION, 0, 1, 0, version] if version >> 22 == 1 => Some(version),
            _ => None,
        }
    }
}
