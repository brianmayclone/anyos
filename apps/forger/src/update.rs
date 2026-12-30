//! Newer versions of the game. On anyOS the store takes care of them, so
//! this does something only in the versions for other systems.

#[cfg(feature = "native")]
pub use anyos_std::update::{automatic, look, possible, restart, retry, status, Failure, Status};

#[cfg(not(feature = "native"))]
mod nothing {
    pub fn possible() -> bool {
        false
    }

    pub fn look() {}

    pub fn automatic(_: bool) {}
}
#[cfg(not(feature = "native"))]
pub use nothing::*;
