//! libavm -- KVM-style userspace API for anyOS virtualization.
//!
//! AVM intentionally looks like KVM at the control-flow level:
//! a system object creates VM handles, VM handles create vCPU handles, and
//! operations are issued through ioctl-like request codes.

#![no_std]

pub mod media;
pub mod systems;
#[cfg(not(target_os = "linux"))]
pub mod lan;
#[cfg(not(target_os = "linux"))]
pub mod gamepad;
#[cfg(not(target_os = "linux"))]
pub mod usb;

/// Exit code of `avm boot` when the guest wants to start from its disk next
/// time: it restarted during an installation or ejected the medium.
pub const EXIT_DISK_NEXT: u32 = 3;

/// Bytes on the standard input of `avm boot` before the number of a USB device
/// of `usb::list` in four bytes: hand it to the guest, or take it back.
pub const USB_LEND: u8 = 0xf9;
pub const USB_BACK: u8 = 0xf8;

/// Byte on the standard input of `avm boot` that presses the power button of
/// the machine. It never occurs in UTF-8 text.
pub const POWER_BUTTON: u8 = 0xfb;
/// Starts the size in which a guest should draw: width and height, 16 bits each.
/// The packets that start with 0xfc to 0xff carry gamepad, pointer and keys.
pub const DISPLAY_SIZE: u8 = 0xfa;

/// Longest text of the clipboard that a guest and anyOS share, in bytes
pub const CLIPBOARD_LIMIT: usize = 1 << 20;

/// Bit in the width of a shared picture: it contains the pointer of the guest.
pub const OWN_POINTER: u32 = 1 << 31;

pub const AVM_SYSTEM_HANDLE: u64 = 0;
pub const AVM_API_VERSION: u32 = 1;

pub const AVM_EXT_DIRTY_LOG: u32 = 1;
pub const AVM_EXT_MP_STATE: u32 = 2;
pub const AVM_EXT_GVA_TRANSLATE: u32 = 3;
pub const AVM_EXT_FPU_STATE: u32 = 4;
pub const AVM_EXT_IRQ_INJECTION: u32 = 5;
pub const AVM_EXT_GUEST_DEBUG: u32 = 6;
/// vCPUs of one VM run at the same time on several threads, and `AVMIO_KICK`
/// ends the run of one of them.
pub const AVM_EXT_KICK: u32 = 7;
/// `AvmVm::remove_user_memory_region` works.
pub const AVM_EXT_REMOVE_MEMORY: u32 = 8;

/// Report INT3 and #DB of the guest as exits instead of delivering them.
pub const AVM_DEBUG_ENABLE: u32 = 1;
/// Exit again after one instruction. Needs `AVM_DEBUG_ENABLE`.
pub const AVM_DEBUG_STEP: u32 = 2;
/// Exit when the guest switches page tables, where the processor allows it.
pub const AVM_DEBUG_PAGING: u32 = 4;

pub const AVMIO_GET_API_VERSION: u32 = 0xAE00;
pub const AVMIO_CHECK_EXTENSION: u32 = 0xAE01;
pub const AVMIO_GET_BACKEND_INFO: u32 = 0xAE02;
pub const AVMIO_CREATE_VM: u32 = 0xAE03;

pub const AVMIO_SET_USER_MEMORY_REGION: u32 = 0xAE40;
pub const AVMIO_CREATE_VCPU: u32 = 0xAE41;
pub const AVMIO_SET_CPUID2: u32 = 0xAE42;
pub const AVMIO_GET_DIRTY_LOG: u32 = 0xAE43;
pub const AVMIO_DESTROY_VM: u32 = 0xAE44;

pub const AVMIO_RUN: u32 = 0xAE80;
pub const AVMIO_GET_REGS: u32 = 0xAE81;
pub const AVMIO_SET_REGS: u32 = 0xAE82;
pub const AVMIO_GET_SREGS: u32 = 0xAE83;
pub const AVMIO_SET_SREGS: u32 = 0xAE84;
pub const AVMIO_PAUSE: u32 = 0xAE85;
pub const AVMIO_RESUME: u32 = 0xAE86;
pub const AVMIO_GET_FPU: u32 = 0xAE87;
pub const AVMIO_SET_FPU: u32 = 0xAE88;
pub const AVMIO_GET_MP_STATE: u32 = 0xAE89;
pub const AVMIO_SET_MP_STATE: u32 = 0xAE8A;
pub const AVMIO_TRANSLATE: u32 = 0xAE8B;
pub const AVMIO_INJECT_IRQ: u32 = 0xAE8C;
pub const AVMIO_INJECT_EXCEPTION: u32 = 0xAE8D;
pub const AVMIO_INJECT_NMI: u32 = 0xAE8E;
pub const AVMIO_SET_GUEST_DEBUG: u32 = 0xAE8F;
/// End the current run of a vCPU, or the next one. Put the news down before
/// the call and look for news after every exit: each exit takes the kick back.
pub const AVMIO_KICK: u32 = 0xAE90;

/// Flag of `AVMIO_RUN`: also return as soon as the guest accepts interrupts.
pub const AVM_RUN_WINDOW: u64 = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AvmError {
    UnsupportedOnHost,
    ApiMismatch,
    KernelError,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AvmBackendInfo {
    pub api_version: u32,
    pub backend_kind: u32,
    pub feature_bits: u64,
    pub max_vcpus: u32,
    pub exit_info_size: u32,
    pub regs_size: u32,
    pub sregs_size: u32,
    /// Memory of the computer in MiB
    pub memory_mib: u32,
    pub reserved: u32,
}

/// Flag of a memory region that the guest can only read and execute. Writes
/// end the run as a nested page fault.
pub const MEMORY_READ_ONLY: u32 = 1 << 1;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AvmUserspaceMemoryRegion {
    pub slot: u32,
    pub flags: u32,
    pub guest_phys_addr: u64,
    pub memory_size: u64,
    pub userspace_addr: u64,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AvmExitInfo {
    pub reason: u32,
    pub hw_reason: u32,
    pub qualification: u64,
    pub guest_phys_addr: u64,
    pub guest_virt_addr: u64,
    pub instruction_len: u32,
    pub io_port: u16,
    pub access_size: u8,
    pub is_read: u8,
    pub io_data: u64,
    pub io_data2: u64,
    pub msr_index: u32,
    pub cpuid_function: u32,
    pub cpuid_index: u32,
    pub cr_number: u8,
    pub cr_is_read: u8,
    pub dr_number: u8,
    pub dr_is_read: u8,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AvmRegs {
    pub rax: u64,
    pub rbx: u64,
    pub rcx: u64,
    pub rdx: u64,
    pub rsi: u64,
    pub rdi: u64,
    pub rbp: u64,
    pub rsp: u64,
    pub r8: u64,
    pub r9: u64,
    pub r10: u64,
    pub r11: u64,
    pub r12: u64,
    pub r13: u64,
    pub r14: u64,
    pub r15: u64,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AvmSregs {
    pub cs_selector: u16,
    /// Read-only interrupt state in the original alignment gap before cs_base.
    pub cr8: u8,
    pub interrupt_shadow: u8,
    pub cs_base: u64,
    pub cs_limit: u32,
    pub cs_ar: u32,
    pub ds_selector: u16,
    pub ds_base: u64,
    pub ds_limit: u32,
    pub ds_ar: u32,
    pub es_selector: u16,
    pub es_base: u64,
    pub es_limit: u32,
    pub es_ar: u32,
    pub fs_selector: u16,
    pub fs_base: u64,
    pub fs_limit: u32,
    pub fs_ar: u32,
    pub gs_selector: u16,
    pub gs_base: u64,
    pub gs_limit: u32,
    pub gs_ar: u32,
    pub ss_selector: u16,
    pub ss_base: u64,
    pub ss_limit: u32,
    pub ss_ar: u32,
    pub tr_selector: u16,
    pub tr_base: u64,
    pub tr_limit: u32,
    pub tr_ar: u32,
    pub ldtr_selector: u16,
    pub ldtr_base: u64,
    pub ldtr_limit: u32,
    pub ldtr_ar: u32,
    pub gdtr_base: u64,
    pub gdtr_limit: u32,
    pub idtr_base: u64,
    pub idtr_limit: u32,
    pub cr0: u64,
    pub cr3: u64,
    pub cr4: u64,
    pub efer: u64,
    pub rip: u64,
    pub rsp: u64,
    pub rflags: u64,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AvmCpuidEntry {
    pub function: u32,
    pub index: u32,
    pub eax: u32,
    pub ebx: u32,
    pub ecx: u32,
    pub edx: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AvmDirtyLog {
    pub slot: u32,
    pub _pad: u32,
    pub bitmap_ptr: u64,
    pub bitmap_size: u64,
}

#[repr(C, align(16))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AvmFpuState {
    pub fxsave: [u8; 512],
}

impl Default for AvmFpuState {
    fn default() -> Self {
        Self { fxsave: [0; 512] }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AvmTranslate {
    pub gva: u64,
    pub out_gpa: u64,
    pub out_valid: u32,
    pub _pad: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Avm {
    handle: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AvmVm {
    handle: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AvmVcpu {
    handle: u64,
}

impl Avm {
    pub const fn new() -> Self {
        Self {
            handle: AVM_SYSTEM_HANDLE,
        }
    }

    pub fn api_version(&self) -> Result<u32, AvmError> {
        let version = avm_ioctl(self.handle, AVMIO_GET_API_VERSION, 0, 0)?;
        Ok(version as u32)
    }

    pub fn require_api_version(&self) -> Result<(), AvmError> {
        if self.api_version()? == AVM_API_VERSION {
            Ok(())
        } else {
            Err(AvmError::ApiMismatch)
        }
    }

    pub fn check_extension(&self, extension: u32) -> Result<bool, AvmError> {
        Ok(avm_ioctl(self.handle, AVMIO_CHECK_EXTENSION, extension as u64, 0)? != 0)
    }

    pub fn backend_info(&self) -> Result<AvmBackendInfo, AvmError> {
        let mut info = AvmBackendInfo::default();
        ioctl_ptr(self.handle, AVMIO_GET_BACKEND_INFO, &mut info)?;
        Ok(info)
    }

    pub fn create_vm(&self) -> Result<AvmVm, AvmError> {
        let handle = avm_ioctl(self.handle, AVMIO_CREATE_VM, 0, 0)?;
        Ok(AvmVm { handle })
    }
}

impl Default for Avm {
    fn default() -> Self {
        Self::new()
    }
}

impl AvmVm {
    pub const fn from_raw_handle(handle: u64) -> Self {
        Self { handle }
    }

    pub const fn raw_handle(&self) -> u64 {
        self.handle
    }

    pub fn set_user_memory_region(
        &self,
        region: &AvmUserspaceMemoryRegion,
    ) -> Result<(), AvmError> {
        ioctl_ptr_const(self.handle, AVMIO_SET_USER_MEMORY_REGION, region)
    }

    /// Take the memory of a slot away from the guest, which stands still for
    /// that moment. After an error the guest may still use the memory.
    pub fn remove_user_memory_region(&self, slot: u32) -> Result<(), AvmError> {
        self.set_user_memory_region(&AvmUserspaceMemoryRegion { slot, ..Default::default() })
    }

    pub fn create_vcpu(&self, vcpu_id: u32) -> Result<AvmVcpu, AvmError> {
        let handle = avm_ioctl(self.handle, AVMIO_CREATE_VCPU, vcpu_id as u64, 0)?;
        Ok(AvmVcpu { handle })
    }

    pub fn set_cpuid(&self, entries: &[AvmCpuidEntry]) -> Result<(), AvmError> {
        if entries.is_empty() {
            return Err(AvmError::KernelError);
        }
        avm_ioctl(
            self.handle,
            AVMIO_SET_CPUID2,
            entries.as_ptr() as u64,
            entries.len() as u64,
        )?;
        Ok(())
    }

    pub fn get_dirty_log(&self, slot: u32, bitmap: &mut [u64]) -> Result<(), AvmError> {
        if bitmap.is_empty() {
            return Err(AvmError::KernelError);
        }
        let mut req = AvmDirtyLog {
            slot,
            bitmap_ptr: bitmap.as_mut_ptr() as u64,
            bitmap_size: (bitmap.len() * core::mem::size_of::<u64>()) as u64,
            ..AvmDirtyLog::default()
        };
        ioctl_ptr(self.handle, AVMIO_GET_DIRTY_LOG, &mut req)
    }

    pub fn destroy(&self) -> Result<(), AvmError> {
        avm_ioctl(self.handle, AVMIO_DESTROY_VM, 0, 0)?;
        Ok(())
    }
}

impl AvmVcpu {
    pub const fn from_raw_handle(handle: u64) -> Self {
        Self { handle }
    }

    pub const fn raw_handle(&self) -> u64 {
        self.handle
    }

    pub fn run(&self, exit: &mut AvmExitInfo) -> Result<(), AvmError> {
        ioctl_ptr(self.handle, AVMIO_RUN, exit)
    }

    /// Run until the guest accepts interrupts, or until any other exit.
    pub fn run_to_window(&self, exit: &mut AvmExitInfo) -> Result<(), AvmError> {
        avm_ioctl(self.handle, AVMIO_RUN, exit as *mut AvmExitInfo as u64, AVM_RUN_WINDOW)?;
        Ok(())
    }

    /// End the current run on another thread, or the next one if the vCPU does
    /// not run at the moment.
    pub fn kick(&self) -> Result<(), AvmError> {
        avm_ioctl(self.handle, AVMIO_KICK, 0, 0)?;
        Ok(())
    }

    pub fn regs(&self) -> Result<AvmRegs, AvmError> {
        let mut regs = AvmRegs::default();
        ioctl_ptr(self.handle, AVMIO_GET_REGS, &mut regs)?;
        Ok(regs)
    }

    pub fn set_regs(&self, regs: &AvmRegs) -> Result<(), AvmError> {
        ioctl_ptr_const(self.handle, AVMIO_SET_REGS, regs)
    }

    pub fn sregs(&self) -> Result<AvmSregs, AvmError> {
        let mut sregs = AvmSregs::default();
        ioctl_ptr(self.handle, AVMIO_GET_SREGS, &mut sregs)?;
        Ok(sregs)
    }

    pub fn set_sregs(&self, sregs: &AvmSregs) -> Result<(), AvmError> {
        ioctl_ptr_const(self.handle, AVMIO_SET_SREGS, sregs)
    }

    pub fn fpu(&self) -> Result<AvmFpuState, AvmError> {
        let mut fpu = AvmFpuState::default();
        ioctl_ptr(self.handle, AVMIO_GET_FPU, &mut fpu)?;
        Ok(fpu)
    }

    pub fn set_fpu(&self, fpu: &AvmFpuState) -> Result<(), AvmError> {
        ioctl_ptr_const(self.handle, AVMIO_SET_FPU, fpu)
    }

    pub fn pause(&self) -> Result<(), AvmError> {
        avm_ioctl(self.handle, AVMIO_PAUSE, 0, 0)?;
        Ok(())
    }

    pub fn resume(&self) -> Result<(), AvmError> {
        avm_ioctl(self.handle, AVMIO_RESUME, 0, 0)?;
        Ok(())
    }

    pub fn mp_state(&self) -> Result<u32, AvmError> {
        Ok(avm_ioctl(self.handle, AVMIO_GET_MP_STATE, 0, 0)? as u32)
    }

    pub fn set_mp_state(&self, state: u32) -> Result<(), AvmError> {
        avm_ioctl(self.handle, AVMIO_SET_MP_STATE, state as u64, 0)?;
        Ok(())
    }

    pub fn translate(&self, gva: u64) -> Result<Option<u64>, AvmError> {
        let mut req = AvmTranslate {
            gva,
            ..AvmTranslate::default()
        };
        ioctl_ptr(self.handle, AVMIO_TRANSLATE, &mut req)?;
        Ok(if req.out_valid != 0 {
            Some(req.out_gpa)
        } else {
            None
        })
    }

    pub fn inject_irq(&self, vector: u8) -> Result<(), AvmError> {
        avm_ioctl(self.handle, AVMIO_INJECT_IRQ, vector as u64, 0)?;
        Ok(())
    }

    pub fn inject_exception(&self, vector: u8, error_code: u32) -> Result<(), AvmError> {
        let info = (vector as u32) | (error_code << 8);
        avm_ioctl(self.handle, AVMIO_INJECT_EXCEPTION, info as u64, 0)?;
        Ok(())
    }

    /// Combination of the `AVM_DEBUG_` flags, or zero.
    pub fn set_guest_debug(&self, flags: u32) -> Result<(), AvmError> {
        avm_ioctl(self.handle, AVMIO_SET_GUEST_DEBUG, flags as u64, 0)?;
        Ok(())
    }

    pub fn inject_nmi(&self) -> Result<(), AvmError> {
        avm_ioctl(self.handle, AVMIO_INJECT_NMI, 0, 0)?;
        Ok(())
    }
}

fn ioctl_ptr<T>(handle: u64, request: u32, value: &mut T) -> Result<(), AvmError> {
    avm_ioctl(handle, request, value as *mut T as u64, 0)?;
    Ok(())
}

fn ioctl_ptr_const<T>(handle: u64, request: u32, value: &T) -> Result<(), AvmError> {
    avm_ioctl(handle, request, value as *const T as u64, 0)?;
    Ok(())
}

#[cfg(not(target_os = "linux"))]
fn avm_ioctl(handle: u64, request: u32, arg: u64, flags: u64) -> Result<u64, AvmError> {
    let rc = libsyscall::syscall4(
        libsyscall::SYS_AVM_IOCTL,
        handle,
        request as u64,
        arg,
        flags,
    );
    if rc == u64::MAX || rc == u32::MAX as u64 {
        Err(AvmError::KernelError)
    } else {
        Ok(rc)
    }
}

#[cfg(target_os = "linux")]
fn avm_ioctl(_handle: u64, _request: u32, _arg: u64, _flags: u64) -> Result<u64, AvmError> {
    Err(AvmError::UnsupportedOnHost)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn avm_api_uses_kvm_style_handles_and_ioctls() {
        assert_eq!(AVM_SYSTEM_HANDLE, 0);
        assert!(AVMIO_GET_API_VERSION < AVMIO_SET_USER_MEMORY_REGION);
        assert!(AVMIO_SET_USER_MEMORY_REGION < AVMIO_RUN);
        assert!(AVMIO_RUN < AVMIO_INJECT_IRQ);
    }

    #[test]
    fn memory_region_is_kvm_shaped() {
        let region = AvmUserspaceMemoryRegion {
            slot: 0,
            flags: 0,
            guest_phys_addr: 0x1000,
            memory_size: 0x2000,
            userspace_addr: 0x4000,
        };
        assert_eq!(region.guest_phys_addr, 0x1000);
        assert_eq!(region.userspace_addr, 0x4000);
    }

    #[test]
    fn dirty_log_request_uses_bitmap_bytes() {
        let mut bitmap = [0u64; 4];
        let req = AvmDirtyLog {
            slot: 3,
            bitmap_ptr: bitmap.as_mut_ptr() as u64,
            bitmap_size: (bitmap.len() * core::mem::size_of::<u64>()) as u64,
            ..AvmDirtyLog::default()
        };
        assert_eq!(req.slot, 3);
        assert_eq!(req.bitmap_size, 32);
    }
}
