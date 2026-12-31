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
//! | `trial.rs` | The order for a single start |
mod abi;
mod adapter;
mod callbacks;
mod port;
mod trial;

pub(super) use adapter::control;
pub(super) use port::find;
pub(super) use trial::{allows, take, verified};
