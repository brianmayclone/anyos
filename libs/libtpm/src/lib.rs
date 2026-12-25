//! A TPM 2.0 in software, for virtual machines.
#![cfg_attr(not(test), no_std)]
extern crate alloc;

mod codes;
mod commands;
mod crypto;
mod keys;
mod nv;
mod object;
mod pcr;
mod public;
mod session;
mod state;
mod tpm;
mod wire;

pub use tpm::{Tpm, MAX_MESSAGE};

#[cfg(test)]
mod tests;
