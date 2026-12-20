//! Geometry, installer selection, motion and the update process protocol.
extern crate alloc;
extern crate self as anyos_std;
#[path = "../libs/stdlib/src/dock.rs"]
pub mod dock;
#[path = "../system/compositor/dock/src/progress.rs"]
mod progress;
#[path = "../system/compositor/dock/src/motion.rs"]
mod motion;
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

#[path = "../system/compositor/dock/src/sampling.rs"]
mod sampling;
