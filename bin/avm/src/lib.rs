//! Foreground virtual machines for the anyOS AVM command.
#![cfg_attr(not(target_os = "linux"), no_std)]
extern crate alloc;

mod boot;
pub mod driver_log;
mod errors;
pub mod profile;
pub mod vm;
pub use errors::VmError;
use libavm::systems;
