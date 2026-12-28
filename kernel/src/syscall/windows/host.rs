//! The memory of a translator, which only ARM64 has.

#[cfg_attr(target_arch = "x86_64", path = "host/x86.rs")]
#[cfg_attr(target_arch = "aarch64", path = "host/arm64.rs")]
mod own;
#[cfg(target_arch = "aarch64")]
pub(crate) use own::{install, present};
#[cfg(target_arch = "aarch64")]
pub(super) use own::{contains, forget, refuse, remember};
pub(super) use own::Host;
