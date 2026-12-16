//! Run with rustc --test --edition=2021 tests/desktop_files.rs.
extern crate alloc;
#[path = "../system/daemons/desktopd/src/grid.rs"]
mod grid;
#[path = "../system/compositor/finder/src/transfers.rs"]
mod transfers;
#[path = "../system/compositor/finder/src/volumes.rs"]
mod volumes;
