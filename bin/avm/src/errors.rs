use alloc::{format, string::String};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum VmError {
    InvalidArgument(&'static str),
    InvalidState(&'static str),
    BackendUnavailable(&'static str),
}

impl VmError {
    pub fn message(&self) -> String {
        match self {
            Self::InvalidArgument(msg) => format!("invalid argument: {msg}"),
            Self::InvalidState(msg) => format!("invalid state: {msg}"),
            Self::BackendUnavailable(msg) => format!("backend unavailable: {msg}"),
        }
    }
}
