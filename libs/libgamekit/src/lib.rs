//! What small games such as Solitaire and Sudoku share: a board that is sharp
//! at every display scale, a clock that stands still in the background, the
//! saved game, a panel over the board and the window with the statistics.
//! It knows no rules and no game.
#![no_std]

extern crate alloc;

pub mod board;
pub mod clock;
pub mod commands;
pub mod panel;
pub mod statistics;
pub mod store;
pub mod worker;

pub use libpixel::shape::Surface;
