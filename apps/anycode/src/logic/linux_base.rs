//! The Linux environment of anyOS, which runs the development tools.

/// Whether it is installed. lxed knows, all programs ask it the same way.
pub fn ready() -> bool {
    liblxecore::readiness::ready()
}
