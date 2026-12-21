//! Translate Linux's segment records and descriptor tables. The Linux
//! control-register image does not include AVM's RIP, RSP or RFLAGS.
use super::*;
use handlers::helpers::{copy_to_user_bytes, copy_user_bytes};
use virt::svm;

const SIZE: usize = 312;

pub(super) fn access(id: u32, cpu: u32, ptr: u64, write: bool) -> u64 {
    let Some(mut s) = svm::get_sregs(id, cpu) else {
        return linux_err(EIO);
    };
    let mut b = if write {
        let Some(data) = copy_user_bytes(ptr, SIZE, SIZE) else {
            return linux_err(EFAULT);
        };
        data
    } else {
        alloc::vec![0;SIZE]
    };
    macro_rules! field {
        ($offset:expr,$field:expr,$ty:ty) => {{
            let start = $offset;
            let bytes = &mut b[start..start + core::mem::size_of::<$ty>()];
            if write {
                $field = <$ty>::from_ne_bytes(bytes.try_into().unwrap());
            } else {
                bytes.copy_from_slice(&$field.to_ne_bytes());
            }
        }};
    }
    macro_rules! seg {
        ($i:expr,$base:ident,$limit:ident,$sel:ident,$ar:ident) => {{
            let off = $i * 24;
            field!(off, s.$base, u64);
            field!(off + 8, s.$limit, u32);
            field!(off + 12, s.$sel, u16);
            let d = &mut b[off + 14..off + 23];
            if write {
                if d[0] > 15
                    || d[2] > 3
                    || d.iter()
                        .enumerate()
                        .any(|(i, &v)| i != 0 && i != 2 && v > 1)
                {
                    return linux_err(EINVAL);
                }
                if ((s.$base << 16) as i64 >> 16) as u64 != s.$base {
                    return linux_err(EINVAL);
                }
                s.$ar = if d[8] != 0 {
                    0
                } else {
                    u32::from(d[0])
                        | (u32::from(d[1]) << 7)
                        | (u32::from(d[2]) << 5)
                        | (u32::from(d[3]) << 14)
                        | (u32::from(d[4]) << 4)
                        | (u32::from(d[5]) << 13)
                        | (u32::from(d[6]) << 15)
                        | (u32::from(d[7]) << 12)
                };
            } else {
                let v = s.$ar;
                let bit = |n: u32| ((v >> n) & 1) as u8;
                d.copy_from_slice(&[
                    (v & 15) as u8,
                    bit(7),
                    ((v >> 5) & 3) as u8,
                    bit(14),
                    bit(4),
                    bit(13),
                    bit(15),
                    bit(12),
                    1 - bit(7),
                ]);
            }
        }};
    }
    seg!(0, cs_base, cs_limit, cs_selector, cs_ar);
    seg!(1, ds_base, ds_limit, ds_selector, ds_ar);
    seg!(2, es_base, es_limit, es_selector, es_ar);
    seg!(3, fs_base, fs_limit, fs_selector, fs_ar);
    seg!(4, gs_base, gs_limit, gs_selector, gs_ar);
    seg!(5, ss_base, ss_limit, ss_selector, ss_ar);
    seg!(6, tr_base, tr_limit, tr_selector, tr_ar);
    seg!(7, ldtr_base, ldtr_limit, ldtr_selector, ldtr_ar);
    let Some((mut cr2, mut apic)) = svm::kvm_control(id, cpu, None) else {
        return linux_err(EIO);
    };
    let mut cr8 = u64::from(s.cr8);
    let mut gdt_limit = s.gdtr_limit as u16;
    let mut idt_limit = s.idtr_limit as u16;
    field!(192, s.gdtr_base, u64);
    field!(200, gdt_limit, u16);
    field!(208, s.idtr_base, u64);
    field!(216, idt_limit, u16);
    field!(224, s.cr0, u64);
    field!(232, cr2, u64);
    field!(240, s.cr3, u64);
    field!(248, s.cr4, u64);
    field!(256, cr8, u64);
    field!(264, s.efer, u64);
    field!(272, apic, u64);
    if write {
        if cr8 > 15
            || s.efer & !0xd01 != 0
            || s.cr0 >> 32 != 0
            || s.cr4 >> 32 != 0
            || s.cr3 >> 52 != 0
        {
            return linux_err(EINVAL);
        }
        // Never discard pending interrupt state that we cannot yet restore.
        if b[280..].iter().any(|&v| v != 0) {
            return linux_err(EOPNOTSUPP);
        }
        s.gdtr_limit = u32::from(gdt_limit);
        s.idtr_limit = u32::from(idt_limit);
        if !svm::set_sregs(id, cpu, &s)
            || svm::kvm_control(id, cpu, Some((cr2, cr8, apic))).is_none()
        {
            return linux_err(EIO);
        }
    } else if !copy_to_user_bytes(ptr, &b, SIZE) {
        return linux_err(EFAULT);
    }
    0
}
