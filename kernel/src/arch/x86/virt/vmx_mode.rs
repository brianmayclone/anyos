//! VM-entry mode state after software changes to CR0 or EFER.

pub(super) fn guest_cr4(value: u64) -> (u64, u64) {
    const VMXE: u64 = 1 << 13;
    (value | VMXE, 0)
}

pub(super) fn guest_mode(cr0: u64, efer: u64, entry: u64) -> (u64, u64) {
    const PG: u64 = 1 << 31;
    const LME: u64 = 1 << 8;
    const LMA: u64 = 1 << 10;
    const IA32E_GUEST: u64 = 1 << 9;
    if cr0 & PG != 0 && efer & LME != 0 {
        (efer | LMA, entry | IA32E_GUEST)
    } else {
        (efer & !LMA, entry & !IA32E_GUEST)
    }
}
