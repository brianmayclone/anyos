//! The messages of the system log, without any user interface.
//!
//! `logd` writes one line per message. This library takes the lines apart,
//! says where each one comes from, explains the common ones, finds the reports
//! of crashed programs, combines repeated messages and exports a selection.
//! The Event Viewer uses it. It only sees text that its user may read already
//! and opens no files itself: the program passes a [`follow::Files`].
//!
//! The text of a log comes from any program, so nothing here trusts it.
#![cfg_attr(not(test), no_std)]
extern crate alloc;

pub mod crash;
pub mod explain;
pub mod export;
pub mod follow;
pub mod line;
pub mod origin;
pub mod stamp;
pub mod store;
pub mod view;

pub use explain::Note;
pub use line::Level;
pub use origin::Origin;
pub use stamp::Stamp;
pub use store::{Key, Record, Store};
pub use view::{Filter, Group, Section, View};
