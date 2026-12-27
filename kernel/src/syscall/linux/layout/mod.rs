//! Linux AArch64 LP64 layouts for the LXE boundary. All arguments are values
//! or local copies. Guest range checks and transfers belong to the caller.
//! Host tests: rustc --edition 2021 --test mod.rs -o /tmp/layout-tests

pub mod epoll;
pub mod flags;
pub mod signal;
pub mod stat;

/// Field 4 of new_utsname, without the trailing zero, for write_linux_uts_field.
pub const UNAME_MACHINE: &[u8] = b"aarch64";

#[cfg(test)]
#[test]
fn machine_name() {
    assert_eq!(UNAME_MACHINE, b"aarch64");
}
