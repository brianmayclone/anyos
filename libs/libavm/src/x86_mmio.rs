// Shared by the native AVM monitor and the LXE KVM run loop. Import the
// caller's register image as RegisterImage before including this file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Register {
    Gpr(u8),
    High8(u8),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum MmioAccess {
    Read {
        dest: Register,
        width: u8,
        result_width: u8,
        instruction_len: u32,
    },
    Write {
        value: u64,
        width: u8,
        instruction_len: u32,
    },
}

// In 64-bit mode a write to EAX clears the upper half of RAX. Only AL and
// AX preserve the remaining bits. This applies to both MMIO and port I/O.
pub(super) fn merge_register_value(original: u64, width: u8, value: u64) -> u64 {
    match width {
        1 => (original & !0xff) | (value & 0xff),
        2 => (original & !0xffff) | (value & 0xffff),
        4 => value & 0xffff_ffff,
        _ => value,
    }
}

fn decode_mov(
    bytes: &[u8],
    regs: &RegisterImage,
    long_mode: bool,
    default16: bool,
) -> Option<MmioAccess> {
    let bytes = &bytes[..bytes.len().min(15)];
    let mut index = 0usize;
    let mut operand16 = default16;
    let mut address16 = default16;
    let mut rex = 0u8;

    while index < bytes.len() {
        let byte = bytes[index];
        match byte {
            0x66 => operand16 = !default16,
            0x67 => address16 = !default16,
            0x26 | 0x2e | 0x36 | 0x3e | 0x64 | 0x65 => {}
            0x40..=0x4f if long_mode => rex = byte,
            _ => break,
        }
        index += 1;
    }

    let opcode = *bytes.get(index)?;
    index += 1;

    match opcode {
        0x0f => {
            let width = match *bytes.get(index)? {
                0xb6 => 1,
                0xb7 => 2,
                _ => return None,
            };
            index += 1;
            let modrm = *bytes.get(index)?;
            let instruction_len = modrm_memory_len(bytes, index, address16 && !long_mode)? as u32;
            Some(MmioAccess::Read {
                dest: decode_reg((modrm >> 3) & 7, rex, false),
                width,
                result_width: operand_width(operand16, rex, long_mode),
                instruction_len,
            })
        }
        0x88 | 0x89 | 0x8a | 0x8b => {
            let modrm = *bytes.get(index)?;
            let memory_len = modrm_memory_len(bytes, index, address16 && !long_mode)?;
            let reg = decode_reg((modrm >> 3) & 0x7, rex, opcode == 0x88 || opcode == 0x8a);
            let width = if opcode == 0x88 || opcode == 0x8a {
                1
            } else {
                operand_width(operand16, rex, long_mode)
            };
            let instruction_len = memory_len as u32;

            if opcode == 0x8a || opcode == 0x8b {
                Some(MmioAccess::Read {
                    dest: reg,
                    result_width: width,
                    width,
                    instruction_len,
                })
            } else {
                Some(MmioAccess::Write {
                    value: read_register(regs, reg, width),
                    width,
                    instruction_len,
                })
            }
        }
        0xc6 | 0xc7 => {
            let modrm = *bytes.get(index)?;
            if ((modrm >> 3) & 0x7) != 0 {
                return None;
            }
            let memory_len = modrm_memory_len(bytes, index, address16 && !long_mode)?;
            let width = if opcode == 0xc6 {
                1
            } else {
                operand_width(operand16, rex, long_mode)
            };
            let imm_len = if opcode == 0xc6 {
                1
            } else if width == 2 {
                2
            } else {
                4
            };
            let immediate_offset = memory_len;
            let end = immediate_offset.checked_add(imm_len)?;
            let immediate = read_immediate(bytes.get(immediate_offset..end)?, imm_len);
            Some(MmioAccess::Write {
                value: if width == 8 {
                    immediate as i32 as i64 as u64
                } else {
                    immediate
                },
                width,
                instruction_len: end as u32,
            })
        }
        0xa0 | 0xa1 | 0xa2 | 0xa3 => {
            let width = if opcode == 0xa0 || opcode == 0xa2 {
                1
            } else {
                operand_width(operand16, rex, long_mode)
            };
            let address_len = if address16 {
                if long_mode {
                    4
                } else {
                    2
                }
            } else if long_mode {
                8
            } else {
                4
            };
            let instruction_len = checked_len(bytes, index, address_len)? as u32;
            if opcode == 0xa0 || opcode == 0xa1 {
                Some(MmioAccess::Read {
                    dest: Register::Gpr(0),
                    result_width: width,
                    width,
                    instruction_len,
                })
            } else {
                Some(MmioAccess::Write {
                    value: read_register(regs, Register::Gpr(0), width),
                    width,
                    instruction_len,
                })
            }
        }
        _ => None,
    }
}

fn modrm_memory_len(bytes: &[u8], modrm_index: usize, address16: bool) -> Option<usize> {
    let modrm = *bytes.get(modrm_index)?;
    let mode = modrm >> 6;
    if mode == 0b11 {
        return None;
    }

    if address16 {
        let rm = modrm & 0x7;
        let disp = match (mode, rm) {
            (0, 6) => 2,
            (0, _) => 0,
            (1, _) => 1,
            (2, _) => 2,
            _ => return None,
        };
        return checked_len(bytes, modrm_index + 1, disp);
    }

    let rm = modrm & 0x7;
    let mut index = modrm_index + 1;
    let mut base = rm;
    if rm == 4 {
        let sib = *bytes.get(index)?;
        index += 1;
        base = sib & 0x7;
    }

    let disp = match (mode, base) {
        (0, 5) => 4,
        (0, _) => 0,
        (1, _) => 1,
        (2, _) => 4,
        _ => return None,
    };
    checked_len(bytes, index, disp)
}

fn checked_len(bytes: &[u8], offset: usize, tail: usize) -> Option<usize> {
    let end = offset.checked_add(tail)?;
    if end <= bytes.len() {
        Some(end)
    } else {
        None
    }
}

fn operand_width(operand16: bool, rex: u8, long_mode: bool) -> u8 {
    if long_mode && (rex & 0x08) != 0 {
        8
    } else if operand16 {
        2
    } else {
        4
    }
}

fn decode_reg(encoded: u8, rex: u8, byte_operand: bool) -> Register {
    let extended = encoded | (((rex >> 2) & 1) << 3);
    if byte_operand && rex == 0 && (4..=7).contains(&encoded) {
        Register::High8(encoded - 4)
    } else {
        Register::Gpr(extended)
    }
}

fn read_register(regs: &RegisterImage, reg: Register, width: u8) -> u64 {
    let value = match reg {
        Register::Gpr(0) => regs.rax,
        Register::Gpr(1) => regs.rcx,
        Register::Gpr(2) => regs.rdx,
        Register::Gpr(3) => regs.rbx,
        Register::Gpr(4) => regs.rsp,
        Register::Gpr(5) => regs.rbp,
        Register::Gpr(6) => regs.rsi,
        Register::Gpr(7) => regs.rdi,
        Register::Gpr(8) => regs.r8,
        Register::Gpr(9) => regs.r9,
        Register::Gpr(10) => regs.r10,
        Register::Gpr(11) => regs.r11,
        Register::Gpr(12) => regs.r12,
        Register::Gpr(13) => regs.r13,
        Register::Gpr(14) => regs.r14,
        Register::Gpr(15) => regs.r15,
        Register::Gpr(_) => 0,
        Register::High8(0) => (regs.rax >> 8) & 0xff,
        Register::High8(1) => (regs.rcx >> 8) & 0xff,
        Register::High8(2) => (regs.rdx >> 8) & 0xff,
        Register::High8(3) => (regs.rbx >> 8) & 0xff,
        Register::High8(_) => 0,
    };
    match width {
        1 => value & 0xff,
        2 => value & 0xffff,
        4 => value & 0xffff_ffff,
        _ => value,
    }
}

fn write_register(regs: &mut RegisterImage, reg: Register, width: u8, value: u64) {
    match reg {
        Register::Gpr(index) => {
            let slot = match index {
                0 => &mut regs.rax,
                1 => &mut regs.rcx,
                2 => &mut regs.rdx,
                3 => &mut regs.rbx,
                4 => &mut regs.rsp,
                5 => &mut regs.rbp,
                6 => &mut regs.rsi,
                7 => &mut regs.rdi,
                8 => &mut regs.r8,
                9 => &mut regs.r9,
                10 => &mut regs.r10,
                11 => &mut regs.r11,
                12 => &mut regs.r12,
                13 => &mut regs.r13,
                14 => &mut regs.r14,
                15 => &mut regs.r15,
                _ => return,
            };
            *slot = merge_register_value(*slot, width, value);
        }
        Register::High8(index) => {
            let slot = match index {
                0 => &mut regs.rax,
                1 => &mut regs.rcx,
                2 => &mut regs.rdx,
                3 => &mut regs.rbx,
                _ => return,
            };
            *slot = (*slot & !0xff00) | ((value & 0xff) << 8);
        }
    }
}

fn read_immediate(bytes: &[u8], len: usize) -> u64 {
    let mut value = 0u64;
    for (index, byte) in bytes.iter().take(len).enumerate() {
        value |= (*byte as u64) << (index * 8);
    }
    value
}
