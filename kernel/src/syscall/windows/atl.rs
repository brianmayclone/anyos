//! PE32 compatibility for the original ATL window procedure binding.
//! Older ATL directly calls the binding immediately after SetWindowLong.
//! Interpret only the fixed HWND-to-object binding. Keep all pages NX as
//! mapped and leave instruction fetches to the user's existing image code.
#[cfg(not(test))]
use crate::memory::virtual_mem as vm;

#[cfg(not(test))]
pub(crate) fn window_callback(pc: u64, sp: u64) -> Option<u64> {
    if crate::task::scheduler::current_thread_abi() != crate::task::abi::AbiPersonality::WindowsI386
        || !(0x10000..=0xffff_fff0).contains(&pc)
        || !(0x10000..=0xffff_ffec).contains(&sp)
        || (pc | sp) & 3 != 0
    {
        return None;
    }
    vm::resolve_user_callback32(pc, sp, decode)
}

fn decode(pc: u32, [kind, object, lo, hi]: [u32; 4]) -> Option<(u32, u32)> {
    if kind != 0x0424_44c7 || object < 0x10000 || lo & 255 != 0xe9 {
        return None;
    }
    let offset = (lo >> 8) | (hi << 24);
    let target = pc.wrapping_add(13).wrapping_add(offset);
    (target >= 0x10000).then_some((target, object))
}

#[cfg(test)]
mod tests {
    use super::decode;

    #[test]
    fn exact_binding_only() {
        let binding = [0x0424_44c7, 0x210000, 0xfff3e9, 0x12345600];
        assert_eq!(decode(0x100000, binding), Some((0x110000, 0x210000)));
        for i in 0..3 {
            let mut bad = binding;
            bad[i] = 0;
            assert_eq!(decode(0x100000, bad), None);
        }
    }

    #[test]
    fn backwards_relative_address_and_null_target() {
        let binding = [0x0424_44c7, 0x210000, 0xffff_f3e9, 0xff];
        assert_eq!(decode(0x100000, binding), Some((0x100000, 0x210000)));
        assert_eq!(decode(0, binding), None);
    }
}
