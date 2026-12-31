#![cfg_attr(not(feature = "host"), no_std)]

extern crate alloc;

pub mod config;
pub mod typelib;
pub mod sltg;
pub mod msft;
pub mod apartment_abi;
pub mod automation_abi;
pub mod msi;
pub use libshelllink as shell_link;
pub mod program_check;
pub mod file_types;
#[cfg(not(feature = "host"))]
mod older_installations;
#[cfg(not(feature = "host"))]
mod shared_folders;
#[cfg(not(feature = "host"))]
pub mod start_menu;
#[cfg(not(feature = "host"))]
mod uninstall;
#[cfg(not(feature = "host"))]
mod http;

#[cfg(not(feature = "host"))]
pub mod bootstrap;
#[cfg(not(feature = "host"))]
mod powershell;
#[cfg(not(feature = "host"))]
mod approval;
#[cfg(not(feature = "host"))]
pub mod cli;
#[cfg(not(feature = "host"))]
pub mod cmdroutes;
#[cfg(not(feature = "host"))]
pub mod pe;
#[cfg(not(feature = "host"))]
mod clr_registry;
#[cfg(not(feature = "host"))]
mod directx_registry;
#[cfg(not(feature = "host"))]
mod system_folders;
#[cfg_attr(feature = "host", allow(dead_code))]
mod registry_names;
#[cfg(not(feature = "host"))]
mod environment;
#[cfg(not(feature = "host"))]
mod profile;
#[cfg_attr(feature = "host", allow(dead_code))]
mod profile_folders;
#[cfg(not(feature = "host"))]
pub mod pending_moves;
#[cfg(not(feature = "host"))]
mod registry_store;
#[cfg(not(feature = "host"))]
mod typelib_registry;
#[cfg(not(feature = "host"))]
mod keyboard_layouts;
#[cfg(not(feature = "host"))]
mod network_order;
#[cfg(not(feature = "host"))]
mod time_zones;
#[cfg(not(feature = "host"))]
mod vulkan_registry;
mod graphics_notes;
#[cfg(not(feature = "host"))]
mod graphics_package;
pub mod native_images;
#[cfg(not(feature = "host"))]
pub mod rootfs;
#[cfg(not(feature = "host"))]
mod runtime_files;
#[cfg(not(feature = "host"))]
mod providers;
#[cfg(not(feature = "host"))]
pub mod wxedll;

#[cfg(not(feature = "host"))]
pub use cli::run_cli;
