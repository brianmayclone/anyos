// SPDX-License-Identifier: MIT
//! Windows display drivers (WDDM). This is the part of `dxgkrnl.sys` that
//! starts and stops a card. See docs/windows-drivers.md, "Display drivers".
//!
//! | File | Task |
//! | --- | --- |
//! | `abi.rs` | Layouts of Microsoft's public interface |
//! | `port.rs` | How a driver registers |
//! | `callbacks.rs` | Functions the driver calls |
//! | `adapter.rs` | Life of one card, and the only way into its driver |
//! | `abi_full.rs` | Table of a driver with 3D |
//! | `trial.rs` | The order for a single start |
//! | `vidpn.rs`, `present.rs` | Modes and pictures |
//! | `memory`, `schedule` | Bookkeeping for drivers with 3D |
//! | `services.rs` | Time limits, reports, power, memory in one piece |
//! | `setup.rs`, `work.rs` | Questions to such a driver, and work for its paging buffers |
//! | `engine`, `ground.rs` | All of that for one card, and what the kernel gives to it |
//! | `requests.rs` | What a driver with 3D asks for |
//! | `trial_engine.rs` | For guests with a test driver only |
mod abi;
#[allow(dead_code)] // most places wait for programs, #3105
mod abi_full;
mod adapter;
mod callbacks;
#[allow(dead_code)] // for programs, #3105
mod engine;
mod ground;
#[allow(dead_code)] // for programs, #3105
mod memory;
mod pcilist;
mod port;
mod present;
mod requests;
#[allow(dead_code)] // for programs, #3105
mod schedule;
mod services;
mod setup;
mod trial;
#[cfg(feature = "display-engine-guest-test")]
mod trial_engine;
mod vidpn;
#[allow(dead_code)] // for programs, #3105
mod work;

pub(super) use adapter::control;
pub(super) use port::find;
pub(super) use trial::{allows, take, verified};
