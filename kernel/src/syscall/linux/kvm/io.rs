//! Linux KVM port exits and x87/SSE state.
use super::*;
use virt::GuestGprs as RegisterImage;
include!("../../../../../libs/libavm/src/x86_mmio.rs");

struct Pending {
    len: u32,
    input_bytes: u8,
    string: Option<StringIo>,
    mmio: Option<(Register, u8)>,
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

    pub fn io(&self, id: u32, cpu: u32, ptr: *mut u8, e: &virt::VmExitInfo) -> u64 {
        let string = match virt::virt_type() {
            virt::VirtType::Vmx => 1 << 4,
            virt::VirtType::Svm => 1 << 2,
            virt::VirtType::None => return linux_err(ENODEV),
        };
        if !matches!(e.access_size, 1 | 2 | 4) || !(1..=15).contains(&e.instruction_len) {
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
        let transfer = if e.qualification & string != 0 {
            match StringIo::prepare(id, cpu, e, data) {
                Ok(Some(t)) => Some(t),
                Ok(None) => return linux_err(EINTR),
                Err(err) => return err,
            }
        } else {
            None
        };
        let count = transfer.as_ref().map_or(1, |t| t.count);
        unsafe {
            // kvm_run.io starts at offset 32. The PIO buffer is page 1.
            ptr.add(32).write_volatile(!input as u8);
            ptr.add(33).write_volatile(e.access_size);
            ptr.add(34).cast::<u16>().write_volatile(e.io_port);
            ptr.add(36).cast::<u32>().write_volatile(count);
            ptr.add(40).cast::<u64>().write_volatile(4096);
            if transfer.is_none() {
                for i in 0..e.access_size as usize {
                    data.add(i)
                        .write_volatile(if input { 0 } else { e.io_data.to_le_bytes()[i] });
                }
            }
            ptr.add(8).cast::<u32>().write_volatile(2);
        }
        *self.pending.lock() = Some(Pending {
            len: e.instruction_len,
            string: transfer,
            mmio: None,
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
        if let Some((dest, width)) = p.mmio {
            let ptr = crate::memory::physmap::phys_to_virt(self.page.frames()[0])
                .ok_or(linux_err(EIO))?;
            let mut r = native!(id, cpu, get_regs).ok_or(linux_err(EIO))?;
            let mut bytes = [0; 8];
            for (i, b) in bytes[..p.input_bytes as usize].iter_mut().enumerate() {
                *b = unsafe { ptr.add(40 + i).read_volatile() };
            }
            write_register(&mut r, dest, width, u64::from_le_bytes(bytes));
            s.rsp = r.rsp;
            if !native!(id, cpu, set_regs, &r) {
                return Err(linux_err(EIO));
            }
        } else if let Some(t) = p.string {
            if !t.finish(id, cpu, self.data()?)? {
                return Ok(());
            }
        } else if p.input_bytes != 0 {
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

/// Copy from or to guest memory, also where the guest has not been yet.
fn guest_bytes(id: u32, gpa: u64, bytes: &mut [u8], write: bool) -> bool {
    let last = gpa + bytes.len().saturating_sub(1) as u64;
    [gpa, last].iter().all(|&at| virt::populate(id, at) == Some(true))
        && virt::svm::port_bytes(id, gpa, bytes, write)
}

// Unpaged firmware I/O. Paged guests require page walks and architectural
// fault delivery and must not be interpreted as physical addresses.
struct StringIo {
    gpa: u64,
    count: u32,
    bytes: usize,
    input: bool,
    next: u64,
    rcx: Option<u64>,
    more: bool,
}

impl StringIo {
    fn prepare(
        id: u32,
        cpu: u32,
        e: &virt::VmExitInfo,
        data: *mut u8,
    ) -> Result<Option<Self>, u64> {
        use virt::svm;
        if virt::virt_type() != virt::VirtType::Svm {
            return Err(linux_err(EOPNOTSUPP));
        }
        let mut s = svm::get_sregs(id, cpu).ok_or(linux_err(EIO))?;
        let r = svm::get_regs(id, cpu).ok_or(linux_err(EIO))?;
        if s.cr0 & 0x80000000 != 0 || s.cs_selector & 3 != 0 || s.rflags & (1 << 17) != 0 {
            return Err(linux_err(EOPNOTSUPP));
        }
        let mask = match (e.qualification >> 7) & 7 {
            1 => 0xffffu64,
            2 => 0xffff_ffff,
            _ => return Err(linux_err(EOPNOTSUPP)),
        };
        let merge = |prev: u64, new: u64| {
            if mask == 0xffff {
                (prev & !mask) | (new & mask)
            } else {
                new & mask
            }
        };
        let input = e.is_read != 0;
        let rep = e.qualification & 8 != 0;
        let remaining = if rep { r.rcx & mask } else { 1 };
        if remaining == 0 {
            s.rip = s.rip.wrapping_add(e.instruction_len as u64);
            return if svm::set_sregs(id, cpu, &s) {
                Ok(None)
            } else {
                Err(linux_err(EIO))
            };
        }
        let reg = if input { r.rdi } else { r.rsi };
        let off = reg & mask;
        let (base, limit, ar) = match if input {
            0
        } else {
            (e.qualification >> 10) & 7
        } {
            0 => (s.es_base, s.es_limit, s.es_ar),
            1 => (s.cs_base, s.cs_limit, s.cs_ar),
            2 => (s.ss_base, s.ss_limit, s.ss_ar),
            3 => (s.ds_base, s.ds_limit, s.ds_ar),
            4 => (s.fs_base, s.fs_limit, s.fs_ar),
            5 => (s.gs_base, s.gs_limit, s.gs_ar),
            _ => return Err(linux_err(EOPNOTSUPP)),
        };
        // Require conventional present data segments and writable INS targets.
        if ar & 0x9c != 0x90 || input && ar & 2 == 0 {
            return Err(linux_err(EOPNOTSUPP));
        }
        let width = e.access_size as u64;
        let down = s.rflags & (1 << 10) != 0;
        let avail = mask.min(limit as u64).saturating_add(1).saturating_sub(off);
        let count = remaining
            .min(avail / width)
            .min(if down { 1 } else { 256 / width });
        let bytes = (count * width) as usize;
        let gpa = base.checked_add(off).ok_or(linux_err(EFAULT))?;
        let mut buf = [0; 256];
        if bytes == 0
            || gpa.saturating_add(bytes as u64) > 1 << 32
            || !guest_bytes(id, gpa, &mut buf[..bytes], false)
        {
            return Err(linux_err(EFAULT));
        }
        for (i, &v) in buf[..bytes].iter().enumerate() {
            unsafe { data.add(i).write_volatile(if input { 0 } else { v }) };
        }
        let next = merge(
            reg,
            if down {
                off.wrapping_sub(width)
            } else {
                off + bytes as u64
            },
        );
        Ok(Some(Self {
            gpa,
            count: count as u32,
            bytes,
            input,
            next,
            rcx: rep.then(|| merge(r.rcx, remaining - count)),
            more: remaining > count,
        }))
    }

    fn finish(&self, id: u32, cpu: u32, data: *mut u8) -> Result<bool, u64> {
        use virt::svm;
        let mut r = svm::get_regs(id, cpu).ok_or(linux_err(EIO))?;
        if self.input {
            let mut buf = [0; 256];
            for (i, b) in buf[..self.bytes].iter_mut().enumerate() {
                *b = unsafe { data.add(i).read_volatile() };
            }
            if !guest_bytes(id, self.gpa, &mut buf[..self.bytes], true) {
                return Err(linux_err(EFAULT));
            }
            r.rdi = self.next;
        } else {
            r.rsi = self.next;
        }
        if let Some(rcx) = self.rcx {
            r.rcx = rcx
        }
        if !svm::set_regs(id, cpu, &r) {
            return Err(linux_err(EIO));
        }
        Ok(!self.more)
    }
}

impl RunState {
    pub fn mmio(&self, id: u32, cpu: u32, ptr: *mut u8, e: &virt::VmExitInfo) -> u64 {
        use virt::svm;
        let (Some(s), Some(r)) = (svm::get_sregs(id, cpu), svm::get_regs(id, cpu)) else {
            return linux_err(EIO);
        };
        // A data access to absent memory can be MMIO. Do not forward
        // protection faults, instruction fetches or nested page walks.
        let paged = s.cr0 & (1 << 31) != 0;
        let long = s.efer & (1 << 10) != 0 && s.cs_ar & (1 << 13) != 0;
        if e.qualification & (1 | 8 | 16 | (1 << 33)) != 0
            || (paged && (!long || s.cr4 & (1 << 12) != 0))
        {
            crate::serial_verbose_println!(
                "lxe kvm: NPF gpa={:#x} flags={:#x} cr0={:#x}",
                e.guest_phys_addr,
                e.qualification,
                s.cr0
            );
            return linux_err(EOPNOTSUPP);
        }
        let ip = if long {
            s.rip
        } else {
            s.cs_base.wrapping_add(s.rip)
        };
        // Only fetch from registered RAM. A single instruction may straddle
        // two virtual pages that are not physically adjacent.
        let mut bytes = [0; 15];
        let mut n = 0;
        while n < bytes.len() {
            let Some(addr) = ip.checked_add(n as u64) else {
                break;
            };
            let gpa = if paged {
                let Some(gpa) = svm::translate_gva(id, cpu, addr) else {
                    break;
                };
                gpa
            } else {
                addr
            };
            let chunk = (4096 - (addr as usize & 4095)).min(bytes.len() - n);
            if !guest_bytes(id, gpa, &mut bytes[n..n + chunk], false) {
                break;
            }
            n += chunk;
        }
        let Some(op) = decode_mov(&bytes[..n], &r, long, !long && s.cs_ar & (1 << 14) == 0) else {
            crate::serial_verbose_println!(
                "lxe kvm: unsupported MMIO gpa={:#x} ip={:#x} op={:#x}",
                e.guest_phys_addr,
                ip,
                bytes[0]
            );
            return linux_err(EOPNOTSUPP);
        };
        let (width, value, len, dest) = match op {
            MmioAccess::Read {
                dest,
                width,
                result_width,
                instruction_len,
            } if e.is_read != 0 => (width, 0, instruction_len, Some((dest, result_width))),
            MmioAccess::Write {
                value,
                width,
                instruction_len,
            } if e.is_read == 0 => (width, value, instruction_len, None),
            _ => return linux_err(EOPNOTSUPP),
        };
        if (e.guest_phys_addr & 4095) + u64::from(width) > 4096 {
            return linux_err(EOPNOTSUPP);
        }
        unsafe {
            ptr.add(32).cast::<u64>().write_volatile(e.guest_phys_addr);
            ptr.add(40).cast::<u64>().write_volatile(value);
            ptr.add(48).cast::<u32>().write_volatile(u32::from(width));
            ptr.add(52).write_volatile(dest.is_none() as u8);
            ptr.add(8).cast::<u32>().write_volatile(6);
        }
        *self.pending.lock() = Some(Pending {
            len,
            input_bytes: if dest.is_some() { width } else { 0 },
            string: None,
            mmio: dest,
        });
        0
    }
}
