//! x86 I/O port access primitives.
//!
//! Thin wrappers around the `in` and `out` instructions for byte, word,
//! and doubleword transfers, plus an I/O wait helper.
//!
//! None of them says `nomem`: a device may read or write memory because of the
//! access, so the compiler must not move memory accesses across it. The same
//! holds for `sti`, `cli` and `popfq`, which begin and end critical sections.

use core::arch::asm;

/// Write a byte to an I/O port.
#[inline]
pub unsafe fn outb(port: u16, value: u8) {
    asm!("out dx, al", in("dx") port, in("al") value, options(nostack, preserves_flags));
}

/// Read a byte from an I/O port.
#[inline]
pub unsafe fn inb(port: u16) -> u8 {
    let value: u8;
    asm!("in al, dx", out("al") value, in("dx") port, options(nostack, preserves_flags));
    value
}

/// Write a 16-bit word to an I/O port.
#[inline]
pub unsafe fn outw(port: u16, value: u16) {
    asm!("out dx, ax", in("dx") port, in("ax") value, options(nostack, preserves_flags));
}

/// Read a 16-bit word from an I/O port.
#[inline]
pub unsafe fn inw(port: u16) -> u16 {
    let value: u16;
    asm!("in ax, dx", out("ax") value, in("dx") port, options(nostack, preserves_flags));
    value
}

/// Write a 32-bit doubleword to an I/O port.
#[inline]
pub unsafe fn outl(port: u16, value: u32) {
    asm!("out dx, eax", in("dx") port, in("eax") value, options(nostack, preserves_flags));
}

/// Read a 32-bit doubleword from an I/O port.
#[inline]
pub unsafe fn inl(port: u16) -> u32 {
    let value: u32;
    asm!("in eax, dx", out("eax") value, in("dx") port, options(nostack, preserves_flags));
    value
}

/// Short I/O delay (read from unused port)
#[inline]
pub unsafe fn io_wait() {
    outb(0x80, 0);
}
