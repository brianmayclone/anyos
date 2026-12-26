//! Vulkan for Linux programs: syscall(0x4159564e, a, b, c, instance, op, 0).
//! Programs of 32 bits use the same number and get memory below 4 GiB.
//! Android and macOS programs also fall through to the Linux dispatcher, this
//! number is not for them.
use crate::syscall::vulkan;
use crate::task::{abi::AbiPersonality, scheduler};

pub(super) fn dispatch(args: [u64; 6]) -> u64 {
    if !matches!(scheduler::current_thread_abi(), AbiPersonality::LinuxX86_64 | AbiPersonality::LinuxI386) {
        return 0;
    }
    vulkan::call(args)
}
