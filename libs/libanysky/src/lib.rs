//! The building game anySky without window, files and system calls.
//!
//! `rules` is the game itself: islands, machines, residents, energy and time.
//! `view` turns it into triangles and shaders, `play` turns mouse and keys into
//! commands. A program around it hands in OpenGL, letters, input and the time.
#![no_std]

extern crate alloc;

#[macro_use]
pub mod words;

pub mod math;
pub mod play;
pub mod rules;
pub mod sound;
pub mod view;
