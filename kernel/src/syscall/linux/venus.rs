//! Vulkan for 64-bit Linux programs: syscall(0x4159564e, a, b, c, instance, op, 0).
//! Android and macOS programs also fall through to the Linux dispatcher, this
//! number is not for them.
use crate::syscall::vulkan;
use crate::task::{abi::AbiPersonality, scheduler};

pub(super) fn dispatch(args: [u64; 6]) -> u64 {
    if scheduler::current_thread_abi() != AbiPersonality::LinuxX86_64 {
        return 0;
    }
    vulkan::call(args)
}
