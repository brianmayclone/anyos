//! Win64 performance counter and system time exports.

use alloc::vec::Vec;

pub(super) fn qpc_stub() -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&[0x4C, 0x8B, 0xD1]); // mov r10, rcx
    out.extend_from_slice(&[0x31, 0xD2]); // xor edx, edx
    out.push(0xB8);
    out.extend_from_slice(&8u32.to_le_bytes());
    out.extend_from_slice(&[0x0F, 0x05]); // syscall
    out.extend_from_slice(&[0x85, 0xC0]); // test eax, eax
    out.extend_from_slice(&[0x0F, 0x94, 0xC0]); // sete al
    out.extend_from_slice(&[0x0F, 0xB6, 0xC0, 0xC3]); // movzx eax, al; ret
    out
}

pub(super) fn qpf_stub() -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&[0x48, 0xB8]);
    out.extend_from_slice(&10_000_000u64.to_le_bytes());
    out.extend_from_slice(&[0x48, 0x89, 0x01]); // mov [rcx], rax
    out.extend_from_slice(&[0xB8, 0x01, 0x00, 0x00, 0x00, 0xC3]);
    out
}

pub(super) fn system_time_stub() -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&[0x4C, 0x8B, 0xD1]);
    out.push(0xB8);
    out.extend_from_slice(&7u32.to_le_bytes());
    out.extend_from_slice(&[0x0F, 0x05, 0xC3]);
    out
}
