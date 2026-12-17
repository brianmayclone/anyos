//! Geometry, installer selection, motion and the update process protocol.
extern crate alloc;
#[path = "../system/compositor/dock/src/motion.rs"]
mod dock;
#[path = "../apps/installer/src/target.rs"]
mod installer;
#[path = "../system/compositor/login/src/motion.rs"]
mod login;
#[path = "../system/compositor/dock/src/raster.rs"]
mod raster;
#[path = "../system/compositor/settings/src/page_update/protocol.rs"]
mod update;
#[path = "../system/compositor/dock/src/artwork.rs"]
mod artwork;
#[path = "../system/compositor/dock/src/identity.rs"]
mod identity;
#[path = "../system/compositor/dock/src/types.rs"]
mod types;
#[path = "../system/compositor/dock/src/tracking.rs"]
mod tracking;
