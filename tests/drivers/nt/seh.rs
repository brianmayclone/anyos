// SPDX-License-Identifier: MIT
//! Exceptions of a driver, with a real image (`seh.c`) and real faults of the processor:
//! the signal handler does what the kernel does in `intercept`. The image is at NT_SEH.
extern crate alloc;
#[path = "../../../drivers/nt/image.rs"]
mod image;
#[path = "../../../drivers/nt/seh.rs"]
mod seh;
#[path = "../../../drivers/nt/text.rs"]
mod text;
#[path = "../../../drivers/nt/unwind.rs"]
mod unwind;
/// Where the edge to the driver looks for them
mod drivers {
    pub mod nt {
        pub(crate) use crate::seh;
    }
}
/// The same edge as in the kernel
mod edge {
    crate::seh::entry!(probe => crate::helpers::probe);
}
mod memory {
    use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
    pub static IMAGE: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
    pub fn image_at(rip: u64) -> Option<u64> {
        let [base, bytes] = IMAGE.each_ref().map(|v| v.load(Relaxed));
        (rip.wrapping_sub(base) < bytes).then_some(base)
    }
    pub fn look(at: u64) -> Option<u64> {
        let mut value = 0u64;
        let (to, from) = ([&raw mut value as u64, 8], [at, 8]);
        let n = unsafe { crate::process_vm_readv(std::process::id() as i32, to.as_ptr(), 1, from.as_ptr(), 1, 0) };
        (n == 8).then_some(value)
    }
}
mod context {
    use super::{seh::Trap, MOVING, Relaxed};
    use std::sync::atomic::{compiler_fence, Ordering::SeqCst};
    pub fn moving_for<T>(trap: *mut Trap, _: *const u8, _: *const u8, _: usize, run: impl FnOnce() -> T) -> T {
        MOVING.store(trap as u64, Relaxed);
        compiler_fence(SeqCst);
        let result = run();
        compiler_fence(SeqCst);
        MOVING.store(0, Relaxed);
        result
    }
    pub fn unhandled(_: u32, _: u64, _: u64) -> ! {
        unsafe { crate::_exit(42) }
    }
}
use seh::Trap;
use std::sync::atomic::Ordering::Relaxed;
use unwind::Registers;
extern "C" {
    fn process_vm_readv(pid: i32, to: *const u64, n: u64, from: *const u64, m: u64, flags: u64) -> isize;
    fn _exit(code: i32) -> !;
    fn fork() -> i32;
    fn waitpid(pid: i32, status: *mut i32, options: i32) -> i32;
    fn mmap(at: u64, bytes: usize, protection: i32, flags: i32, file: i32, offset: i64) -> *mut u8;
    fn sigaction(signal: i32, new: *const Action, old: *mut Action) -> i32;
    fn sigaltstack(new: *const (*mut u8, i32, usize), old: *mut u8) -> i32;
}
#[repr(C)]
struct Action { run: usize, mask: [u64; 16], flags: i32, restorer: usize }

/// Where a helper keeps what it knows about its caller
static MOVING: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

unsafe extern "C" fn fault(signal: i32, info: *const u64, state: *mut u64) {
    // uc_flags, uc_link, uc_stack, then the registers
    let g = state.add(5);
    let at = |i: usize| *g.add(i);
    let (rip, rsp) = (at(16), at(15));
    let mut r = Registers { rip, flags: at(17), ..Registers::default() };
    r.general = [13, 14, 12, 11, 15, 10, 9, 8, 0, 1, 2, 3, 4, 5, 6, 7].map(at);
    let vector = if signal == 8 { 0 } else { 14 };
    let (code, count, info) = seh::meaning(vector, 4, *info.add(2), 0, false).expect("an exception for the driver");
    let trap = if memory::image_at(rip).is_some() {
        static mut PLACE: Trap = Trap::new(Registers::EMPTY, 0);
        let place = &raw mut PLACE;
        place.write(Trap { at: r, code, count, info });
        place
    } else {
        let trap = MOVING.swap(0, Relaxed) as *mut Trap;
        assert!(!trap.is_null(), "a fault of the test itself at {rip:#x}");
        (*trap).code = code;
        (*trap).count = count;
        (*trap).info = info;
        trap
    };
    *g.add(15) = seh::begin(rsp);
    *g.add(14) = trap as u64;
    *g.add(16) = seh::caught as *const () as u64;
}

mod helpers {
    use super::{seh, Trap};
    pub unsafe extern "win64" fn probe(at: u64, n: u64, _: u32, trap: *mut Trap) {
        if at + n > 1 << 47 {
            seh::throw(trap, seh::ACCESS_VIOLATION);
        }
    }
}

fn load() -> image::Image {
    let file = std::fs::read(std::env::var("NT_SEH").expect("NT_SEH")).unwrap();
    let size = image::size(&file).unwrap();
    let base = unsafe { mmap(0, size, 7, 0x22, -1, 0) } as u64;
    let image = image::load(&file, base, 1, |_, name| {
        Some(match name {
            "ExRaiseStatus" => seh::raise_status as *const () as u64,
            "ProbeForRead" => edge::probe as *const () as u64,
            "RtlCompareMemory" => text::compare_memory as *const () as u64,
            "strlen" => text::strlen as *const () as u64,
            "wcslen" => text::wcslen as *const () as u64,
            "strnlen" => text::strnlen as *const () as u64,
            "strcmp" => text::strcmp as *const () as u64,
            "strncmp" => text::strncmp as *const () as u64,
            "strncpy_s" => text::strncpy_s as *const () as u64,
            "strcpy_s" => text::strcpy_s as *const () as u64,
            "strcat_s" => text::strcat_s as *const () as u64,
            "memcpy_s" => text::memcpy_s as *const () as u64,
            "__C_specific_handler" => seh::handler as *const () as u64,
            _ => return None,
        })
    })
    .unwrap();
    unsafe { (base as *mut u8).copy_from_nonoverlapping(image.bytes.as_ptr(), size) };
    memory::IMAGE[1].store(size as u64, Relaxed);
    memory::IMAGE[0].store(base, Relaxed);
    image
}
/// The place of a function that the image offers
fn export(image: &image::Image, name: &str) -> u64 {
    let b = &image.bytes;
    let n = |at: usize| u32::from_le_bytes(b[at..at + 4].try_into().unwrap()) as usize;
    let table = n(n(60) + 24 + 112);
    (0..n(table + 24))
        .find(|i| b[n(n(table + 32) + i * 4)..].starts_with(&[name.as_bytes(), b"\0"].concat()))
        .map(|i| {
            let order = n(table + 36) + i * 2;
            let order = u16::from_le_bytes(b[order..order + 2].try_into().unwrap()) as usize;
            memory::IMAGE[0].load(Relaxed) + n(n(table + 28) + order * 4) as u64
        })
        .unwrap()
}

#[test]
fn a_driver_handles_its_exceptions() {
    let image = load();
    let stack = Box::leak(vec![0u8; 1 << 16].into_boxed_slice());
    unsafe {
        sigaltstack(&(stack.as_mut_ptr(), 0, stack.len()), std::ptr::null_mut());
        let action = Action { run: fault as usize, mask: [0; 16], flags: 0x0800_0004, restorer: 0 };
        for signal in [7, 8, 11] {
            assert_eq!(sigaction(signal, &action, std::ptr::null_mut()), 0);
        }
    }
    let run: unsafe extern "win64" fn(i32, u64, *const i32) -> u64 =
        unsafe { std::mem::transmute(export(&image, "run") as usize) };
    let (wrong, right) = (0x1_0000u64, 5i32);
    const ACCESS: u64 = 0xc000_0005;
    // Twice: an exception leaves nothing behind.
    for _ in 0..2 {
        for (what, expected) in [
            (0, 5),
            (1, ACCESS),
            (2, 2 << 32 | ACCESS),
            // First the filters are asked, then the cleaning begins.
            (3, 32 << 32 | ACCESS),
            (4, 3 << 32 | 88),
            (5, ACCESS),
            (6, ACCESS),
            (7, 1 << 32 | 20),
            (8, 0xc000_0094),
            (9, 0),
            (10, ACCESS),
            (11, ACCESS),
            (12, ACCESS),
            (13, ACCESS),
            (14, ACCESS),
            (15, ACCESS),
            (16, ACCESS),
            (17, ACCESS),
            (18, ACCESS),
        ] {
            assert_eq!(unsafe { run(what, wrong, &right) }, expected, "case {what}");
        }
    }
    // Without a handler the device stops, and nothing of the driver runs before.
    let alone: unsafe extern "win64" fn(u64) -> u64 =
        unsafe { std::mem::transmute(export(&image, "alone") as usize) };
    let mut status = 0;
    unsafe {
        let child = fork();
        if child == 0 {
            alone(wrong);
            _exit(1);
        }
        waitpid(child, &mut status, 0);
    }
    assert_eq!(status >> 8, 42);
}
