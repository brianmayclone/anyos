//! Linux KVM scalar port exits and x87/SSE state.
use super::*;

struct Pending {
    len: u32,
    input_bytes: u8,
}

pub(super) struct RunState {
    pub page: shm::Object,
    // Keep hardware-derived state outside the mutable userspace mapping.
    pending: Spinlock<Option<Pending>>,
}

macro_rules! native {
    ($id:expr,$cpu:expr,$name:ident $(,$arg:expr)*) => {
        match virt::virt_type() {
            virt::VirtType::Vmx => virt::vmx::$name($id,$cpu $(,$arg)*),
            virt::VirtType::Svm => virt::svm::$name($id,$cpu $(,$arg)*),
            virt::VirtType::None => unreachable!(),
        }
    };
}

impl RunState {
    pub fn new(page: shm::Object) -> Self {
        Self {
            page,
            pending: Spinlock::new(None),
        }
    }

    fn data(&self) -> Result<*mut u8, u64> {
        crate::memory::physmap::phys_to_virt(self.page.frames()[1]).ok_or(linux_err(EIO))
    }

    pub fn io(&self, ptr: *mut u8, e: &virt::VmExitInfo) -> u64 {
        // String I/O needs segmentation, address-size and REP bookkeeping.
        let string = match virt::virt_type() {
            virt::VirtType::Vmx => 1 << 4,
            virt::VirtType::Svm => 1 << 2,
            virt::VirtType::None => return linux_err(ENODEV),
        };
        if e.qualification & string != 0
            || !matches!(e.access_size, 1 | 2 | 4)
            || !(1..=15).contains(&e.instruction_len)
        {
            crate::serial_verbose_println!(
                "lxe kvm: unsupported port={:#x} flags={:#x} len={}",
                e.io_port,
                e.qualification,
                e.instruction_len
            );
            return linux_err(EOPNOTSUPP);
        }
        let Ok(data) = self.data() else {
            return linux_err(EIO);
        };
        let input = e.is_read != 0;
        unsafe {
            // kvm_run.io starts at offset 32. The PIO buffer is page 1.
            ptr.add(32).write_volatile(!input as u8);
            ptr.add(33).write_volatile(e.access_size);
            ptr.add(34).cast::<u16>().write_volatile(e.io_port);
            ptr.add(36).cast::<u32>().write_volatile(1);
            ptr.add(40).cast::<u64>().write_volatile(4096);
            for i in 0..e.access_size as usize {
                data.add(i)
                    .write_volatile(if input { 0 } else { e.io_data.to_le_bytes()[i] });
            }
            ptr.add(8).cast::<u32>().write_volatile(2);
        }
        *self.pending.lock() = Some(Pending {
            len: e.instruction_len,
            input_bytes: if input { e.access_size } else { 0 },
        });
        0
    }

    // KVM completes the previous operation upon reentry, even on EINTR.
    pub fn complete(&self, id: u32, cpu: u32) -> Result<(), u64> {
        let Some(p) = self.pending.lock().take() else {
            return Ok(());
        };
        let mut s = native!(id, cpu, get_sregs).ok_or(linux_err(EIO))?;
        if p.input_bytes != 0 {
            let data = self.data()?;
            let mut r = native!(id, cpu, get_regs).ok_or(linux_err(EIO))?;
            let mut bytes = if p.input_bytes == 4 {
                [0; 8]
            } else {
                r.rax.to_le_bytes()
            };
            for (i, b) in bytes[..p.input_bytes as usize].iter_mut().enumerate() {
                *b = unsafe { data.add(i).read_volatile() };
            }
            r.rax = u64::from_le_bytes(bytes);
            if !native!(id, cpu, set_regs, &r) {
                return Err(linux_err(EIO));
            }
        }
        s.rip = s.rip.wrapping_add(p.len as u64);
        if !native!(id, cpu, set_sregs, &s) {
            return Err(linux_err(EIO));
        }
        Ok(())
    }
}

pub(super) fn fpu(id: u32, cpu: u32, ptr: u64, write: bool) -> u64 {
    use handlers::helpers::{copy_to_user_bytes, copy_user_bytes};
    const SIZE: usize = 416;
    // Linux struct kvm_fpu offset, FXSAVE offset, length. Omit padding.
    const FIELDS: [(usize, usize, usize); 5] = [
        (0, 32, 128),
        (128, 0, 5),
        (134, 6, 18),
        (152, 160, 256),
        (408, 24, 4),
    ];
    if write {
        let Some(bytes) = copy_user_bytes(ptr, SIZE, SIZE) else {
            return linux_err(EFAULT);
        };
        let mut state = virt::GuestFpuState::default();
        for (k, f, n) in FIELDS {
            state.data[f..f + n].copy_from_slice(&bytes[k..k + n]);
        }
        if u32::from_ne_bytes(state.data[24..28].try_into().unwrap()) & !0xffbf != 0 {
            return linux_err(EINVAL);
        }
        if !native!(id, cpu, set_fpu, &state) {
            return linux_err(EIO);
        }
    } else {
        let Some(state) = native!(id, cpu, get_fpu) else {
            return linux_err(EIO);
        };
        let mut bytes = [0; SIZE];
        for (k, f, n) in FIELDS {
            bytes[k..k + n].copy_from_slice(&state.data[f..f + n]);
        }
        if !copy_to_user_bytes(ptr, &bytes, SIZE) {
            return linux_err(EFAULT);
        }
    }
    0
}
