// SPDX-License-Identifier: MIT
//! Saving and restoring wide registers for Windows drivers, on the processor of the host
//! Needs -O: without it the host's own code around the call keeps these registers itself and
//! puts the old ones back. The kernel is built without them.
use std::arch::asm;
mod arch {
    pub mod hal {
        pub fn has_xsave() -> bool {
            std::is_x86_feature_detected!("avx")
        }
    }
    pub mod x86 {
        pub mod cpuid {
            pub fn user_xstate_mask() -> u32 {
                7
            }
        }
    }
}
mod task {
    pub mod thread {
        pub const FPU_STATE_SIZE: usize = 2688;
    }
}
mod memory {
    use std::cell::Cell;
    thread_local!(pub static BLOCKS: Cell<i32> = const { Cell::new(0) });
    pub fn allocate(bytes: usize) -> *mut u8 {
        BLOCKS.set(BLOCKS.get() + 1);
        // At a place that fits nothing larger than 16
        unsafe { vec![0u128; bytes / 16 + 6].leak().as_mut_ptr().cast::<u8>().add(16) }
    }
    pub unsafe fn free(_: *mut u8) {
        BLOCKS.set(BLOCKS.get() - 1);
    }
}
mod storport {
    pub unsafe fn field<T: Copy>(base: *const u8, at: usize) -> T {
        base.add(at).cast::<T>().read_unaligned()
    }
    pub unsafe fn set<T>(base: *mut u8, at: usize, value: T) {
        base.add(at).cast::<T>().write_unaligned(value)
    }
}
#[path = "../../../drivers/nt/registers.rs"]
mod registers;

fn save(parts: u64, place: &mut [u64; 7]) -> u32 {
    let f: unsafe extern "win64" fn(u64, *mut u8) -> u32 =
        unsafe { std::mem::transmute(registers::find("KeSaveExtendedProcessorState").unwrap()) };
    unsafe { f(parts, place.as_mut_ptr().cast()) }
}

#[test]
fn registers_come_back() {
    if !arch::hal::has_xsave() {
        return;
    }
    let (save, restore) = (registers::find("KeSaveExtendedProcessorState").unwrap(), registers::find("KeRestoreExtendedProcessorState").unwrap());
    let (right, wrong, mut seen) = ([0x1122_3344_5566_7788u64, 2, 3, 4], [9u64; 4], [0u64; 4]);
    let mut place = [0x5au64; 7];
    let status: u32;
    // One register that calls keep leads to everything else.
    let all = [save, restore, &right as *const _ as u64, &wrong as *const _ as u64, &mut place as *mut _ as u64, &mut seen as *mut _ as u64];
    unsafe {
        asm!(
            "mov r13, rsp", "and rsp, -16", "sub rsp, 32",
            "mov rax, [r12 + 16]", "vmovdqu ymm7, [rax]",
            "mov ecx, 7", "mov rdx, [r12 + 32]", "call [r12]", "mov r14d, eax",
            "mov rax, [r12 + 24]", "vmovdqu ymm7, [rax]",
            "mov rcx, [r12 + 32]", "call [r12 + 8]",
            "mov rsp, r13",
            "mov rax, [r12 + 40]", "vmovdqu [rax], ymm7", "vzeroupper",
            in("r12") &all, out("r13") _, out("r14") status, clobber_abi("win64"), clobber_abi("sysv64"),
        );
    }
    assert_eq!((status, seen), (0, right));
    assert_eq!((place[3], memory::BLOCKS.get()), (0, 0));
}

#[test]
fn unknown_parts_are_refused() {
    let mut place = [0x5au64; 7];
    assert_eq!(save(1 << 9, &mut place), 0xc000_00bb);
    assert_eq!(save(1 << 40, &mut place), 0xc000_00bb);
    assert_eq!((place[3], memory::BLOCKS.get()), (0, 0));
}

#[test]
fn only_this_code_may_trap() {
    let sqrt = registers::find("sqrt").unwrap();
    assert!(registers::uses(sqrt) && registers::uses(sqrt + 4));
    assert!(!registers::uses(sqrt - 1) && !registers::uses(save as *const () as u64));
    let f: extern "win64" fn(f64) -> f64 = unsafe { std::mem::transmute(sqrt) };
    assert_eq!(f(2.25), 1.5);
}
