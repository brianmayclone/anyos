#[cfg(not(target_os = "linux"))]
use crate::errors::VmError;
#[cfg(not(target_os = "linux"))]
use super::{memory::read_guest_bytes, VmExitInfo, VmInstance};

#[cfg_attr(target_os = "linux", allow(dead_code))]
mod alu;

const MAX_INSTRUCTION_BYTES: usize = 15;

use libavm::AvmRegs as RegisterImage;
include!("../../../../libs/libavm/src/x86_mmio.rs");

fn decode_mmio_access(bytes: &[u8], regs: &RegisterImage, efer: u64) -> Option<MmioAccess> {
    decode_mov(bytes, regs, efer & (1 << 10) != 0, false)
}

/// One instruction that touched a device, and what it needs from it.
#[cfg(not(target_os = "linux"))]
enum Access {
    Move(MmioAccess),
    Compute(alu::Alu),
}

#[cfg(not(target_os = "linux"))]
fn decode(bytes: &[u8], regs: &RegisterImage, efer: u64) -> Option<Access> {
    decode_mmio_access(bytes, regs, efer)
        .map(Access::Move)
        .or_else(|| alu::decode(bytes, regs, efer & (1 << 10) != 0).map(Access::Compute))
}

/// Carry out the instruction that caused `exit` and step over it. `device`
/// performs one read, and returns its value, or one write.
#[cfg(not(target_os = "linux"))]
pub(super) fn handle_mmio_exit(
    instance: &mut VmInstance,
    vcpu: &libavm::AvmVcpu,
    exit: &VmExitInfo,
    mut device: impl FnMut(&mut VmInstance, &VmExitInfo) -> Result<Option<u32>, VmError>,
) -> Result<(), VmError> {
    let mut regs = vcpu
        .regs()
        .map_err(|_| VmError::BackendUnavailable("avm get_regs failed"))?;
    let mut sregs = vcpu
        .sregs()
        .map_err(|_| VmError::BackendUnavailable("avm get_sregs failed"))?;

    // Translate once for the common case. Do not fetch a speculative
    // second page if a short instruction ends just before a page boundary.
    let mut instruction = [0u8; MAX_INSTRUCTION_BYTES];
    let start = sregs.cs_base.wrapping_add(sregs.rip);
    let len = (4096 - (start as usize & 4095)).min(instruction.len());
    read_guest_bytes(instance, vcpu, start, &mut instruction[..len])?;
    let mut access = decode(&instruction[..len], &regs, sregs.efer);
    if access.is_none() && len < MAX_INSTRUCTION_BYTES {
        read_guest_bytes(
            instance,
            vcpu,
            start.wrapping_add(len as u64),
            &mut instruction[len..],
        )?;
        access = decode(&instruction, &regs, sregs.efer);
    }
    let Some(access) = access else {
        anyos_std::println!(
            "\nAVM: device access at {:#x} from {:#x} with {:02x?}",
            exit.guest_phys_addr,
            start,
            instruction
        );
        return Err(VmError::BackendUnavailable("unsupported MMIO instruction"));
    };

    let request = |store: Option<u64>, width, instruction_len| VmExitInfo {
        is_read: store.is_none() as u8,
        io_data: store.unwrap_or(0),
        access_size: width,
        instruction_len,
        ..*exit
    };
    let length = match access {
        Access::Move(MmioAccess::Read {
            dest,
            width,
            result_width,
            instruction_len,
        }) => {
            let value = device(instance, &request(None, width, instruction_len))?.unwrap_or(0);
            let value = match width {
                1 => value & 0xff,
                2 => value & 0xffff,
                _ => value,
            };
            write_register(&mut regs, dest, result_width, value as u64);
            instruction_len
        }
        Access::Move(MmioAccess::Write {
            value,
            width,
            instruction_len,
        }) => {
            device(instance, &request(Some(value), width, instruction_len))?;
            instruction_len
        }
        Access::Compute(alu) => {
            let (width, length) = (alu.width, alu.instruction_len);
            let value = device(instance, &request(None, width, length))?.unwrap_or(0);
            let result = alu.apply(value as u64, &mut regs, sregs.rflags);
            if let Some(value) = result.store {
                device(instance, &request(Some(value), width, length))?;
            }
            sregs.rflags = result.rflags;
            length
        }
    };
    vcpu.set_regs(&regs)
        .map_err(|_| VmError::BackendUnavailable("avm set_regs failed"))?;
    sregs.rip = sregs.rip.wrapping_add(length as u64);
    vcpu.set_sregs(&sregs)
        .map_err(|_| VmError::BackendUnavailable("avm set_sregs failed"))
}

#[cfg(test)]
mod tests {
    use super::{decode_mmio_access, write_register, MmioAccess, Register};

    const EFER_LMA: u64 = 1 << 10;

    fn regs() -> libavm::AvmRegs {
        libavm::AvmRegs {
            rax: 0x1111_2222_3333_4444,
            rbx: 0x5555_6666_7777_8888,
            rcx: 0x9999_aaaa_bbbb_cccc,
            rdx: 0xdddd_eeee_ffff_0000,
            r8: 0x0123_4567_89ab_cdef,
            ..Default::default()
        }
    }

    #[test]
    fn firmware_moffs_and_long_mode_immediate_widths() {
        assert_eq!(
            super::decode_mov(&[0xa1, 0x00, 0x20], &regs(), false, true),
            Some(MmioAccess::Read {
                dest: Register::Gpr(0),
                width: 2,
                result_width: 2,
                instruction_len: 3
            })
        );
        assert_eq!(
            super::decode_mov(
                &[0x48, 0xc7, 0, 0xff, 0xff, 0xff, 0xff],
                &regs(),
                true,
                false
            ),
            Some(MmioAccess::Write {
                value: u64::MAX,
                width: 8,
                instruction_len: 7
            })
        );
        assert!(super::decode_mov(&[0xf0, 0x89, 0], &regs(), false, false).is_none());
    }

    #[test]
    fn decodes_mov_mmio_from_extended_register() {
        let access = decode_mmio_access(&[0x44, 0x89, 0x03], &regs(), EFER_LMA).unwrap();
        assert_eq!(
            access,
            MmioAccess::Write {
                value: 0x89ab_cdef,
                width: 4,
                instruction_len: 3,
            }
        );
    }

    #[test]
    fn decodes_mov_mmio_to_register() {
        let access = decode_mmio_access(&[0x8b, 0x4b, 0x10], &regs(), EFER_LMA).unwrap();
        assert_eq!(
            access,
            MmioAccess::Read {
                dest: Register::Gpr(1),
                result_width: 4,
                width: 4,
                instruction_len: 3,
            }
        );
    }

    #[test]
    fn decodes_rex_w_64bit_mmio_width() {
        let access = decode_mmio_access(&[0x48, 0x89, 0x18], &regs(), EFER_LMA).unwrap();
        assert_eq!(
            access,
            MmioAccess::Write {
                value: 0x5555_6666_7777_8888,
                width: 8,
                instruction_len: 3,
            }
        );
    }

    #[test]
    fn decodes_immediate_mmio_write() {
        let access = decode_mmio_access(
            &[0xc7, 0x43, 0x10, 0xef, 0xbe, 0xad, 0xde],
            &regs(),
            EFER_LMA,
        )
        .unwrap();
        assert_eq!(
            access,
            MmioAccess::Write {
                value: 0xdead_beef,
                width: 4,
                instruction_len: 7,
            }
        );
    }

    #[test]
    fn movzx_uses_register_size_independent_of_mmio_width() {
        assert_eq!(
            decode_mmio_access(&[0x44, 0x0f, 0xb6, 0x01], &regs(), EFER_LMA),
            Some(MmioAccess::Read {
                dest: Register::Gpr(8),
                width: 1,
                result_width: 4,
                instruction_len: 4
            })
        );
        assert!(decode_mmio_access(&[0x67, 0xa0, 1, 2], &regs(), EFER_LMA).is_none());
    }
    #[test]
    fn register_write_zero_extends_32bit_values() {
        let mut regs = regs();
        write_register(&mut regs, Register::Gpr(0), 4, 0xfeed_beef);
        assert_eq!(regs.rax, 0xfeed_beef);
    }

    #[test]
    fn register_write_preserves_upper_bits_for_16bit_values() {
        let mut regs = regs();
        write_register(&mut regs, Register::Gpr(3), 2, 0xbeef);
        assert_eq!(regs.rbx, 0x5555_6666_7777_beef);
    }
}
