//! User process ABI personality.
//!
//! The syscall entry code is shared, but processes can opt into a different
//! userspace ABI. Native anyOS programs keep the existing syscall numbering and
//! register convention; LXE uses the Linux x86_64 or i386 syscall ABI; wxe
//! processes use the Windows x86_64 NT syscall ABI profile exposed by WXE's
//! own `ntdll.dll`. MXE runs macOS programs in a host that uses a subset of
//! the Linux x86_64 ABI.

/// Android application IDs accepted as a single path component and
/// runtime argument. Keep the 120-byte component limit of the AXE loader.
pub(crate) fn valid_android_package(id: &str) -> bool {
    id.len() <= 120 && id.contains('.') && id.split('.').all(|segment| {
        let mut bytes = segment.bytes();
        bytes.next().is_some_and(|b| b.is_ascii_alphabetic())
            && bytes.all(|b| b.is_ascii_alphanumeric() || b == b'_')
    })
}

/// FIFO scheduling band shared by normal applications and the workers
/// completing synchronous requests on their behalf.
pub const NORMAL_USER_PRIORITY: u8 = 100;
pub const LINUX_MAX_USER_PRIORITY: u8 = NORMAL_USER_PRIORITY;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AbiPersonality {
    AnyOs,
    /// 64-bit Linux process. On ARM64 it has the ABI of that processor, like
    /// the Android and macOS processes below.
    LinuxX86_64,
    /// 64-bit Windows process, on ARM64 with the ABI of that processor.
    WindowsX86_64,
    /// i386 Windows application, using WXE services via an in-process 64-bit gate.
    WindowsI386,
    /// Linux i386 process using the legacy int 0x80 calling convention.
    LinuxI386,
    /// Restricted Android x86-64 application process.
    AndroidX86_64,
    /// macOS program inside the MXE host. Linux register convention with an
    /// own list of calls, the native file tree and native file permissions.
    MacX86_64,
}

impl AbiPersonality {
    pub const fn is_linux(self) -> bool {
        matches!(self, Self::LinuxX86_64 | Self::LinuxI386 | Self::AndroidX86_64 | Self::MacX86_64)
    }

    /// 64-bit processes with Linux signals, thread registers and identity.
    pub const fn is_linux64(self) -> bool {
        matches!(self, Self::LinuxX86_64 | Self::MacX86_64)
    }

    pub const fn is_i386(self) -> bool {
        matches!(self, Self::LinuxI386 | Self::WindowsI386)
    }

    pub const fn event_tag(self) -> u32 {
        match self {
            AbiPersonality::AnyOs => 0,
            AbiPersonality::LinuxX86_64 => 1,
            AbiPersonality::WindowsX86_64 => 2,
            AbiPersonality::WindowsI386 => 3,
            AbiPersonality::LinuxI386 => 4,
            AbiPersonality::AndroidX86_64 => 5,
            AbiPersonality::MacX86_64 => 6,
        }
    }

    /// Inverse of [`event_tag`]; any unknown tag decodes to `AnyOs` (the safe
    /// default — native dispatch). Used to read back the lock-free per-CPU ABI
    /// cache maintained by the scheduler.
    pub const fn from_event_tag(tag: u32) -> Self {
        match tag {
            1 => AbiPersonality::LinuxX86_64,
            2 => AbiPersonality::WindowsX86_64,
            3 => AbiPersonality::WindowsI386,
            4 => AbiPersonality::LinuxI386,
            5 => AbiPersonality::AndroidX86_64,
            6 => AbiPersonality::MacX86_64,
            _ => AbiPersonality::AnyOs,
        }
    }
}
