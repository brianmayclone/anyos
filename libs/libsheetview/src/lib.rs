//! The view of a sheet: where cells are in a window, how they are painted, what is
//! under the pointer and what is selected. It knows no window and no font file.
//! The program gives it pixels and [`Letters`], so anyPage can show the same
//! view for a table inside a document.
//!
//! All places are pixels of the display. `scroll` 0 shows the first cells that are
//! not frozen.
#![cfg_attr(not(test), no_std)]
#![forbid(unsafe_code)]
extern crate alloc;

pub mod axis;
mod borders;
mod charts;
pub mod frame;
pub mod paint;
pub mod pages;
pub mod part;
mod pictures;
pub mod select;
mod text;
pub mod view;

pub use axis::Axis;
pub use charts::{draw as draw_chart, Grip};
pub use libchart;
pub use frame::{Box2, Face, Frame, Letters, Op};
pub use pictures::Bitmap;
pub use paint::{paint, Colours, Extras, Source};
pub use select::{Selection, Way};
pub use view::{Hit, View};
