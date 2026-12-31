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
//! | `memory`, `schedule` | Bookkeeping for drivers with 3D, not connected yet |
mod abi;
#[allow(dead_code)] // most places wait for programs, #3105
mod abi_full;
mod adapter;
mod callbacks;
#[allow(dead_code)] // until drivers with 3D start
mod memory;
mod port;
mod present;
#[allow(dead_code)] // until drivers with 3D start
mod schedule;
mod trial;
mod vidpn;
#[allow(dead_code)] // until drivers with 3D start
mod work;

pub(super) use adapter::control;
pub(super) use port::find;
pub(super) use trial::{allows, take, verified};
