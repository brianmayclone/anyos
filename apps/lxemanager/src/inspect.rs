//! What the manager offers. lxed knows the state of the Linux environment.
use liblxecore::{installation::Installation as State, readiness};

#[derive(PartialEq, Eq, Clone, Copy)]
pub enum Installation {
    Empty,
    Partial,
    Ready,
}

pub fn inspect() -> Installation {
    match readiness::installation() {
        State::Ready => Installation::Ready,
        State::Missing => Installation::Empty,
        State::Changing | State::Incomplete => Installation::Partial,
    }
}
