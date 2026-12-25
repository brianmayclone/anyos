//! The assistant works without the user, so it never asks about a server.
//! anyMail does, and its answer counts here as well.

pub fn offer(_host: &str) -> bool {
    false
}
