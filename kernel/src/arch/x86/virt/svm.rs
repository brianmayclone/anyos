//! AMD-V (SVM) support.
//!
//! Implements VMCB management, VMRUN, and exit handling for AMD processors.

use alloc::boxed::Box;
use core::sync::atomic::{AtomicU32, Ordering};

use super::{
    guest_debug,
    alloc_page_zeroed, free_page, rdmsr, wrmsr, CpuidEntry, GuestFpuState, GuestGprs, GuestSregs,
    MemoryRegion, VcpuMpState, VmExitInfo,
};
use crate::sync::spinlock::Spinlock;

mod bitmap;
pub(crate) mod breakpoints;
mod cpuid;
mod cr;
mod diagnostics;
mod exception;
mod pvclock;
mod state;
pub use state::{
    get_dirty_log, get_fpu, get_mp_state, get_regs, get_sregs, inject_exception, inject_irq,
    inject_nmi, set_fpu, set_guest_debug, set_mp_state, set_regs, set_sregs, translate_gva, vcpu_pause, vcpu_resume,
};

// ── MSR addresses ────────────────────────────────────────────────────────

const MSR_PATCH_LEVEL: u32 = 0x8b;
const MSR_MCG_STATUS: u32 = 0x17a;
const MSR_MCG_CTL: u32 = 0x17b;
const MSR_MTRR_DEFAULT: u32 = 0x2ff;

fn valid_mtrr_type(t: u8) -> bool {
    matches!(t, 0 | 1 | 4..=6)
}

// A VMM can restore a CPU with disabled MTRRs before applying the rest
// of its state. Keep inactive ranges private to that vCPU. No MTRR
// CPUID bit, guest activation or host cache programming is implied.
fn inactive_range_index(index: u32, value: Option<u64>) -> Option<usize> {
    let v = value.unwrap_or(0);
    if (0x200..=0x20f).contains(&index) {
        let low = v & 0xfff;
        let width = crate::arch::x86::cpuid::cpuid(0x8000_0008, 0).0 & 255;
        if !(32..=52).contains(&width) || v >> width != 0 { return None; }
        if index & 1 == 0 {
            if low > 255 || !valid_mtrr_type(low as u8) { return None; }
        } else if low & !0x800 != 0 {
            return None;
        }
        return Some((index - 0x200) as usize);
    }
    let slot = match index {
        0x250 => 16,
        0x258..=0x259 => 17 + (index - 0x258) as usize,
        0x268..=0x26f => 19 + (index - 0x268) as usize,
        _ => return None,
    };
    v.to_le_bytes().into_iter().all(valid_mtrr_type).then_some(slot)
}

const MSR_TSC: u32 = 0x10;
const MSR_PAT: u32 = 0x277;
fn valid_pat(value: u64) -> bool {
    value.to_le_bytes().iter().all(|v| matches!(*v, 0 | 1 | 4..=7))
}

const MSR_EFER: u32 = 0xC000_0080;
const MSR_VM_HSAVE_PA: u32 = 0xC001_0117;
const EFER_SVME: u64 = 1 << 12;

// These are guest VMCB fields. Never pass a user supplied index to RDMSR
// or WRMSR on the host. EFER is also part of the special register snapshot.
pub(crate) const GUEST_MSRS: &[u32] = &[
    MSR_PATCH_LEVEL, MSR_MCG_STATUS, MSR_MCG_CTL, MSR_MTRR_DEFAULT,
    0x200, 0x201, 0x202, 0x203, 0x204, 0x205, 0x206, 0x207,
    0x208, 0x209, 0x20a, 0x20b, 0x20c, 0x20d, 0x20e, 0x20f,
    0x250, 0x258, 0x259, 0x268, 0x269, 0x26a, 0x26b, 0x26c, 0x26d, 0x26e, 0x26f,
    MSR_TSC, 0x11, 0x12, 0x4b56_4d00, 0x4b56_4d01, 0x174, 0x175, 0x176, MSR_PAT, 0xc000_0081, 0xc000_0082, 0xc000_0083, 0xc000_0084,
    0xc000_0100, 0xc000_0101, 0xc000_0102,
];

fn guest_msr(state: &mut VmcbStateSave, index: u32) -> Option<&mut u64> {
    match index {
        MSR_EFER => Some(&mut state.efer),
        MSR_PAT => Some(&mut state.pat),
        0xc000_0081 => Some(&mut state.star),
        0xc000_0082 => Some(&mut state.lstar),
        0xc000_0083 => Some(&mut state.cstar),
        0xc000_0084 => Some(&mut state.sfmask),
        0xc000_0100 => Some(&mut state.fs.base),
        0xc000_0101 => Some(&mut state.gs.base),
        0xc000_0102 => Some(&mut state.kernel_gs_base),
        0x174 => Some(&mut state.sysenter_cs),
        0x175 => Some(&mut state.sysenter_esp),
        0x176 => Some(&mut state.sysenter_eip),
        _ => None,
    }
}

/// Registers that VMLOAD and VMSAVE switch between host and guest. The guest
/// reads and writes its own without an exit: Windows writes the last one at
/// many returns to a program. EFER and PAT are not among them.
const SWITCHED_MSRS: [u32; 10] = [
    0x174, 0x175, 0x176, 0xc000_0081, 0xc000_0082, 0xc000_0083, 0xc000_0084,
    0xc000_0100, 0xc000_0101, 0xc000_0102,
];

/// Permit reads and writes of `msr`. AMD APM Vol. 2 §15.11: two bits for each
/// register, the ranges from 0 and from 0xc000_0000 have 2 KiB each.
fn permit_msr(map: &mut [u8], msr: u32) {
    let index = (msr & 0x1fff) as usize;
    let range = if msr >= 0xc000_0000 { 0x800 } else { 0 };
    map[range + index / 4] &= !(3 << (index % 4 * 2));
}

#[cfg(feature = "kunit")]
pub(crate) fn test_permitted_msrs(ctx: &mut crate::kunit::TestContext) {
    let mut map = alloc::vec![0xffu8; 8192];
    SWITCHED_MSRS.iter().for_each(|msr| permit_msr(&mut map, *msr));
    // Two bits for each register: 0x174 starts at bit 0x2e8, 0xc000_0102 at
    // bit 0x4204.
    ctx.expect_true(map[0x5d] == 0xc0, "SYSENTER registers");
    ctx.expect_true(map[0x840] == 0xc0, "FS and GS base, TSC_AUX stays intercepted");
    let open: u32 = map.iter().map(|byte| byte.count_zeros()).sum();
    ctx.expect_true(open == 2 * SWITCHED_MSRS.len() as u32, "nothing else is open");
}

// KVM_GET_CLOCK and the vCPU time pages share one epoch. Rebase at a
// stopped-vCPU boundary so a restore never reads an active VMCB.
pub(crate) fn kvm_clock(id: u32, set: Option<u64>) -> Option<u64> {
    let mut vms = VMS.lock();
    let vm = find_vm_mut(&mut vms, id)?;
    let now = pvclock::now();
    if let Some(value) = set {
        if vm.vcpus.iter().flatten().any(|v| v.running) { return None; }
        vm.clock_bias = value.wrapping_sub(now);
        pvclock::write_wall(&vm.pinned, vm.wall_clock, vm.clock_bias);
        for vcpu in vm.vcpus.iter_mut().flatten() {
            vcpu.last_time_update = 0;
        }
    }
    Some(now.wrapping_add(vm.clock_bias))
}

pub(crate) fn access_guest_msr(
    vm: u32, cpu: u32, index: u32, value: Option<u64>,
) -> Option<u64> {
    if !GUEST_MSRS.contains(&index) && !(0x400..=0x427).contains(&index) { return None; }
    if let Some(page) = value.filter(|_| pvclock::is_clock(index)) {
        super::populate(vm, page & !1);
    }
    let mut vms = VMS.lock();
    let vm = find_vm_mut(&mut vms, vm)?;
    let vcpu = vm.vcpus[vcpu_index(cpu)?].as_mut()?;
    if vcpu.running { return None; }
    let vmcb = unsafe { &mut *(super::phys_to_virt(vcpu.vmcb_phys) as *mut Vmcb) };
    if pvclock::is_clock(index) {
        return pvclock::access(
            &vm.pinned,
            &mut vm.wall_clock,
            &mut vcpu.system_time,
            vmcb.control.tsc_offset,
            vm.clock_bias,
            index,
            value,
        );
    }
    if index == MSR_TSC {
        // SVM applies this per-vCPU offset to RDTSC in hardware.
        let now = crate::arch::x86::pit::rdtsc();
        if let Some(tsc) = value {
            vmcb.control.tsc_offset = tsc.wrapping_sub(now);
            vcpu.last_time_update = 0;
        }
        return Some(now.wrapping_add(vmcb.control.tsc_offset));
    }
    // The guest CPU revision belongs to the virtual CPU model. A VMM can
    // restore it, while guest writes cannot update host microcode.
    let slot = match index {
        MSR_PATCH_LEVEL => &mut vcpu.patch_level,
        MSR_MCG_STATUS if value.is_none_or(|v| v & !7 == 0) => &mut vcpu.mcg_status,
        0x200..=0x20f | 0x250 | 0x258..=0x259 | 0x268..=0x26f => {
            let slot = inactive_range_index(index, value)?;
            let ranges = vcpu.inactive_mtrrs.get_or_insert_with(|| alloc::boxed::Box::new([0; 27]));
            &mut ranges[slot]
        }
        MSR_MCG_CTL | 0x400..=0x427 => {
            if index == MSR_MCG_CTL && value.is_some_and(|v| v != 0 && v != u64::MAX) {
                return None;
            }
            let slot = if index == MSR_MCG_CTL { 40 } else { (index - 0x400) as usize };
            let registers = vcpu.machine_check.get_or_insert_with(|| alloc::boxed::Box::new([0; 41]));
            &mut registers[slot]
        }
        // Reject attempts to activate the restored ranges.
        MSR_MTRR_DEFAULT if value.is_none_or(|v| matches!(v, 0 | 1 | 4..=6)) => {
            &mut vcpu.mtrr_default
        }
        _ => guest_msr(&mut vmcb.state, index)?,
    };
    if let Some(val) = value {
        if index == MSR_PAT && !valid_pat(val) { return None; }
        if matches!(index, 0xc000_0082 | 0xc000_0083 | 0xc000_0100..=0xc000_0102)
            && ((val << 16) as i64 >> 16) as u64 != val {
            return None;
        }
        *slot = val;
    }
    Some(*slot)
}

// ── SVM exit codes ───────────────────────────────────────────────────────

pub const VMEXIT_CPUID: u64 = 0x72;
pub const VMEXIT_INVD: u64 = 0x76;
pub const VMEXIT_PAUSE: u64 = 0x77;
pub const VMEXIT_HLT: u64 = 0x78;
pub const VMEXIT_INVLPG: u64 = 0x79;
pub const VMEXIT_INVLPGA: u64 = 0x7A;
pub const VMEXIT_IOIO: u64 = 0x7B;
pub const VMEXIT_MSR: u64 = 0x7C;
pub const VMEXIT_SHUTDOWN: u64 = 0x7F;
pub const VMEXIT_VMRUN: u64 = 0x80;
pub const VMEXIT_VMMCALL: u64 = 0x81;
pub const VMEXIT_WBINVD: u64 = 0x89;
pub const VMEXIT_XSETBV: u64 = 0x8D;
pub const VMEXIT_INTR: u64 = 0x60;
pub const VMEXIT_NPF: u64 = 0x400;
pub const VMEXIT_INVALID: u64 = u64::MAX;

// ── VMCB structures ─────────────────────────────────────────────────────

/// VMCB control area (offset 0x000-0x3FF).
#[derive(Clone, Copy)]
#[repr(C)]
struct VmcbControl {
    intercept_cr_reads: u16,   // 0x000
    intercept_cr_writes: u16,  // 0x002
    intercept_dr_reads: u16,   // 0x004
    intercept_dr_writes: u16,  // 0x006
    intercept_exceptions: u32, // 0x008
    intercepts_low: u32,       // 0x00C — misc intercepts low dword
    intercepts_high: u32,      // 0x010 — misc intercepts high dword
    _reserved1: [u8; 0x040 - 0x014],
    iopm_base_pa: u64,  // 0x040
    msrpm_base_pa: u64, // 0x048
    tsc_offset: u64,    // 0x050
    guest_asid: u32,    // 0x058
    tlb_control: u8,    // 0x05C
    _reserved2: [u8; 0x060 - 0x05D],
    vintr: u64,            // 0x060
    interrupt_shadow: u64, // 0x068
    exit_code: u64,        // 0x070
    exit_info1: u64,       // 0x078
    exit_info2: u64,       // 0x080
    exit_int_info: u64,    // 0x088
    np_enable: u64,        // 0x090 — bit 0 enables NPT
    _reserved3: [u8; 0x0A8 - 0x098],
    event_inj: u64,                // 0x0A8 — EVENTINJ (event injection)
    ncr3: u64,                     // 0x0B0 — nested CR3 (NPT root)
    _reserved4: u64,               // 0x0B8 — virtualization extensions, unused
    clean_bits: u32,               // 0x0C0
    _reserved5: u32,               // 0x0C4
    next_rip: u64,                 // 0x0C8 — valid when host supports NRIPS
    fetched_instruction_len: u8,   // 0x0D0 — decode assists, when supported
    fetched_instruction: [u8; 15], // 0x0D1
    _reserved6: [u8; 0x400 - 0x0E0],
}

/// VMCB segment descriptor.
#[derive(Clone, Copy, Default)]
#[repr(C)]
struct VmcbSegment {
    selector: u16,
    attrib: u16,
    limit: u32,
    base: u64,
}

/// VMCB state-save area (offset 0x400-0xFFF).
#[derive(Clone, Copy)]
#[repr(C)]
struct VmcbStateSave {
    es: VmcbSegment,   // 0x000 (absolute VMCB offset 0x400)
    cs: VmcbSegment,   // 0x010
    ss: VmcbSegment,   // 0x020
    ds: VmcbSegment,   // 0x030
    fs: VmcbSegment,   // 0x040
    gs: VmcbSegment,   // 0x050
    gdtr: VmcbSegment, // 0x060
    ldtr: VmcbSegment, // 0x070
    idtr: VmcbSegment, // 0x080
    tr: VmcbSegment,   // 0x090
    _reserved1: [u8; 0x0CB - 0x0A0],
    cpl: u8, // 0x0CB
    _reserved2: [u8; 0x0D0 - 0x0CC],
    efer: u64, // 0x0D0
    _reserved3: [u8; 0x148 - 0x0D8],
    cr4: u64,    // 0x148
    cr3: u64,    // 0x150
    cr0: u64,    // 0x158
    dr7: u64,    // 0x160
    dr6: u64,    // 0x168
    rflags: u64, // 0x170
    rip: u64,    // 0x178
    _reserved4: [u8; 0x1D8 - 0x180],
    rsp: u64, // 0x1D8
    _reserved5: [u8; 0x1F8 - 0x1E0],
    rax: u64, // 0x1F8
    star: u64,
    lstar: u64,
    cstar: u64,
    sfmask: u64,
    kernel_gs_base: u64,
    sysenter_cs: u64,
    sysenter_esp: u64,
    sysenter_eip: u64,
    cr2: u64,
    _reserved6: [u8; 0x268 - 0x248],
    pat: u64,
    _reserved7: [u8; 0x0C00 - 0x270],
}

/// Full VMCB (4KB aligned).
#[repr(C, align(4096))]
struct Vmcb {
    control: VmcbControl,
    state: VmcbStateSave,
}

const _: [(); 0x400] = [(); core::mem::size_of::<VmcbControl>()];
const _: [(); 0x0C00] = [(); core::mem::size_of::<VmcbStateSave>()];
const _: [(); 0x1000] = [(); core::mem::size_of::<Vmcb>()];

// ── Per-CPU state ────────────────────────────────────────────────────────

use crate::arch::x86::smp::MAX_CPUS;
static mut HSAVE_AREAS: [u64; MAX_CPUS] = [0; MAX_CPUS];

// ── VM storage ───────────────────────────────────────────────────────────

static NEXT_VM_ID: AtomicU32 = AtomicU32::new(1);
const MAX_VMS: usize = 64;
const MAX_VCPUS_PER_VM: usize = 16;
const DIRTY_LOG_SLOTS: usize = 32;
const DIRTY_LOG_WORDS_PER_SLOT: usize = 64;
const DIRTY_LOG_TOTAL_WORDS: usize = DIRTY_LOG_SLOTS * DIRTY_LOG_WORDS_PER_SLOT;

/// Per-processor CPUID overrides for VMMs which supply complete tables.
/// None preserves the native AVM machine-wide fallback.
pub(crate) struct IndexedCpuid {
    pub entry: CpuidEntry,
    pub indexed: bool,
    pub stateful: bool,
    pub next: core::sync::atomic::AtomicBool,
}
type CpuidTable = alloc::sync::Arc<alloc::vec::Vec<IndexedCpuid>>;

pub(crate) fn set_vcpu_cpuid(vm: u32, cpu: u32, table: CpuidTable) -> bool {
    let Some(idx) = vcpu_index(cpu) else { return false };
    let mut vms = VMS.lock();
    let Some(vcpu) = find_vm_mut(&mut vms, vm).and_then(|v| v.vcpus[idx].as_mut()) else {
        return false;
    };
    if vcpu.running { return false; }
    vcpu.cpuid = Some(table);
    true
}

pub(crate) fn vcpu_cpuid(vm: u32, cpu: u32) -> Option<CpuidTable> {
    let vms = VMS.lock();
    find_vm(&vms, vm)?.vcpus[vcpu_index(cpu)?].as_ref()?.cpuid.clone()
}

pub(crate) fn filter_cpuid(entry: &mut CpuidEntry) {
    // LXE exposes a guest PAT, but no virtual MTRR ranges. Do not copy
    // the outer machine's MTRR feature into either guest feature leaf.
    if matches!(entry.function, 1 | 0x8000_0001) {
        // No physical machine-check banks are assigned to a guest.
        entry.edx &= !((1 << 7) | (1 << 12) | (1 << 14));
    }
    (entry.eax, entry.ebx, entry.ecx, entry.edx) = cpuid::sanitize(
        entry.function, entry.index, entry.eax, entry.ebx, entry.ecx, entry.edx,
    );
}

// KVM supplies APIC state through its userspace interrupt controller.
// Native AVM continues to receive raw APIC_BASE MSR exits.
pub(crate) fn kvm_control(id:u32, cpu:u32, value:Option<(u64,u64,u64)>) -> Option<(u64,u64)> {
    let mut vms = VMS.lock();
    let vcpu = find_vm_mut(&mut vms, id)?.vcpus[vcpu_index(cpu)?].as_mut()?;
    if vcpu.running { return None; }
    let vmcb = unsafe { &mut *(super::phys_to_virt(vcpu.vmcb_phys) as *mut Vmcb) };
    if let Some((cr2, cr8, base)) = value {
        vmcb.state.cr2 = cr2;
        vmcb.control.vintr = (vmcb.control.vintr & !15) | (cr8 & 15);
        vcpu.kvm_apic_base = Some(base);
    }
    Some((vmcb.state.cr2, vcpu.kvm_apic_base.unwrap_or(if cpu==0 {0xfee00900} else {0xfee00800})))
}

pub(crate) fn port_bytes(id: u32, gpa: u64, bytes: &mut [u8], write: bool) -> bool {
    let vms = VMS.lock();
    find_vm(&vms, id).is_some_and(|vm| {
        bytes.len() <= 256 && vm.pinned.port_bytes(gpa, bytes, write)
    })
}

struct SvmVcpu {
    patch_level: u64,
    mcg_status: u64,
    mtrr_default: u64,
    inactive_mtrrs: Option<alloc::boxed::Box<[u64; 27]>>,
    /// MCG_CTL and the registers of ten banks. Kept for the monitor, which
    /// writes them in one batch with others; no machine check is delivered.
    machine_check: Option<alloc::boxed::Box<[u64; 41]>>,
    system_time: u64,
    last_time_update: u64,
    kvm_apic_base: Option<u64>,
    cpuid: Option<CpuidTable>,
    host_vmcb_phys: u64,
    running: bool,
    /// Processor of this computer that carries it out while `running`.
    on_cpu: u32,
    /// See `kick`.
    kicked: bool,
    vmcb_phys: u64,
    /// Non-RAX GPRs (RAX is in the VMCB state-save area).
    guest_gprs: GuestGprs,
    guest_fpu: GuestFpuState,
    iopm_phys: u64,
    msrpm_phys: u64,
    paused: bool,
    mp_state: VcpuMpState,
    /// See `guest_debug`.
    debug: u32,
    /// Carry out the next change of a control register in hardware.
    pass_cr: bool,
    breakpoints: breakpoints::Breakpoints,
}

struct SvmVm {
    wall_clock: u64,
    clock_bias: u64,
    /// No vCPU enters the guest before this tick, see `with_stopped`.
    hold_until: u64,
    owner: u64,
    id: u32,
    active: bool,
    vcpus: [Option<SvmVcpu>; MAX_VCPUS_PER_VM],
    npt_root: u64,
    pinned: super::pinned::Slots,
    memory_regions: [Option<MemoryRegion>; 32],
    cpuid_table: [Option<CpuidEntry>; 64],
    cpuid_count: usize,
    dirty_log: [u64; DIRTY_LOG_TOTAL_WORDS],
}

// A machine is 32 KiB. An empty place is only a null pointer, so the table
// takes no room in the kernel file, which has to fit twice on the boot volume.
static VMS: Spinlock<[Option<Box<SvmVm>>; MAX_VMS]> = Spinlock::new([const { None }; MAX_VMS]);

// ── SVM intercept bits ───────────────────────────────────────────────────

const INTERCEPT_CPUID: u64 = 1 << 18;
const INTERCEPT_INTR: u64 = 1 << 0;
const INTERCEPT_HLT: u64 = 1 << 24;
const INTERCEPT_IOIO_PROT: u64 = 1 << 27;
const INTERCEPT_MSR_PROT: u64 = 1 << 28;
const INTERCEPT_SHUTDOWN: u64 = 1 << 31;
const INTERCEPT_VMRUN: u64 = 1 << 32;
const INTERCEPT_VMMCALL: u64 = 1 << 33;
const INTERCEPT_VMLOAD: u64 = 1 << 34;
const INTERCEPT_VMSAVE: u64 = 1 << 35;
const INTERCEPT_STGI: u64 = 1 << 36;
const INTERCEPT_CLGI: u64 = 1 << 37;
const INTERCEPT_SKINIT: u64 = 1 << 38;
const INTERCEPT_WBINVD: u64 = 1 << 41;
const INTERCEPT_XSETBV: u64 = 1 << 45;

// ── Global init ──────────────────────────────────────────────────────────

pub fn global_init() {
    // Nothing needed globally.
}

// ── Per-CPU init ─────────────────────────────────────────────────────────

pub fn per_cpu_init() {
    let cpu_id = crate::arch::x86::smp::current_cpu_id() as usize;
    if cpu_id >= MAX_CPUS {
        return;
    }

    unsafe {
        // Set EFER.SVME (bit 12)
        let efer = rdmsr(MSR_EFER);
        wrmsr(MSR_EFER, efer | EFER_SVME);

        // Allocate host save area
        let hsave = match alloc_page_zeroed() {
            Some(p) => p,
            None => {
                crate::serial_println!("SVM: CPU {} — failed to allocate host save area", cpu_id);
                return;
            }
        };

        // Write physical address to VM_HSAVE_PA MSR
        wrmsr(MSR_VM_HSAVE_PA, hsave);
        HSAVE_AREAS[cpu_id] = hsave;

        crate::serial_verbose_println!("SVM: CPU {} — SVME enabled, HSAVE at {:#x}", cpu_id, hsave);
    }
}

pub(super) fn per_cpu_restart() {
    let area = unsafe { HSAVE_AREAS[crate::arch::x86::smp::current_cpu_id() as usize] };
    if area != 0 {
        unsafe { wrmsr(MSR_VM_HSAVE_PA, area) };
    }
}
pub(super) fn in_use() -> bool {
    VMS.lock().iter().any(Option::is_some)
}

// ── VM lifecycle ─────────────────────────────────────────────────────────

pub fn create_vm() -> u32 {
    let id = NEXT_VM_ID.fetch_add(1, Ordering::Relaxed);

    let npt_root = match super::ept::create_npt_root() {
        Some(r) => r,
        None => return 0,
    };

    let vm = Box::new(SvmVm {
        wall_clock: 0,
        clock_bias: pvclock::now().wrapping_neg(),
        hold_until: 0,
        owner: super::current_owner(),
        id,
        active: true,
        vcpus: [const { None }; MAX_VCPUS_PER_VM],
        npt_root,
        pinned: super::pinned::Slots::default(),
        memory_regions: [const { None }; 32],
        cpuid_table: [const { None }; 64],
        cpuid_count: 0,
        dirty_log: [0; DIRTY_LOG_TOTAL_WORDS],
    });

    let mut vms = VMS.lock();
    for slot in vms.iter_mut() {
        if slot.is_none() {
            *slot = Some(vm);
            return id;
        }
    }
    super::ept::destroy_npt(npt_root);
    0
}

pub fn destroy_vm(vm_id: u32) -> bool {
    destroy_owned(super::current_owner(), Some(vm_id))
}

/// Called after the last thread left the address space, before its pages
/// are returned to the allocator. Handles forced termination as well as
/// callers that exited without closing a device handle.
pub(super) fn release_process(pd: u64) {
    destroy_owned(pd, None);
}

fn destroy_owned(owner: u64, id: Option<u32>) -> bool {
    // Giving back gigabytes takes time. Do it after the lock, at the end.
    let mut gone = [const { None }; MAX_VMS];
    let mut vms = VMS.lock();
    let mut released = false;
    for (slot, gone) in vms.iter_mut().zip(&mut gone) {
        if let Some(vm) = slot {
            if vm.owner == owner && id.is_none_or(|id| id == vm.id) {
                if id.is_some() && vm.vcpus.iter().flatten().any(|c| c.running) {
                    return false;
                }
                for vcpu_opt in vm.vcpus.iter_mut() {
                    if let Some(vcpu) = vcpu_opt.take() {
                        free_page(vcpu.vmcb_phys);
                        free_page(vcpu.host_vmcb_phys);
                        if vcpu.iopm_phys != 0 {
                            bitmap::free_pages(vcpu.iopm_phys, 3);
                        }
                        if vcpu.msrpm_phys != 0 {
                            bitmap::free_pages(vcpu.msrpm_phys, 2);
                        }
                    }
                }
                super::ept::destroy_npt(vm.npt_root);
                *gone = slot.take();
                released = true;
            }
        }
    }
    released
}

/// Register a userspace memory slot without assuming the backing host pages are
/// physically contiguous. The syscall layer maps each translated page
/// separately after registering the full slot for dirty logging and diagnostics.
pub fn register_memory_region(vm_id: u32, slot: u32, gpa: u64, size: u64, hpa: u64) -> bool {
    let mut vms = VMS.lock();
    let vm = match find_vm_mut(&mut vms, vm_id) {
        Some(vm) => vm,
        None => return false,
    };

    let slot_idx = slot as usize;
    if slot_idx >= vm.memory_regions.len() {
        return false;
    }

    vm.memory_regions[slot_idx] = Some(MemoryRegion {
        slot,
        guest_phys: gpa,
        size,
        host_phys: hpa,
    });
    true
}

/// Change a VM while none of its vCPUs executes the guest. Like KVM, wait for
/// them instead of refusing: devices map memory into a running machine. Every
/// interrupt of the host ends VMRUN, the timer at the latest. The hold expires
/// by itself, for the case that the waiting thread is ended.
fn with_stopped<R>(vm_id: u32, change: impl FnOnce(&mut SvmVm) -> R) -> Option<R> {
    const HOLD_TICKS: u64 = 20;
    const GIVE_UP_TICKS: u64 = 2000;
    let ticks = crate::arch::x86::pit::get_ticks64;
    let start = ticks();
    let mut attempts = 0;
    loop {
        {
            let mut vms = VMS.lock();
            let vm = find_vm_mut(&mut vms, vm_id)?;
            if !vm.vcpus.iter().flatten().any(|cpu| cpu.running) {
                vm.hold_until = 0;
                return Some(change(vm));
            }
            if ticks().wrapping_sub(start) > GIVE_UP_TICKS {
                return None;
            }
            vm.hold_until = ticks() + HOLD_TICKS;
        }
        crate::task::scheduler::contention_backoff(&mut attempts);
    }
}

pub(crate) fn reserve_tss(vm_id: u32, start: u64) -> bool {
    with_stopped(vm_id, |vm| vm.pinned.reserve_tss(start)).unwrap_or(false)
}

/// SVM flushes the ASID on every VMRUN, including on another CPU.
/// Release potentially many frame pins after dropping the VM table lock.
pub(crate) fn remove_guest_memory(vm_id: u32, slot: u32) -> bool {
    with_stopped(vm_id, |vm| {
        let region = vm.pinned.remove(vm.npt_root, slot)?;
        if let Some(recorded) = vm.memory_regions.get_mut(slot as usize) {
            *recorded = None;
        }
        Some(region)
    })
    .flatten()
    .is_some()
}

pub(super) fn map_shared_region(vm_id: u32, region: super::pinned::Region) -> bool {
    let mut vms = VMS.lock();
    find_vm_mut(&mut vms, vm_id).is_some_and(|vm| vm.pinned.map(vm.npt_root, region))
}

pub(super) fn guest_page(vm_id: u32, gpa: u64) -> super::pinned::Page {
    let vms = VMS.lock();
    find_vm(&vms, vm_id).map_or(super::pinned::Page::Outside, |vm| vm.pinned.page(gpa))
}

pub(super) fn fill_guest_pages(vm_id: u32, gpa: u64, user: u64, frames: &mut [u64]) -> bool {
    let mut vms = VMS.lock();
    find_vm_mut(&mut vms, vm_id).is_some_and(|vm| vm.pinned.fill(vm.npt_root, gpa, user, frames))
}

pub fn set_cpuid(vm_id: u32, entries: &[CpuidEntry]) -> bool {
    let mut vms = VMS.lock();
    let vm = match find_vm_mut(&mut vms, vm_id) {
        Some(vm) => vm,
        None => return false,
    };

    let count = entries.len().min(vm.cpuid_table.len());
    for i in 0..count {
        vm.cpuid_table[i] = Some(entries[i]);
    }
    vm.cpuid_count = count;
    true
}

pub fn create_vcpu(vm_id: u32, vcpu_id: u32) -> bool {
    let mut vms = VMS.lock();
    let vm = match find_vm_mut(&mut vms, vm_id) {
        Some(vm) => vm,
        None => return false,
    };

    let idx = match vcpu_index(vcpu_id) {
        Some(idx) => idx,
        None => return false,
    };
    if vm.vcpus[idx].is_some() {
        return false;
    }

    unsafe {
        let vmcb_phys = match alloc_page_zeroed() {
            Some(p) => p,
            None => return false,
        };

        // Allocate I/O permission map (3 contiguous pages = 12KB)
        let iopm_phys = match bitmap::alloc_filled_pages(3, 0xFF) {
            Some(p) => p,
            None => {
                free_page(vmcb_phys);
                return false;
            }
        };

        // Allocate MSR permission map (2 contiguous pages = 8KB)
        let msrpm_phys = match bitmap::alloc_filled_pages(2, 0xFF) {
            Some(p) => p,
            None => {
                free_page(vmcb_phys);
                bitmap::free_pages(iopm_phys, 3);
                return false;
            }
        };

        let map = core::slice::from_raw_parts_mut(super::phys_to_virt(msrpm_phys) as *mut u8, 8192);
        SWITCHED_MSRS.iter().for_each(|msr| permit_msr(map, *msr));

        let Some(host_vmcb_phys) = alloc_page_zeroed() else {
            free_page(vmcb_phys);
            bitmap::free_pages(iopm_phys, 3);
            bitmap::free_pages(msrpm_phys, 2);
            return false;
        };

        // Initialize VMCB
        let vmcb = &mut *(super::phys_to_virt(vmcb_phys) as *mut Vmcb);

        // Control area
        let intercepts = INTERCEPT_INTR
            | INTERCEPT_CPUID
            | INTERCEPT_HLT
            | INTERCEPT_IOIO_PROT
            | INTERCEPT_MSR_PROT
            | INTERCEPT_SHUTDOWN
            | INTERCEPT_VMRUN
            | INTERCEPT_VMMCALL
            | INTERCEPT_VMLOAD
            | INTERCEPT_VMSAVE
            | INTERCEPT_STGI
            | INTERCEPT_CLGI
            | INTERCEPT_SKINIT
            | INTERCEPT_WBINVD
            | INTERCEPT_XSETBV;
        vmcb.control.intercepts_low = intercepts as u32;
        vmcb.control.intercepts_high = (intercepts >> 32) as u32;
        vmcb.control.intercept_exceptions = exception::FATAL_INTERCEPTS;
        // NPT and V_INTR_MASKING virtualize CR0/3/4 and CR8 (V_TPR).
        vmcb.control.intercept_cr_writes = 0;
        vmcb.control.iopm_base_pa = iopm_phys;
        vmcb.control.msrpm_base_pa = msrpm_phys;
        vmcb.control.vintr = 1 << 24; // Host IRQs are independent of guest IF.
        vmcb.state.pat = 0x0007_0406_0007_0406;
        vmcb.control.guest_asid = 1; // Must be non-zero
        vmcb.control.np_enable = 1; // Enable nested paging
        vmcb.control.ncr3 = vm.npt_root;

        // State-save area: real mode defaults
        vmcb.state.cs.selector = 0xF000;
        vmcb.state.cs.base = 0xFFFF_0000;
        vmcb.state.cs.limit = 0xFFFF;
        vmcb.state.cs.attrib = 0x009B;
        vmcb.state.ds = VmcbSegment {
            selector: 0,
            base: 0,
            limit: 0xFFFF,
            attrib: 0x0093,
        };
        vmcb.state.es = VmcbSegment {
            selector: 0,
            base: 0,
            limit: 0xFFFF,
            attrib: 0x0093,
        };
        vmcb.state.fs = VmcbSegment {
            selector: 0,
            base: 0,
            limit: 0xFFFF,
            attrib: 0x0093,
        };
        vmcb.state.gs = VmcbSegment {
            selector: 0,
            base: 0,
            limit: 0xFFFF,
            attrib: 0x0093,
        };
        vmcb.state.ss = VmcbSegment {
            selector: 0,
            base: 0,
            limit: 0xFFFF,
            attrib: 0x0093,
        };
        vmcb.state.tr = VmcbSegment {
            selector: 0,
            base: 0,
            limit: 0xFFFF,
            attrib: 0x008B,
        };
        vmcb.state.ldtr = VmcbSegment {
            selector: 0,
            base: 0,
            limit: 0xFFFF,
            attrib: 0x0082,
        };
        vmcb.state.gdtr = VmcbSegment {
            selector: 0,
            base: 0,
            limit: 0xFFFF,
            attrib: 0,
        };
        vmcb.state.idtr = VmcbSegment {
            selector: 0,
            base: 0,
            limit: 0xFFFF,
            attrib: 0,
        };

        vmcb.state.cr0 = 0x0000_0030; // ET + NE (real mode)
        vmcb.state.cr3 = 0;
        vmcb.state.cr4 = 0;
        // SVM's VMRUN consistency checks require EFER.SVME in the VMCB EFER
        // field. AVM keeps that bit invisible through get_sregs/RDMSR.
        vmcb.state.efer = avm_efer_to_svm(0);
        vmcb.state.rip = 0xFFF0;
        vmcb.state.rsp = 0;
        vmcb.state.rflags = 0x2;
        vmcb.state.rax = 0;
        vmcb.state.dr7 = 0x400;
        vmcb.state.dr6 = 0xFFFF_0FF0;

        vm.vcpus[idx] = Some(SvmVcpu {
            cpuid: None,
            patch_level: 0,
            mcg_status: 0,
            mtrr_default: 0,
            inactive_mtrrs: None,
            machine_check: None,
            system_time: 0,
            last_time_update: 0,
            kvm_apic_base: None,
            vmcb_phys,
            host_vmcb_phys,
            running: false,
            on_cpu: 0,
            kicked: false,
            guest_gprs: GuestGprs::default(),
            guest_fpu: GuestFpuState::default(),
            iopm_phys,
            msrpm_phys,
            paused: false,
            mp_state: VcpuMpState::Runnable,
            debug: 0,
            pass_cr: false,
            breakpoints: Default::default(),
        });
    }

    true
}

/// Run a vCPU via VMRUN. Returns exit info. With `window` it also returns as
/// soon as the guest accepts interrupts.
pub fn vcpu_run(vm_id: u32, vcpu_id: u32, window: bool) -> Option<VmExitInfo> {
    run_inner(vm_id, vcpu_id, window, None)
}

/// End the current run of a vCPU, or the next one if it does not run. The
/// caller has news for it, such as an interrupt from another vCPU.
pub fn kick(vm_id: u32, vcpu_id: u32) -> bool {
    let mut vms = VMS.lock();
    let Some(vcpu) = find_vm_mut(&mut vms, vm_id)
        .zip(vcpu_index(vcpu_id))
        .and_then(|(vm, idx)| vm.vcpus[idx].as_mut())
    else {
        return false;
    };
    vcpu.kicked = true;
    if vcpu.running {
        // Interrupts of that processor stay off from `running` to VMRUN.
        crate::arch::x86::smp::resched_cpu(vcpu.on_cpu as usize);
    }
    true
}

const V_IRQ: u64 = 1 << 8;
const V_IGN_TPR: u64 = 1 << 20;
const V_VECTOR: u64 = 0xff << 32;
const INTERCEPT_VINTR: u32 = 1 << 4;
const VMEXIT_VINTR: u64 = 0x64;

// With a userspace irqchip the VMM has already applied APIC priority.
// Leave the vector pending in hardware until IF and the STI shadow permit it.
pub(crate) fn kvm_interrupt(id: u32, cpu: u32, vector: u8) -> Option<bool> {
    let mut vms = VMS.lock();
    let vcpu = find_vm_mut(&mut vms, id)?.vcpus[vcpu_index(cpu)?].as_mut()?;
    if vcpu.running { return None; }
    let vmcb = unsafe { &mut *(super::phys_to_virt(vcpu.vmcb_phys) as *mut Vmcb) };
    if vmcb.control.vintr & V_IRQ != 0 { return Some(false); }
    vmcb.control.vintr = (vmcb.control.vintr & !V_VECTOR)
        | V_IRQ | V_IGN_TPR | ((vector as u64) << 32);
    if vcpu.mp_state == VcpuMpState::Halted {
        vcpu.mp_state = VcpuMpState::Runnable;
    }
    Some(true)
}

pub(crate) fn kvm_run_state(id: u32, cpu: u32) -> Option<(bool, bool, u64, u64)> {
    let mut vms = VMS.lock();
    let vcpu = find_vm_mut(&mut vms, id)?.vcpus[vcpu_index(cpu)?].as_mut()?;
    if vcpu.running { return None; }
    let vmcb = unsafe { &*(super::phys_to_virt(vcpu.vmcb_phys) as *const Vmcb) };
    let enabled = vmcb.state.rflags & (1 << 9) != 0;
    let ready = enabled && vmcb.control.vintr & V_IRQ == 0
        && vmcb.control.interrupt_shadow & 1 == 0
        && vmcb.control.event_inj & (1 << 31) == 0;
    Some((ready, enabled, vmcb.control.vintr & 15,
        vcpu.kvm_apic_base.unwrap_or(if cpu == 0 { 0xfee00900 } else { 0xfee00800 })))
}

pub(crate) fn kvm_run(vm_id: u32, vcpu_id: u32, window: bool, cr8: u64) -> Option<VmExitInfo> {
    run_inner(vm_id, vcpu_id, window, Some(cr8))
}

fn run_inner(vm_id: u32, vcpu_id: u32, request: bool, cr8: Option<u64>) -> Option<VmExitInfo> {
    let kvm = cr8.is_some();
    let mut attempts = 0;
    let (interrupts, mut vms) = loop {
        // Until VMRUN: an interrupt that arrives earlier ends the guest.
        let interrupts = super::InterruptsOff::new();
        let mut vms = VMS.lock();
        if find_vm_mut(&mut vms, vm_id)?.hold_until <= crate::arch::x86::pit::get_ticks64() {
            break (interrupts, vms);
        }
        drop(vms);
        drop(interrupts);
        crate::task::scheduler::contention_backoff(&mut attempts);
    };
    let vm = find_vm_mut(&mut vms, vm_id)?;
    let idx = vcpu_index(vcpu_id)?;
    let vcpu = vm.vcpus[idx].as_mut()?;

    // Refuse to enter a paused or halted vCPU.
    if vcpu.running || vcpu.paused || vcpu.mp_state == VcpuMpState::Halted {
        return None;
    }
    if core::mem::take(&mut vcpu.kicked) {
        return Some(VmExitInfo {
            reason: super::exit_reason::EXTERNAL_INTERRUPT,
            hw_reason: VMEXIT_INTR as u32,
            ..Default::default()
        });
    }

    let vmcb_phys = vcpu.vmcb_phys;

    unsafe {
        let vmcb = &mut *(super::phys_to_virt(vmcb_phys) as *mut Vmcb);

        // A dummy V_IRQ with VINTR intercepted asks hardware for the first
        // open interrupt window without delivering a spurious interrupt.
        let mut window = false;
        if let Some(cr8) = cr8 {
            vmcb.control.vintr = (vmcb.control.vintr & !15) | (cr8 & 15);
        }
        if request && vmcb.control.vintr & V_IRQ == 0 {
            window = true;
            vmcb.control.intercepts_low |= INTERCEPT_VINTR;
            vmcb.control.vintr |= V_IRQ | V_IGN_TPR;
        }
        if kvm && vcpu.system_time & 1 != 0 {
            let now = crate::arch::x86::pit::get_ticks64();
            if vcpu.last_time_update == 0 || now.wrapping_sub(vcpu.last_time_update) >= 1000 {
                pvclock::write_time(&vm.pinned, vcpu.system_time, vmcb.control.tsc_offset, vm.clock_bias);
                vcpu.last_time_update = now;
            }
        }

        // Write non-RAX GPRs into registers before VMRUN, read them back after.
        // RAX is in the VMCB state-save area.
        vmcb.state.rax = vcpu.guest_gprs.rax;
        vmcb.control.clean_bits = 0;

        let watch = vcpu.debug & guest_debug::PAGING != 0 && !core::mem::take(&mut vcpu.pass_cr);
        vmcb.control.intercept_cr_writes = if watch { cr::PAGING_INTERCEPTS } else { 0 };
        let step = vcpu.debug & guest_debug::STEP != 0;
        let own_trap = vmcb.state.rflags & guest_debug::RFLAGS_TF;
        if step {
            vmcb.state.rflags |= guest_debug::RFLAGS_TF;
        }

        // ASID 1 can have belonged to another vCPU on this physical CPU.
        vmcb.control.tlb_control = 1;
        vcpu.running = true;
        vcpu.on_cpu = crate::arch::x86::smp::current_cpu_id() as u32;
        let mut gprs = vcpu.guest_gprs;
        let mut fpu = vcpu.guest_fpu;
        let host_vmcb = vcpu.host_vmcb_phys;
        let mut places = vcpu.breakpoints.enter(vmcb);

        // Drop lock before VMRUN
        drop(vms);

        // VMRUN: RAX = physical address of VMCB
        // We save/restore non-RAX GPRs around VMRUN.
        breakpoints::with(&mut places, vmcb, || svm_vmrun(vmcb_phys, &mut gprs, host_vmcb, &mut fpu));
        drop(interrupts);

        // Re-acquire lock
        let mut vms = VMS.lock();
        let vm = find_vm_mut(&mut vms, vm_id)?;
        let cpus = vm.vcpus.iter().flatten().count() as u32;
        let vcpu = vm.vcpus[idx].as_mut()?;

        let vmcb = &mut *(super::phys_to_virt(vmcb_phys) as *mut Vmcb);

        if window {
            vmcb.control.intercepts_low &= !INTERCEPT_VINTR;
            vmcb.control.vintr &= !(V_IRQ | V_IGN_TPR);
        }
        if step {
            vmcb.state.rflags = (vmcb.state.rflags & !guest_debug::RFLAGS_TF) | own_trap;
        }
        vcpu.running = false;
        // The caller looks at the news after every exit.
        vcpu.kicked = false;
        vcpu.guest_fpu = fpu;
        vcpu.guest_gprs = gprs;
        // Save RAX back from VMCB
        vcpu.guest_gprs.rax = vmcb.state.rax;
        vcpu.guest_gprs.rsp = vmcb.state.rsp;

        let exit_code = vmcb.control.exit_code;
        let exit_info1 = vmcb.control.exit_info1;
        let exit_info2 = vmcb.control.exit_info2;
        let instr_len = svm_exit_instruction_len(exit_code, vmcb);
        if let Some(event) = interrupted_event(exit_code, vmcb.control.exit_int_info) {
            vmcb.control.event_inj = event;
        }

        if let Some(exit) = vcpu.breakpoints.leave(places, vmcb) {
            return Some(exit);
        }
        if exit_code == VMEXIT_INVALID {
            vcpu.mp_state = VcpuMpState::Halted;
            crate::serial_println!(
                "[svm] vmentry failed: invalid guest state rip={:#x} cr0={:#x} cr3={:#x} cr4={:#x} efer={:#x} cpl={} cs={:#x}/{:#x} ds={:#x}/{:#x} ss={:#x}/{:#x} tr={:#x}/{:#x} ldtr={:#x}/{:#x} gdtr={:#x}:{:#x} idtr={:#x}:{:#x}",
                vmcb.state.rip,
                vmcb.state.cr0,
                vmcb.state.cr3,
                vmcb.state.cr4,
                vmcb.state.efer,
                vmcb.state.cpl,
                vmcb.state.cs.selector,
                vmcb.state.cs.attrib,
                vmcb.state.ds.selector,
                vmcb.state.ds.attrib,
                vmcb.state.ss.selector,
                vmcb.state.ss.attrib,
                vmcb.state.tr.selector,
                vmcb.state.tr.attrib,
                vmcb.state.ldtr.selector,
                vmcb.state.ldtr.attrib,
                vmcb.state.gdtr.base,
                vmcb.state.gdtr.limit,
                vmcb.state.idtr.base,
                vmcb.state.idtr.limit,
            );
            return Some(VmExitInfo {
                reason: super::exit_reason::INVALID_GUEST_STATE,
                hw_reason: u32::MAX,
                qualification: exit_info1,
                guest_phys_addr: exit_info2,
                instruction_len: instr_len,
                ..Default::default()
            });
        }

        if vcpu.debug != 0
            && exception::is_exception_exit(exit_code)
            && guest_debug::INTERCEPTS & 1 << exception::vector(exit_code) != 0
        {
            let cause = vmcb.state.dr6;
            if step {
                // Not the guest's own step, so it must not see a trace.
                vmcb.state.dr6 &= !guest_debug::DR6_BS;
            }
            return Some(VmExitInfo {
                reason: super::exit_reason::GUEST_DEBUG,
                hw_reason: exit_code as u32,
                qualification: exit_info1,
                io_data: exception::vector(exit_code) as u64,
                io_data2: cause,
                ..Default::default()
            });
        }

        if exit_code == VMEXIT_SHUTDOWN {
            diagnostics::log_shutdown(vm.npt_root, vcpu, vmcb);
        } else if exception::is_exception_exit(exit_code) {
            crate::serial_println!(
                "[svm] exception: vector={} info1={:#x} info2={:#x} int_info={:#x} rip={:#x} cr0={:#x} cr3={:#x} cr4={:#x} efer={:#x}",
                exception::vector(exit_code),
                exit_info1,
                exit_info2,
                vmcb.control.exit_int_info,
                vmcb.state.rip,
                vmcb.state.cr0,
                vmcb.state.cr3,
                vmcb.state.cr4,
                vmcb.state.efer
            );
        }

        if kvm && exit_code == VMEXIT_WBINVD {
            if vmcb.state.cpl != 0 {
                vmcb.control.event_inj = 13 | (3 << 8) | (1 << 11) | (1 << 31);
            } else {
                // All KVM slots use coherent CPU memory. Order prior writes
                // for device emulation without flushing the host's caches.
                core::sync::atomic::fence(Ordering::SeqCst);
                vmcb.state.rip = vmcb.state.rip.wrapping_add(instr_len as u64);
                vmcb.control.interrupt_shadow &= !1;
            }
            return Some(VmExitInfo {
                reason: super::exit_reason::CACHE_EMULATED,
                hw_reason: exit_code as u32,
                instruction_len: instr_len,
                ..Default::default()
            });
        }

        // VMLOAD and VMSAVE switch this state. Keep architectural MSRs in
        // the VMCB so SWAPGS and SYSCALL see the guest's current values.
        if exit_code == VMEXIT_MSR {
            let state = &mut vmcb.state;
            let input = state.rax;
            let index = vcpu.guest_gprs.rcx as u32;
            if kvm && pvclock::is_clock(index) {
                let value =
                    (exit_info1 != 0).then(|| (vcpu.guest_gprs.rdx << 32) | (input as u32 as u64));
                if let Some(page) = value.map(|v| v & !1).filter(|&page| page != 0) {
                    if matches!(vm.pinned.page(page), super::pinned::Page::Missing(..)) {
                        // The instruction runs again once the page is there.
                        return Some(VmExitInfo {
                            reason: super::exit_reason::EPT_VIOLATION,
                            hw_reason: exit_code as u32,
                            guest_phys_addr: page,
                            ..Default::default()
                        });
                    }
                }
                if let Some(result) = pvclock::access(
                    &vm.pinned,
                    &mut vm.wall_clock,
                    &mut vcpu.system_time,
                    vmcb.control.tsc_offset,
                    vm.clock_bias,
                    index,
                    value,
                ) {
                    if exit_info1 == 0 {
                        vcpu.guest_gprs.rax = result as u32 as u64;
                        state.rax = vcpu.guest_gprs.rax;
                        vcpu.guest_gprs.rdx = result >> 32;
                    }
                    state.rip = state.rip.wrapping_add(instr_len as u64);
                    vmcb.control.interrupt_shadow &= !1;
                } else {
                    vmcb.control.event_inj = 13 | (3 << 8) | (1 << 11) | (1 << 31);
                }
                return Some(VmExitInfo {
                    reason: super::exit_reason::MSR_EMULATED,
                    hw_reason: exit_code as u32,
                    ..Default::default()
                });
            }
            let tsc = index == MSR_TSC && kvm;
            let msr = if tsc {
                Some(&mut vmcb.control.tsc_offset)
            } else if kvm && index == MSR_PATCH_LEVEL && exit_info1 == 0 {
                Some(&mut vcpu.patch_level)
            } else if kvm && index == MSR_MCG_STATUS && (exit_info1 == 0 ||
                (input as u32 & !7 == 0 && vcpu.guest_gprs.rdx as u32 == 0)) {
                Some(&mut vcpu.mcg_status)
            } else if vcpu.guest_gprs.rcx as u32 == 0x1b {
                vcpu.kvm_apic_base.as_mut()
            } else {
                guest_msr(state, vcpu.guest_gprs.rcx as u32)
            };
            if let Some(msr) = msr {
                let efer = vcpu.guest_gprs.rcx as u32 == MSR_EFER;
                if exit_info1 == 0 {
                    let val = if tsc {
                        crate::arch::x86::pit::rdtsc().wrapping_add(*msr)
                    } else if efer {
                        svm_efer_to_avm(*msr)
                    } else {
                        *msr
                    };
                    vcpu.guest_gprs.rax = val as u32 as u64;
                    state.rax = vcpu.guest_gprs.rax;
                    vcpu.guest_gprs.rdx = val >> 32;
                } else {
                    let val = (vcpu.guest_gprs.rdx << 32) | (input as u32 as u64);
                    if vcpu.guest_gprs.rcx as u32 == MSR_PAT && !valid_pat(val) {
                        // WRMSR with a reserved memory type raises #GP(0).
                        vmcb.control.event_inj = 13 | (3 << 8) | (1 << 11) | (1 << 31);
                        return Some(VmExitInfo {
                            reason: super::exit_reason::MSR_EMULATED,
                            hw_reason: exit_code as u32,
                            ..Default::default()
                        });
                    }
                    *msr = if tsc {
                        val.wrapping_sub(crate::arch::x86::pit::rdtsc())
                    } else if efer {
                        avm_efer_to_svm((val & 0x901) | (*msr & 0x400))
                    } else {
                        val
                    };
                }
                state.rip = state.rip.wrapping_add(instr_len as u64);
                vmcb.control.interrupt_shadow &= !1;
                return Some(VmExitInfo {
                    reason: super::exit_reason::MSR_EMULATED,
                    hw_reason: exit_code as u32,
                    instruction_len: instr_len,
                    ..Default::default()
                });
            }
            if kvm {
                // Unsupported guest MSRs fault at the current guest RIP.
                // Linux probes optional CPU facilities using exception tables.
                vmcb.control.event_inj = 13 | (3 << 8) | (1 << 11) | (1 << 31);
                return Some(VmExitInfo {
                    reason: super::exit_reason::MSR_EMULATED,
                    hw_reason: exit_code as u32,
                    ..Default::default()
                });
            }
        }

        // Handle CPUID internally — fill registers, advance RIP, return synthetic reason.
        if exit_code == VMEXIT_CPUID {
            let cpuid_function = vmcb.state.rax as u32;
            let cpuid_index = vcpu.guest_gprs.rcx as u32;
            handle_cpuid_exit(
                &vm.cpuid_table[..vm.cpuid_count],
                vcpu,
                vmcb_phys,
                vcpu_id,
                cpus,
            );
            vmcb.control.interrupt_shadow &= !1;
            return Some(VmExitInfo {
                reason: super::exit_reason::CPUID_EMULATED,
                hw_reason: exit_code as u32,
                instruction_len: instr_len,
                io_data: vcpu.guest_gprs.rax,
                io_data2: vcpu.guest_gprs.rcx,
                cpuid_function,
                cpuid_index,
                ..Default::default()
            });
        }

        if cr::is_cr_access_exit(exit_code)
            && cr::emulate_cr_access(exit_code, instr_len, vcpu, vmcb, vm.npt_root)
        {
            vmcb.control.interrupt_shadow &= !1;
            return Some(cr::emulated_exit(exit_code, exit_info1, instr_len));
        }
        if cr::is_cr_access_exit(exit_code) && vcpu.debug & guest_debug::PAGING != 0 {
            // CLTS, LMSW and other rare forms.
            vcpu.pass_cr = true;
            return Some(cr::emulated_exit(exit_code, exit_info1, 0));
        }

        // Map SVM exit code → portable exit_reason::* value.
        let reason = if cr::is_cr_access_exit(exit_code) {
            super::exit_reason::CR_ACCESS
        } else {
            match exit_code {
                VMEXIT_CPUID => super::exit_reason::CPUID,
                VMEXIT_VINTR if window => super::exit_reason::IRQ_WINDOW,
                VMEXIT_INTR => super::exit_reason::EXTERNAL_INTERRUPT,
                VMEXIT_HLT => super::exit_reason::HLT,
                VMEXIT_IOIO => super::exit_reason::IO_INSTRUCTION,
                VMEXIT_MSR => {
                    // exit_info1: 0=RDMSR, 1=WRMSR
                    if exit_info1 == 0 {
                        super::exit_reason::RDMSR
                    } else {
                        super::exit_reason::WRMSR
                    }
                }
                VMEXIT_SHUTDOWN => super::exit_reason::SHUTDOWN,
                VMEXIT_INVALID => super::exit_reason::INVALID_GUEST_STATE,
                VMEXIT_NPF => super::exit_reason::EPT_VIOLATION,
                VMEXIT_VMRUN | VMEXIT_VMMCALL => super::exit_reason::VMCALL,
                VMEXIT_INVD => super::exit_reason::INVD,
                VMEXIT_PAUSE => super::exit_reason::PAUSE,
                VMEXIT_INVLPG | VMEXIT_INVLPGA => super::exit_reason::INVLPG,
                VMEXIT_WBINVD => super::exit_reason::WBINVD,
                VMEXIT_XSETBV => super::exit_reason::XSETBV,
                0x7E => super::exit_reason::SMI,
                _ => exit_code as u32,
            }
        };

        let guest_phys = if exit_code == VMEXIT_NPF {
            exit_info2
        } else {
            0
        };

        let mut info = VmExitInfo {
            reason,
            hw_reason: exit_code as u32,
            qualification: exit_info1,
            guest_phys_addr: guest_phys,
            instruction_len: instr_len,
            ..Default::default()
        };

        match exit_code {
            VMEXIT_HLT => {
                vmcb.state.rip = vmcb.state.rip.wrapping_add(instr_len.max(1) as u64);
                // STI followed by HLT permits interrupts once HLT retires.
                // Otherwise a halted vCPU would never be woken by an IRQ.
                vmcb.control.interrupt_shadow &= !1;
                // Like KVM without an interrupt controller in the kernel: the
                // monitor alone knows what ends the halt, a SIPI for example.
                if !kvm {
                    vcpu.mp_state = VcpuMpState::Halted;
                }
                info.reason = super::exit_reason::HLT_EMULATED;
            }
            VMEXIT_IOIO => {
                // AMD APM Vol. 2 §15.10.2, EXITINFO1 for IOIO:
                //   bit 0   = IN(1) / OUT(0)
                //   bits 6:4 = data size (SZ8=1, SZ16=2, SZ32=4)
                //   bits 31:16 = port number
                info.io_port = (exit_info1 >> 16) as u16;
                info.is_read = (exit_info1 & 1) as u8;
                let sz_bits = (exit_info1 >> 4) & 0x7;
                info.access_size = match sz_bits {
                    1 => 1,
                    2 => 2,
                    4 => 4,
                    _ => 1,
                };
                if info.is_read == 0 {
                    info.io_data = vcpu.guest_gprs.rax;
                }
            }
            VMEXIT_NPF => {
                // AMD APM Vol. 2 §15.25.6: EXITINFO1 bit 1 = Write (W=1).
                let is_write = (exit_info1 >> 1) & 1;
                info.is_read = if is_write != 0 { 0 } else { 1 };
                info.access_size = 4;
                if is_write != 0 {
                    info.io_data = vcpu.guest_gprs.rax;
                    mark_dirty_page(&mut vm.dirty_log, &vm.memory_regions, exit_info2);
                }
            }
            VMEXIT_MSR => {
                info.msr_index = vcpu.guest_gprs.rcx as u32;
                info.is_read = if exit_info1 == 0 { 1 } else { 0 };
                if exit_info1 != 0 {
                    // WRMSR: value = EDX:EAX
                    info.io_data =
                        (vcpu.guest_gprs.rdx << 32) | (vcpu.guest_gprs.rax & 0xFFFF_FFFF);
                }
            }
            VMEXIT_VMRUN | VMEXIT_VMMCALL => {
                info.io_data = vcpu.guest_gprs.rax; // hypercall number
                info.io_data2 = vcpu.guest_gprs.rbx; // first arg
            }
            VMEXIT_XSETBV => {
                info.msr_index = vcpu.guest_gprs.rcx as u32;
                info.io_data = (vcpu.guest_gprs.rdx << 32) | (vcpu.guest_gprs.rax & 0xFFFF_FFFF);
            }
            _ => {}
        }
        if cr::is_cr_access_exit(exit_code) {
            info.cr_number = cr::cr_number(exit_code);
            info.cr_is_read = cr::cr_is_read(exit_code);
        } else if exception::is_exception_exit(exit_code) {
            info.io_data = exception::vector(exit_code) as u64;
        }

        Some(info)
    }
}

fn avm_segment_attr_to_svm(ar: u32) -> u16 {
    // AVM exposes VMX/KVM-style access-right bytes; SVM stores AVL/L/DB/G in
    // bits 8..11 instead of 12..15.
    let low = ar & 0x00ff;
    let vmx_high = (ar >> 12) & 0x0f;
    if vmx_high != 0 || (ar & 0x1_0000) != 0 {
        (low | (vmx_high << 8)) as u16
    } else {
        (ar & 0x0fff) as u16
    }
}

fn svm_segment_attr_to_avm(attr: u16) -> u32 {
    // Return the public AVM encoding so userspace sees identical sregs on VMX
    // and SVM backends.
    let attr = attr as u32;
    (attr & 0x00ff) | ((attr & 0x0f00) << 4)
}

fn avm_efer_to_svm(efer: u64) -> u64 {
    efer | EFER_SVME
}

fn svm_efer_to_avm(efer: u64) -> u64 {
    efer & !EFER_SVME
}

fn svm_exit_instruction_len(exit_code: u64, vmcb: &Vmcb) -> u32 {
    let next_rip = vmcb.control.next_rip;
    if next_rip > vmcb.state.rip {
        let len = next_rip - vmcb.state.rip;
        if len <= 15 {
            return len as u32;
        }
    }

    let fetched_len = vmcb.control.fetched_instruction_len as u32;
    if (1..=15).contains(&fetched_len) {
        return fetched_len;
    }

    match exit_code {
        VMEXIT_CPUID | VMEXIT_MSR | VMEXIT_WBINVD => 2,
        VMEXIT_HLT => 1,
        VMEXIT_XSETBV | VMEXIT_VMRUN | VMEXIT_VMMCALL => 3,
        _ => 0,
    }
}

/// An exit can cut off the delivery of an event. The processor then reports
/// the event here and forgets it, so it has to be injected again (AMD APM
/// Vol. 2, 15.7.2). A lost interrupt is never acknowledged by the guest and
/// blocks every later one. Software events repeat with their instruction.
fn interrupted_event(exit_code: u64, info: u64) -> Option<u64> {
    const VALID: u64 = 1 << 31;
    if info & VALID == 0
        || matches!(exit_code, VMEXIT_INVALID | VMEXIT_SHUTDOWN)
        || exception::is_exception_exit(exit_code)
    {
        return None;
    }
    let (vector, kind) = (info & 0xff, info >> 8 & 7);
    match kind {
        0 | 2 => Some(info),
        3 if vector != 3 && vector != 4 => Some(info),
        _ => None,
    }
}

/// VMRUN with GPR save/restore.
unsafe fn svm_vmrun(
    vmcb_phys: u64,
    gprs: *mut GuestGprs,
    host_vmcb: u64,
    guest_fpu: &mut GuestFpuState,
) {
    let mut host_fpu = GuestFpuState::default();
    core::arch::asm!(
        "pushfq",
        "cli",
        "clgi",
        // VMRUN itself does not switch FS/GS, TSS, LDTR or syscall MSRs.
        // Save these and the FP environment before loading guest state.
        // Preserve the host lazy-FPU TS bit while switching x87/SSE.
        "push rax",
        "mov rax, cr0",
        "xchg [rsp], rax",
        "clts",
        "fxsave64 [rcx]",
        "fxrstor64 [rdx]",
        "push rax",
        "mov rax, rdi",
        "vmsave",
        "pop rax",
        "vmload",

        // Save callee-saved
        "push rbx",
        "push rbp",
        "push r12",
        "push r13",
        "push r14",
        "push r15",
        "push rsi",  // save gprs pointer
        "push rdi",
        "push rcx",
        "push rdx",
        "push r8",
        "push r9",
        "push r10",
        "push r11",

        // Load guest GPRs (non-RAX; RAX is in VMCB)
        "mov rbx, [rsi + 0x08]",
        "mov rcx, [rsi + 0x10]",
        "mov rdx, [rsi + 0x18]",
        "mov rbp, [rsi + 0x30]",
        "mov r8,  [rsi + 0x40]",
        "mov r9,  [rsi + 0x48]",
        "mov r10, [rsi + 0x50]",
        "mov r11, [rsi + 0x58]",
        "mov r12, [rsi + 0x60]",
        "mov r13, [rsi + 0x68]",
        "mov r14, [rsi + 0x70]",
        "mov r15, [rsi + 0x78]",
        // Load guest rdi and rsi last
        "mov rdi, [rsi + 0x28]",
        "push rsi",              // save gprs pointer again
        "mov rsi, [rsi + 0x20]", // guest rsi

        // rax = VMCB physical address (already in rax from input)
        "sti",
        "vmrun",
        "cli",
        "vmsave",
        "mov rax, [rsp + 56]", // saved rdi = host VMCB
        "vmload",
        "cld",

        // After VMRUN: guest state saved in VMCB, host restored
        // Save guest GPRs. RSI was guest RSI, need gprs pointer from stack.
        "xchg rsi, [rsp]",  // rsi = gprs pointer, [rsp] = guest rsi

        "mov [rsi + 0x08], rbx",
        "mov [rsi + 0x10], rcx",
        "mov [rsi + 0x18], rdx",
        "pop rax",                // guest rsi
        "mov [rsi + 0x20], rax",
        "mov [rsi + 0x28], rdi",
        "mov [rsi + 0x30], rbp",
        "mov [rsi + 0x40], r8",
        "mov [rsi + 0x48], r9",
        "mov [rsi + 0x50], r10",
        "mov [rsi + 0x58], r11",
        "mov [rsi + 0x60], r12",
        "mov [rsi + 0x68], r13",
        "mov [rsi + 0x70], r14",
        "mov [rsi + 0x78], r15",

        // Restore host registers.
        "pop r11",
        "pop r10",
        "pop r9",
        "pop r8",
        "pop rdx",
        "pop rcx",
        "pop rdi",
        "pop rsi",
        "pop r15",
        "pop r14",
        "pop r13",
        "pop r12",
        "pop rbp",
        "pop rbx",
        "fxsave64 [rdx]",
        "fxrstor64 [rcx]",
        "pop rax",
        "mov cr0, rax",
        "stgi",
        "popfq",
        "cld",

        inout("rax") vmcb_phys => _,
        in("rsi") gprs,
        in("rdi") host_vmcb,
        in("rdx") guest_fpu,
        in("rcx") &mut host_fpu,
    );
}

/// Handle CPUID exit by emulating the instruction.
unsafe fn handle_cpuid_exit(
    cpuid_table: &[Option<CpuidEntry>],
    vcpu: &mut SvmVcpu,
    vmcb_phys: u64,
    id: u32,
    cpus: u32,
) {
    let vmcb = &mut *(super::phys_to_virt(vmcb_phys) as *mut Vmcb);
    let leaf = vmcb.state.rax as u32;
    let subleaf = vcpu.guest_gprs.rcx as u32;

    if let Some(table) = &vcpu.cpuid {
        let regs = &mut vcpu.guest_gprs;
        // A missing entry in a complete table must not expose host leaves.
        let matches = |item: &IndexedCpuid| item.entry.function == leaf
            && (!item.indexed || item.entry.index == subleaf);
        let result = table.iter().enumerate().find(|(_, item)| {
            matches(item) && (!item.stateful || item.next.load(Ordering::Relaxed))
        });
        let (a,b,c,d) = result.map_or((0,0,0,0), |(i, item)| {
            // Legacy cache descriptors (leaf 2) can span successive CPUIDs.
            // Rotate the read cursor in this vCPU's table without allocation.
            if item.stateful {
                if let Some(next) = table[i+1..].iter().chain(&table[..=i])
                    .find(|other| other.stateful && matches(other))
                {
                    item.next.store(false, Ordering::Relaxed);
                    next.next.store(true, Ordering::Relaxed);
                }
            }
            let e = &item.entry;
            (e.eax, e.ebx, e.ecx, e.edx)
        });
        regs.rax = a as u64;
        regs.rbx = b as u64;
        regs.rcx = c as u64;
        regs.rdx = d as u64;
        vmcb.state.rax = regs.rax;
        vmcb.state.rip += 2;
        return;
    }
    let mut found = false;
    for entry_opt in cpuid_table {
        if let Some(entry) = entry_opt {
            if entry.function == leaf && entry.index == subleaf {
                vmcb.state.rax = entry.eax as u64;
                vcpu.guest_gprs.rax = entry.eax as u64;
                vcpu.guest_gprs.rbx = entry.ebx as u64;
                vcpu.guest_gprs.rcx = entry.ecx as u64;
                vcpu.guest_gprs.rdx = entry.edx as u64;
                found = true;
                break;
            }
        }
    }

    if !found {
        let (eax, ebx, ecx, edx) = crate::arch::x86::cpuid::cpuid(leaf, subleaf);
        let (eax, ebx, ecx, edx) = cpuid::sanitize(leaf, subleaf, eax, ebx, ecx, edx);
        vmcb.state.rax = eax as u64;
        vcpu.guest_gprs.rax = eax as u64;
        vcpu.guest_gprs.rbx = ebx as u64;
        vcpu.guest_gprs.rcx = ecx as u64;
        vcpu.guest_gprs.rdx = edx as u64;
    }

    // Physical APIC IDs and topology belong to the virtual machine, even
    // when the thread driving VMRUN migrates between different host CPUs.
    let gprs = &mut vcpu.guest_gprs;
    match leaf {
        1 => {
            gprs.rbx = (gprs.rbx & 0xffff) | ((cpus as u64) << 16) | ((id as u64) << 24);
            gprs.rdx = (gprs.rdx & !(1 << 28)) | (((cpus > 1) as u64) << 28);
        }
        0xb | 0x1f => {
            let (shift, count, kind) = match subleaf {
                0 => (0, 1, 1),
                1 => (cpus.next_power_of_two().trailing_zeros(), cpus, 2),
                _ => (0, 0, 0),
            };
            gprs.rax = shift as u64;
            gprs.rbx = count as u64;
            gprs.rcx = ((kind << 8) | (subleaf & 0xff)) as u64;
            gprs.rdx = id as u64;
        }
        0x80000001 => gprs.rcx &= !(1 << 22), // topology extensions
        0x80000008 => gprs.rcx = (cpus - 1) as u64,
        0x8000001e => {
            gprs.rax = id as u64;
            gprs.rbx = id as u64;
            gprs.rcx = 0;
            gprs.rdx = 0;
        }
        _ => {}
    }
    vmcb.state.rax = gprs.rax;

    // Keep RDSEED hidden on every backend, including custom CPUID tables.
    // AVM does not expose a guest microcode manager.
    if leaf == 7 && subleaf == 0 {
        gprs.rbx &= !(1 << 18);
    }

    // Advance RIP past CPUID (2 bytes)
    vmcb.state.rip += 2;
}

// ── Internal dirty-tracking helper ───────────────────────────────────────

fn mark_dirty_page(
    dirty_log: &mut [u64; DIRTY_LOG_TOTAL_WORDS],
    regions: &[Option<MemoryRegion>; 32],
    gpa: u64,
) {
    for (slot_idx, region_opt) in regions.iter().enumerate() {
        if let Some(r) = region_opt {
            if gpa >= r.guest_phys && gpa < r.guest_phys + r.size {
                let page_offset = ((gpa - r.guest_phys) >> 12) as usize;
                let word = page_offset / 64;
                let bit = page_offset % 64;
                if word < DIRTY_LOG_WORDS_PER_SLOT {
                    let idx = slot_idx * DIRTY_LOG_WORDS_PER_SLOT + word;
                    dirty_log[idx] |= 1u64 << bit;
                }
                return;
            }
        }
    }
}

// ── Helpers ──────────────────────────────────────────────────────────────

fn vcpu_index(vcpu_id: u32) -> Option<usize> {
    let idx = vcpu_id as usize;
    if idx < MAX_VCPUS_PER_VM {
        Some(idx)
    } else {
        None
    }
}

fn find_vm(vms: &[Option<Box<SvmVm>>; MAX_VMS], vm_id: u32) -> Option<&SvmVm> {
    vms.iter().find_map(|slot| {
        slot.as_deref()
            .filter(|vm| vm.id == vm_id && vm.owner == super::current_owner())
    })
}

fn find_vm_mut(vms: &mut [Option<Box<SvmVm>>; MAX_VMS], vm_id: u32) -> Option<&mut SvmVm> {
    vms.iter_mut().find_map(|slot| {
        slot.as_deref_mut()
            .filter(|vm| vm.id == vm_id && vm.owner == super::current_owner())
    })
}
