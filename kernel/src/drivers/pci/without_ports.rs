//! Configuration space as an empty bus shows it. ARM64 reaches it through
//! memory (ECAM), which the kernel does not know yet.

pub unsafe fn inb(_port: u16) -> u8 {
    !0
}
pub unsafe fn inw(_port: u16) -> u16 {
    !0
}
pub unsafe fn inl(_port: u16) -> u32 {
    !0
}
pub unsafe fn outb(_port: u16, _value: u8) {}
pub unsafe fn outw(_port: u16, _value: u16) {}
pub unsafe fn outl(_port: u16, _value: u32) {}
