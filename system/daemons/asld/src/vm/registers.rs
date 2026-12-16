//! Register results for emulated x86 reads.
use crate::errors::AsldError;
use libavm::AvmRegs;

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

pub(super) fn complete_port_read(
    regs: &mut AvmRegs,
    width: u8,
    value: u32,
) -> Result<(), AsldError> {
    if !matches!(width, 1 | 2 | 4) {
        return Err(AsldError::BackendUnavailable("invalid IN operand size"));
    }
    regs.rax = merge_register_value(regs.rax, width, value as u64);
    Ok(())
}

pub(super) fn complete_msr_read(regs: &mut AvmRegs, value: u64) {
    regs.rax = value as u32 as u64;
    regs.rdx = value >> 32;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn port_reads_only_preserve_high_bits_for_al_and_ax() {
        let mut regs = AvmRegs {
            rax: 0x1234_5678_89ab_cdef,
            ..Default::default()
        };
        complete_port_read(&mut regs, 1, 0xffff_5432).unwrap();
        assert_eq!(regs.rax, 0x1234_5678_89ab_cd32);
        complete_port_read(&mut regs, 2, 0xffff_7654).unwrap();
        assert_eq!(regs.rax, 0x1234_5678_89ab_7654);
        complete_port_read(&mut regs, 4, 0xdead_beef).unwrap();
        assert_eq!(regs.rax, 0xdead_beef);
        assert!(complete_port_read(&mut regs, 8, 0).is_err());
        assert_eq!(regs.rax, 0xdead_beef);
    }

    #[test]
    fn rdmsr_zero_extends_both_halves() {
        let mut regs = AvmRegs {
            rax: u64::MAX,
            rdx: u64::MAX,
            ..Default::default()
        };
        complete_msr_read(&mut regs, 0x89ab_cdef_8040_0201);
        assert_eq!((regs.rdx, regs.rax), (0x89ab_cdef, 0x8040_0201));
    }
}
