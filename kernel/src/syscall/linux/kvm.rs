//! Linux x86 KVM descriptors translated to native AVM objects. Only expose
//! the hardware available to this process. A capability check is repeated for
//! each operation because descriptors can be inherited or passed over IPC.
use super::*;
use crate::{
    arch::x86::virt,
    fs::fd_table::{FdFlags, FdKind},
    sync::spinlock::Spinlock,
    task::{capabilities::CAP_HYPERVISOR, scheduler},
};
use alloc::sync::Arc;
use core::sync::atomic::{AtomicBool, Ordering};

mod cpuid;
mod io;
mod msr;
mod sregs;

pub(super) const FD: u16 = 0x360;
const RUN_SIZE: u64 = 8192;
use crate::fs::vfs::shm;
const API_VERSION: u64 = 12;
const MAX_HANDLES: usize = 1024;
const MAX_CPUS: u64 = 16;
struct Vm {
    id: u32,
    owner: u64,
}
impl Drop for Vm {
    fn drop(&mut self) {
        // AVM also cleans up on address-space destruction. Never use a
        // foreign address space's numeric VM id for an inherited handle.
        if self.owner == owner() {
            virt::syscalls::sys_vm_destroy(self.id);
        }
    }
}

enum Object {
    System,
    Machine(Arc<Vm>),
    Cpu(Arc<Vm>, u32, AtomicBool, io::RunState),
}
struct Handle {
    id: u32,
    refs: usize,
    object: Arc<Object>,
}
static HANDLES: Spinlock<Vec<Handle>> = Spinlock::new(Vec::new());
static NEXT: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(1);

fn owner() -> u64 {
    crate::memory::virtual_mem::current_cr3() & 0x000f_ffff_ffff_f000
}

pub(super) fn available() -> bool {
    virt::is_available() && !compat32()
}
fn allowed() -> bool {
    available()
        && scheduler::current_thread_capabilities() & CAP_HYPERVISOR != 0
        && !scheduler::current_linux_identity().sealed()
        && devices::may_open("/dev/kvm", 2)
}

pub(super) fn access(mode: u64) -> u64 {
    if mode == 0 || mode & 1 == 0 && allowed() {
        0
    } else {
        linux_err(EACCES)
    }
}

pub(super) fn stat(ptr: u64, statx: bool) -> u64 {
    if statx {
        write_linux_statx(ptr, 1, FD as u64, 2, 0, 0, 0, 0o660, 0);
        unsafe {
            write_u32(ptr, 128, 10);
            write_u32(ptr, 132, 232);
        }
    } else {
        write_linux_stat(ptr, 1, FD as u64, 2, 0, 0, 0, 0o660, 0);
        unsafe {
            write_u64(ptr, if compat32() { 32 } else { 40 }, (10 << 8) | 232);
        }
    }
    0
}

pub(super) fn retain(id: u32) -> bool {
    let mut list = HANDLES.lock();
    let Some(h) = list.iter_mut().find(|h| h.id == id) else {
        return false;
    };
    h.refs += 1;
    true
}

pub(super) fn release(id: u32) {
    let removed = {
        let mut list = HANDLES.lock();
        let Some(i) = list.iter().position(|h| h.id == id) else {
            return;
        };
        list[i].refs -= 1;
        if list[i].refs != 0 {
            return;
        }
        list.swap_remove(i)
    };
    drop(removed);
}

fn install(object: Object, cloexec: bool) -> u64 {
    let id = {
        let mut list = HANDLES.lock();
        if list.len() >= MAX_HANDLES {
            return linux_err(EMFILE);
        }
        let id = loop {
            let next = NEXT.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
            if next != 0 && !list.iter().any(|h| h.id == next) {
                break next;
            }
        };
        list.push(Handle {
            id,
            refs: 1,
            object: Arc::new(object),
        });
        id
    };
    let kind = FdKind::LinuxProc {
        file: FD,
        pid: id,
        position: 0,
        mount: 0,
    };
    match scheduler::current_fd_alloc_flags(
        kind,
        FdFlags {
            cloexec,
            nonblock: false,
        },
    ) {
        Some(fd) => fd as u64,
        None => {
            release(id);
            linux_err(EMFILE)
        }
    }
}

pub(super) fn open(flags: u64) -> u64 {
    if !allowed() {
        return linux_err(EACCES);
    }
    if flags & (0o200000 | opath::O_PATH) != 0 || flags & 3 == 3 {
        return linux_err(EINVAL);
    }
    install(Object::System, flags & 0o2000000 != 0)
}

fn extension(cap: u64) -> u64 {
    match cap {
        9 | 66 => MAX_CPUS,
        10 => u64::from(virt::MAX_SLOTS),
        // Intel still needs EPT invalidation on all CPUs that ran the VM.
        4 | 7 | 8 | 21 | 30 | 39 | 61 if virt::virt_type() == virt::VirtType::Svm => 1,
        3 | 14 | 105 | 136 => 1,
        _ => 0,
    }
}

// SVM virtualizes the offset, not the rate. Keep this in sync with
// svm::pvclock and return an error if the calibrated TSC is unreliable.
fn tsc_khz() -> u64 {
    use crate::arch::x86::{cpuid::cpuid, pit};
    let invariant = cpuid(0x80000000, 0).0 >= 0x80000007
        && cpuid(0x80000007, 0).3 & (1 << 8) != 0;
    // A KVM host advertising PVCLOCK_TSC_STABLE_BIT support does not
    // guarantee that the current pvclock sample actually sets that bit.
    let khz = pit::tsc_hz() / 1000;
    if invariant && (1..=i32::MAX as u64).contains(&khz) {
        khz
    } else {
        linux_err(EIO)
    }
}

pub(super) fn ioctl(fd: u32, request: u64, arg: u64) -> Option<u64> {
    let FdKind::LinuxProc {
        file: FD, pid: id, ..
    } = scheduler::current_fd_get(fd)?.kind
    else {
        return None;
    };
    if !allowed() {
        return Some(linux_err(EACCES));
    }
    let Some(object) = HANDLES
        .lock()
        .iter()
        .find(|h| h.id == id)
        .map(|h| h.object.clone())
    else {
        return Some(linux_err(EBADF));
    };
    let cmd = request as u32;
    let ret = match object.as_ref() {
        Object::System => match cmd {
            0xae00 => API_VERSION,
            0xae04 => RUN_SIZE,
            0xc004ae02 if virt::virt_type() == virt::VirtType::Svm => msr::list(arg),
            0xc008ae05 if extension(7) != 0 => cpuid::get(arg, None),
            0xae01 if arg != 0 => linux_err(EINVAL),
            0xae01 => {
                let id = virt::syscalls::sys_vm_create();
                if id == 0 {
                    linux_err(ENOMEM)
                } else {
                    install(Object::Machine(Arc::new(Vm { id, owner: owner() })), true)
                }
            }
            0xae03 => extension(arg),
            _ => linux_err(ENOTTY),
        },
        Object::Machine(vm) | Object::Cpu(vm, _, _, _) if vm.owner != owner() => linux_err(EIO),
        Object::Machine(vm) => match cmd {
            0xae03 => extension(arg),
            0x8030ae7c | 0x4030ae7b if virt::virt_type() == virt::VirtType::Svm => {
                clock(vm.id, arg, cmd == 0x4030ae7b)
            }
            0x4020ae46 => set_memory(vm.id, arg),
            0xae47 if virt::virt_type() == virt::VirtType::Svm => {
                if virt::svm::reserve_tss(vm.id, arg) {
                    0
                } else {
                    linux_err(EINVAL)
                }
            }
            0xae41 if arg >= MAX_CPUS => linux_err(EINVAL),
            0xae41 => {
                let Ok(page) = shm::Object::zeroed(RUN_SIZE) else {
                    return Some(linux_err(ENOMEM));
                };
                if virt::syscalls::sys_vcpu_create(vm.id, arg as u32) != 0 {
                    linux_err(EINVAL)
                } else {
                    install(
                        Object::Cpu(
                            vm.clone(),
                            arg as u32,
                            AtomicBool::new(false),
                            io::RunState::new(page),
                        ),
                        true,
                    )
                }
            }
            _ => linux_err(ENOTTY),
        },
        Object::Cpu(vm, cpu, busy, page) => {
            if busy.swap(true, Ordering::Acquire) {
                return Some(linux_err(EBUSY));
            }
            let ret = match cmd {
                0x4008ae90 if extension(7) != 0 => cpuid::set(vm.id, *cpu, arg),
                0xc008ae91 if extension(7) != 0 => cpuid::get(arg, Some((vm.id, *cpu))),
                0xc008ae88 | 0x4008ae89 if virt::virt_type() == virt::VirtType::Svm => {
                    msr::access(vm.id, *cpu, arg, cmd == 0x4008ae89)
                }
                0x8138ae83 | 0x4138ae84 if virt::virt_type() == virt::VirtType::Svm => {
                    sregs::access(vm.id, *cpu, arg, cmd == 0x4138ae84)
                }
                0x81a0ae8c | 0x41a0ae8d => io::fpu(vm.id, *cpu, arg, cmd == 0x41a0ae8d),
                0x8004ae98 => mp_state(vm.id, *cpu, arg, false),
                0x4004ae99 => mp_state(vm.id, *cpu, arg, true),
                0x4004ae86 if virt::virt_type() == virt::VirtType::Svm => {
                    interrupt(vm.id, *cpu, arg)
                }
                0xae80 if arg == 0 => run(vm.id, *cpu, page),
                0xaea3 if extension(61) != 0 => tsc_khz(), // KVM_GET_TSC_KHZ
                0x8090ae81 => regs(vm.id, *cpu, arg, false),
                0x4090ae82 => regs(vm.id, *cpu, arg, true),
                _ => linux_err(ENOTTY),
            };
            busy.store(false, Ordering::Release);
            ret
        }
    };
    if ret == linux_err(ENOTTY) || cmd == 0xae03 && ret == 0 {
        crate::serial_verbose_println!(
            "lxe kvm: unsupported ioctl={:#x} cap={}",
            cmd,
            if cmd == 0xae03 { arg } else { 0 }
        );
    }
    Some(ret)
}

// Linux puts RSP before RBP and includes RIP/RFLAGS in KVM_GET_REGS.
// AVM keeps RIP and RFLAGS with the segment/control register snapshot.
fn regs(id: u32, cpu: u32, ptr: u64, write: bool) -> u64 {
    use handlers::helpers::{copy_to_user_bytes, copy_user_bytes};
    macro_rules! native {
        ($name:ident $(,$arg:expr)*) => {
            match virt::virt_type() {
                virt::VirtType::Vmx => virt::vmx::$name(id,cpu $(,$arg)*),
                virt::VirtType::Svm => virt::svm::$name(id,cpu $(,$arg)*),
                virt::VirtType::None => return linux_err(ENODEV),
            }
        };
    }
    let Some(mut s) = native!(get_sregs) else {
        return linux_err(EIO);
    };
    const SIZE: usize = 18 * 8;
    if write {
        let Some(bytes) = copy_user_bytes(ptr, SIZE, SIZE) else {
            return linux_err(EFAULT);
        };
        let val = |i: usize| u64::from_ne_bytes(bytes[i * 8..i * 8 + 8].try_into().unwrap());
        let g = virt::GuestGprs {
            rax: val(0),
            rbx: val(1),
            rcx: val(2),
            rdx: val(3),
            rsi: val(4),
            rdi: val(5),
            rsp: val(6),
            rbp: val(7),
            r8: val(8),
            r9: val(9),
            r10: val(10),
            r11: val(11),
            r12: val(12),
            r13: val(13),
            r14: val(14),
            r15: val(15),
        };
        s.rsp = g.rsp;
        s.rip = val(16);
        s.rflags = (val(17) & 0x3f7fd7) | 2;
        if !native!(set_sregs, &s) || !native!(set_regs, &g) {
            return linux_err(EIO);
        }
    } else {
        let Some(g) = native!(get_regs) else {
            return linux_err(EIO);
        };
        let mut bytes = [0u8; SIZE];
        let vals = [
            g.rax, g.rbx, g.rcx, g.rdx, g.rsi, g.rdi, g.rsp, g.rbp, g.r8, g.r9, g.r10, g.r11,
            g.r12, g.r13, g.r14, g.r15, s.rip, s.rflags,
        ];
        for (out, v) in bytes.chunks_exact_mut(8).zip(vals) {
            out.copy_from_slice(&v.to_ne_bytes());
        }
        if !copy_to_user_bytes(ptr, &bytes, SIZE) {
            return linux_err(EFAULT);
        }
    }
    0
}

fn mp_state(id: u32, cpu: u32, ptr: u64, write: bool) -> u64 {
    use handlers::helpers::{copy_to_user_bytes, copy_user_bytes};
    use virt::VcpuMpState;
    if write {
        let Some(bytes) = copy_user_bytes(ptr, 4, 4) else {
            return linux_err(EFAULT);
        };
        let value = u32::from_ne_bytes(bytes[..].try_into().unwrap());
        let state = match value {
            0 => VcpuMpState::Runnable,
            1 => VcpuMpState::Uninitialized,
            2 => VcpuMpState::InitReceived,
            3 => VcpuMpState::Halted,
            _ => return linux_err(EINVAL),
        };
        if virt::syscalls::sys_vcpu_set_mp_state(id, cpu, state as u32) != 0 {
            return linux_err(EIO);
        }
    } else {
        let value = virt::syscalls::sys_vcpu_get_mp_state(id, cpu);
        let state: u32 = match VcpuMpState::from_u32(value) {
            Some(VcpuMpState::Runnable) => 0,
            Some(VcpuMpState::Uninitialized) => 1,
            Some(VcpuMpState::InitReceived) => 2,
            Some(VcpuMpState::Halted) => 3,
            None => return linux_err(EIO),
        };
        if !copy_to_user_bytes(ptr, &state.to_ne_bytes(), 4) {
            return linux_err(EFAULT);
        }
    }
    0
}

fn set_memory(id: u32, ptr: u64) -> u64 {
    let Some(bytes) = handlers::helpers::copy_user_bytes(ptr, 32, 32) else {
        return linux_err(EFAULT);
    };
    let val = |i: usize| u64::from_ne_bytes(bytes[i * 8..i * 8 + 8].try_into().unwrap());
    if val(0) >> 32 != 0 {
        return linux_err(EINVAL);
    }
    if val(2) == 0 {
        return match virt::virt_type() {
            virt::VirtType::Svm if virt::svm::remove_guest_memory(id, val(0) as u32) => 0,
            virt::VirtType::Svm => linux_err(EINVAL),
            _ => linux_err(EOPNOTSUPP),
        };
    }
    if virt::register_guest_memory(id, val(0) as u32, val(1), val(2), val(3), true, true) {
        0
    } else {
        crate::serial_verbose_println!("lxe kvm: rejected slot={} gpa={:#x} size={:#x}",val(0),val(1),val(2));
        linux_err(EINVAL)
    }
}

pub(super) fn mmap(
    id: u32,
    addr: u64,
    len: u64,
    fixed: bool,
    prot: u64,
    offset: u64,
    shared: bool,
) -> u64 {
    if !allowed() {
        return linux_err(EACCES);
    }
    let Some(obj) = HANDLES
        .lock()
        .iter()
        .find(|h| h.id == id)
        .map(|h| h.object.clone())
    else {
        return linux_err(EBADF);
    };
    let Object::Cpu(vm, _, _, page) = obj.as_ref() else {
        return linux_err(ENODEV);
    };
    if vm.owner != owner() || !shared || prot & !3 != 0 {
        return linux_err(EINVAL);
    }
    memory::map_shm_object(&page.page, addr, len, if fixed { LINUX_MAP_FIXED } else { 0 }, prot, offset, true, None)
}

/// The run page is shared with userspace. Access individual ABI fields
/// through the owned frame, never through an mmap address that can go stale.
fn clock(id: u32, arg: u64, set: bool) -> u64 {
    use handlers::helpers::{copy_to_user_bytes, copy_user_bytes};
    const SIZE: usize = 48;
    if set {
        let Some(data) = copy_user_bytes(arg, SIZE, SIZE) else {
            return linux_err(EFAULT);
        };
        // No stable-TSC or realtime-adjustment capability advertised.
        if data[8..12] != [0; 4] {
            return linux_err(EINVAL);
        }
        let value = u64::from_le_bytes(data[..8].try_into().unwrap());
        if virt::svm::kvm_clock(id, Some(value)).is_none() {
            return linux_err(EBUSY);
        }
    } else {
        let Some(value) = virt::svm::kvm_clock(id, None) else {
            return linux_err(EIO);
        };
        let mut data = [0; SIZE];
        data[..8].copy_from_slice(&value.to_le_bytes());
        if !copy_to_user_bytes(arg, &data, SIZE) {
            return linux_err(EFAULT);
        }
    }
    0
}

fn interrupt(id: u32, cpu: u32, arg: u64) -> u64 {
    let Some(bytes) = handlers::helpers::copy_user_bytes(arg, 4, 4) else {
        return linux_err(EFAULT);
    };
    let irq = u32::from_le_bytes(bytes[..4].try_into().unwrap());
    if irq > 255 {
        return linux_err(EINVAL);
    }
    match virt::svm::kvm_interrupt(id, cpu, irq as u8) {
        Some(true) => 0,
        Some(false) => linux_err(EEXIST),
        None => linux_err(EIO),
    }
}

/// Tell the program what an interrupt controller of its own needs to know.
/// Returns the task priority of the guest.
fn publish_state(id: u32, cpu: u32, ptr: *mut u8) -> Option<u64> {
    let (ready, enabled, tpr, base) = virt::svm::kvm_run_state(id, cpu)?;
    unsafe {
        ptr.add(12).write_volatile(ready as u8);
        ptr.add(13).write_volatile(enabled as u8);
        ptr.add(16).cast::<u64>().write_volatile(tpr);
        ptr.add(24).cast::<u64>().write_volatile(base);
    }
    Some(tpr)
}

fn run(id: u32, cpu: u32, page: &io::RunState) -> u64 {
    let Some(ptr) = crate::memory::physmap::phys_to_virt(page.page.frames()[0]) else {
        return linux_err(EIO);
    };
    let result = enter(id, cpu, page, ptr);
    // As on Linux also after a return without entering the guest. QEMU takes
    // the zero of an untouched page for a local APIC that was switched off.
    if virt::virt_type() == virt::VirtType::Svm && publish_state(id, cpu, ptr).is_none() {
        return linux_err(EIO);
    }
    result
}

fn enter(id: u32, cpu: u32, page: &io::RunState, ptr: *mut u8) -> u64 {
    use virt::exit_reason as reason;
    if let Err(e) = page.complete(id, cpu) {
        return e;
    }
    if unsafe { ptr.add(1).read_volatile() } != 0 {
        return linux_err(EINTR);
    }
    match virt::VcpuMpState::from_u32(virt::syscalls::sys_vcpu_get_mp_state(id, cpu)) {
        Some(virt::VcpuMpState::Runnable) => {}
        Some(_) => return linux_err(EAGAIN),
        None => return linux_err(EIO),
    }
    let request = unsafe { ptr.read_volatile() } != 0;
    let mut cr8 = unsafe { ptr.add(16).cast::<u64>().read_volatile() };
    if cr8 > 15 {
        return linux_err(EINVAL);
    }
    let exit = loop {
        let result = match virt::virt_type() {
            virt::VirtType::Vmx => virt::vmx::vcpu_run(id, cpu),
            virt::VirtType::Svm => {
                let exit = virt::svm::kvm_run(id, cpu, request, cr8);
                let Some((_, _, tpr, _)) = virt::svm::kvm_run_state(id, cpu) else {
                    return linux_err(EIO);
                };
                cr8 = tpr;
                exit
            }
            virt::VirtType::None => return linux_err(ENODEV),
        };
        let Some(exit) = result else {
            return linux_err(EIO);
        };
        // The guest uses a page of its memory for the first time.
        const PRESENT: u64 = 1;
        let missing = exit.reason == reason::EPT_VIOLATION && exit.qualification & PRESENT == 0;
        let provided = missing.then(|| virt::populate(id, exit.guest_phys_addr)).flatten();
        if provided == Some(false) {
            return linux_err(EFAULT);
        }
        // The kernel has dealt with these exits. Like Linux, go on with the
        // guest instead of returning. A virtual machine monitor takes its
        // global lock after every return, so its other threads would starve.
        let handled = matches!(
            exit.reason,
            reason::PREEMPTION_TIMER
                | reason::EXTERNAL_INTERRUPT
                | reason::CPUID_EMULATED
                | reason::CR_ACCESS_EMULATED
                | reason::CACHE_EMULATED
                | reason::MSR_EMULATED
        ) || provided.is_some();
        if !handled {
            break exit;
        }
        if scheduler::current_signal_interrupts_io() || unsafe { ptr.add(1).read_volatile() } != 0 {
            return linux_err(EINTR);
        }
    };
    let code: u32 = match exit.reason {
        reason::IO_INSTRUCTION => return page.io(id, cpu, ptr, &exit),
        reason::EPT_VIOLATION if virt::virt_type() == virt::VirtType::Svm => {
            return page.mmio(id, cpu, ptr, &exit)
        }
        reason::HLT_EMULATED => 5,
        reason::IRQ_WINDOW => 7,
        reason::SHUTDOWN | reason::TRIPLE_FAULT => 8,
        _ => {
            crate::serial_verbose_println!(
                "lxe kvm: unhandled exit={} gpa={:#x}",
                exit.reason,
                exit.guest_phys_addr
            );
            return linux_err(EOPNOTSUPP);
        }
    };
    unsafe {
        ptr.add(8).cast::<u32>().write_volatile(code);
    }
    0
}
