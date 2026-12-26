//! Keeps the place of Intel programs that cannot be moved.
//!
//! Such a program lies at 4 GB. anyOS gives out memory from there on, and the
//! C library takes some before `main`. So the range is reserved before that.

const START: usize = 1 << 32;
const SIZE: usize = 1 << 32;

// First code of the process. Runs on, also if the range is not free, with the
// registers and the stack that the C library expects.
std::arch::global_asm!(
    ".globl mxe_first",
    "mxe_first:",
    "mov rbx, rdx",
    "mov eax, 9", // mmap
    "mov rdi, {start}",
    "mov rsi, {size}",
    "xor edx, edx", // no access
    "mov r10d, {flags}",
    "mov r8, -1",
    "xor r9d, r9d",
    "syscall",
    "mov [rip + {place}], rax",
    "mov rdx, rbx",
    "xor ebx, ebx",
    "jmp _start",
    start = const START,
    size = const SIZE,
    place = sym MXE_PLACE,
    flags = const libc::MAP_PRIVATE | libc::MAP_ANONYMOUS | libc::MAP_NORESERVE | libc::MAP_FIXED_NOREPLACE,
);
extern "C" {
    fn mxe_first();
}

/// What the first call returned, written before anything is relocated.
#[no_mangle]
static mut MXE_PLACE: usize = 0;

/// Gives the range back. Call once, before the program itself is loaded.
pub fn release() {
    // Also keeps the linker from dropping the code above.
    std::hint::black_box(mxe_first as *const ());
    unsafe {
        // Without the range others may have parts of it.
        if std::ptr::addr_of!(MXE_PLACE).read_volatile() == START {
            libc::munmap(START as *mut libc::c_void, SIZE);
        }
    }
}
