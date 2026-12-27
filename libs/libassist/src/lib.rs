//! Remote Driver Assistance: what a tester's computer and the developer's
//! computer say to each other, see `docs/remote-driver-assistance.md`.
//!
//! Rules only: no network, no screen and no source of randomness in here.

#![cfg_attr(not(feature = "host"), no_std)]

extern crate alloc;

pub mod clean;
pub mod cpace;
pub mod end;
pub mod http;
pub mod link;
pub mod message;
pub mod pairing;
#[path = "../../../drivers/module/permit.rs"]
pub mod permit;
pub mod power;
pub mod relay;
pub mod service;
pub mod ticket;
