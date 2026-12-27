//! The place of the Windows system calls on processors that cannot run Windows
//! programs. There are no such programs, so nothing has to be told or ended.
//! Files of a registry that another computer left stay closed for everybody.

// Shared PE limits and name handling have no native side effects.
pub(crate) use super::wxe::{
    normalize_module_name, MAX_WXE_EXPORTS, MAX_WXE_MODULES_PER_PROCESS, MAX_WXE_SYMBOL_BYTES,
};

/// ERROR_NOT_SUPPORTED, as `hives::native` returns errors
const NOT_SUPPORTED: u32 = 1 << 31 | 50;

pub(crate) fn cleanup_process(_pd: u64) {}

pub(crate) fn embedded_placement(_host: u32, _out: u64) -> bool {
    false
}

pub(crate) fn window_news(_op: u32, _seen: u32, _ms: u32) -> u32 {
    0
}

pub(crate) mod waits {
    pub(crate) fn tell_thread(_tid: u32) {}
    pub(crate) fn forget(_tid: u32) {}
}

pub(crate) mod registry {
    pub(crate) fn route(_path: &str) -> Option<crate::fs::vfs::tmpfs::Route> {
        None
    }
}

pub(crate) mod hives {
    use crate::syscall::REGISTRY_FOLDER;

    /// No registry is open, so nobody is inside of a change.
    pub(crate) struct Still;

    pub(crate) fn still() -> Option<Still> {
        Some(Still)
    }
    pub(crate) fn settle() {}

    /// Before a new account gets a number that had keys: nobody can read them.
    pub(crate) fn renew(_uid: u16) -> bool {
        true
    }
    pub(crate) fn native(_at: u64) -> u32 {
        super::NOT_SUPPORTED
    }

    pub(crate) fn hidden(path: &str) -> bool {
        let mut parts = path.split('/').filter(|part| !part.is_empty());
        let mut folder = REGISTRY_FOLDER.split('/').skip(1);
        folder.all(|name| parts.next().is_some_and(|part| part.eq_ignore_ascii_case(name)))
    }
    pub(crate) fn hidden_on(fs: &crate::fs::exfat::ExFatFs, path: &str) -> bool {
        hidden(path) && crate::fs::vfs::system_volume(fs)
    }
    pub(crate) fn fixed(path: &str) -> bool {
        let path = path.trim_end_matches('/');
        !path.is_empty()
            && REGISTRY_FOLDER.get(..path.len()).is_some_and(|p| p.eq_ignore_ascii_case(path))
            && REGISTRY_FOLDER[path.len()..].bytes().next().is_none_or(|b| b == b'/')
    }
}
