//! Task management subsystem: threads, scheduling, program loading, and per-process resources.
//!
//! Provides a preemptive round-robin scheduler with priority support, ELF/flat binary
//! loading into isolated per-process address spaces, DLL mapping, and CPU utilization monitoring.

pub mod abi;
pub mod app_config;
pub mod app_id;
pub mod capabilities;
pub mod confinement;
pub mod launch;
pub mod restriction;
pub(crate) mod cleanup;
pub mod context;
pub mod cpu_monitor;
#[cfg(target_arch = "x86_64")]
pub mod debug;
pub mod crash_info;
pub mod dll;
pub mod draw_only;
pub(crate) mod commands;
pub mod env;
pub mod jobs;
pub mod loader;
pub mod linux_identity;
pub(crate) mod device_groups;
pub mod permissions;
pub mod process;
pub mod scheduler;
// Always compiled: `smp_stress_master` is gated at runtime by the `schedstress`
// boot param (Phase 4b safety net). The legacy `stress_master` is dead code
// without `debug_verbose`, hence the allow.
#[allow(dead_code)]
pub mod stress_test;
pub mod thread;
pub mod users;
