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
//! | `desktop.rs` | The desktop on such a card, switched while anyOS runs |
//! | `vidpn.rs`, `present.rs`, `planes.rs`, `output.rs` | Modes and pictures |
//! | `user.rs`, `client.rs`, `programs.rs` | Calls of programs: checks, handles, way to the card |
//! | `render.rs`, `rendering.rs` | The same for 3D: checks, way to the engine |
//! | `facts.rs` | Questions of programs about their devices and memory, and hints |
//! | `memory`, `schedule` | Bookkeeping for drivers with 3D |
//! | `services.rs` | Time limits, reports, power, memory in one piece |
//! | `setup.rs`, `work.rs` | Questions to such a driver, and work for its paging buffers |
//! | `survey.rs` | What such a driver says about its card, for a start that only looks |
//! | `engine`, `ground.rs` | All of that for one card, and what the kernel gives to it |
//! | `requests.rs` | What a driver with 3D asks for |
//! | `acpi.rs`, `methods.rs` | Methods of the firmware that the driver asks for |
//! | `errorlog.rs` | What the driver writes about errors of its card |
//! | `keys.rs` | Registry keys that the driver makes |
//! | `report.rs` | In a trace: what the driver says about a card that hangs |
//! | `tablelog.rs` | In a trace: what page tables hold before and after a call |
//! | `tokens.rs`, `identity.rs` | On whose behalf the driver is called |
//! | `visit.rs` | Memory of the program in a call that needs it |
//! | `proof.rs` | Draws and reads back, to see whether a card works |
//! | `trial_engine.rs` | For guests with a test driver only |
mod abi;
mod acpi;
#[allow(dead_code)] // most places wait for programs, #3105
mod abi_full;
mod adapter;
mod callbacks;
mod change;
mod client;
pub(super) mod desktop;
mod cardlists;
#[allow(dead_code)] // for programs, #3105
mod engine;
mod errorlog;
mod facts;
mod ground;
pub(super) mod guards;
#[cfg(feature = "display-head-test")]
mod headstate;
mod identity;
pub(super) mod keys;
#[allow(dead_code)] // for programs, #3105
mod memory;
mod methods;
mod edid_modes;
mod monitor_modes;
mod monitors;
mod objects;
mod output;
mod pcilist;
pub(super) use pcilist::pci_name;
mod planes;
mod port;
pub(super) mod relations;
pub(super) mod stack;
mod present;
mod programs;
mod registerlist;
mod render;
mod rendering;
mod report;
mod requests;
#[allow(dead_code)] // for programs, #3105
mod schedule;
mod services;
mod settings;
mod setup;
mod shares;
mod sharing;
mod sounds;
mod survey;
#[cfg_attr(not(feature = "display-escape-test"), allow(dead_code))] // see that feature
pub(super) mod visit;
mod tablelog;
mod threads;
mod forward;
mod tokens;
mod unload;
pub(super) mod messages;
pub(super) use tokens::caller;

/// Program identity follows a synchronous request, never work deferred by
/// the driver. This does not select a token or switch an address space.
pub(super) fn current_process_id() -> u32 {
    super::context::caller().map_or(4, |caller| caller.id())
}
mod trial;
#[cfg(feature = "display-endurance-test")]
mod steady;
#[cfg(feature = "display-stages-test")]
mod stages;
#[cfg(feature = "display-engine-guest-test")]
mod trial_engine;
mod post;
mod progress;
mod proof;
mod timeline;
mod ranges;
mod reports;
mod user;
mod vidpn;
#[allow(dead_code)] // for programs, #3105
mod work;

pub(super) use ground::tell_call;
pub(super) use adapter::{active_display, beat, control, done, gone, leave, leave_all, leaving, reset_of, routine_of};
pub(super) use port::{find, forget as unregister};
pub(super) use trial::{again, allows, forget, looks, may_start, pending, take, testing, traces, verified};

/// For the call of programs, see kernel/src/syscall/windows/display_driver.rs
pub(crate) mod display {
    pub(crate) use super::programs::{ended, serve};
    pub(crate) use super::user::{User, CALLS, PRIVATE_LIMIT};
    pub(crate) use super::programs::Memory;
    pub(crate) use super::{engine::{Keeper, Sound}, shares::Shares};
}
