//! The place of the loader for Windows programs on processors that cannot run
//! them.

pub fn load_and_run_with_args_stdio(
    _path: &str,
    _name: &str,
    _args: &str,
    _stdio: super::SpawnStdio,
    _account: Option<(u16, u16)>,
) -> Result<u32, &'static str> {
    Err("Windows programs need an x86-64 processor")
}

/// No image of a program is kept.
pub(crate) mod shared {
    pub(crate) fn forget(_path: &str) {}
    pub(crate) fn reclaim() -> bool {
        false
    }
}
