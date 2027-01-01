//! The game Forger without window, picture, sound and system calls: the world,
//! its rules and creatures, the campaign, and what game and server tell each
//! other. The game and the server of every system use this same core. What it
//! needs from around it, time and a place for notes, comes in by `outside`.
#![no_std]

extern crate alloc;

pub mod angling;
pub mod archery;
pub mod beacon;
pub mod block;
pub mod campaign;
pub mod chimes;
pub mod circuit;
pub mod clock;
pub mod diving;
pub mod fire;
pub mod gait;
pub mod goals;
pub mod hearth;
pub mod held;
pub mod hollows;
pub mod inventory;
pub mod lab;
pub mod land;
pub mod life;
pub mod machines;
pub mod math;
pub mod music;
pub mod net;
pub mod noise;
pub mod outside;
pub mod physics;
pub mod plants;
pub mod prints;
pub mod reactor;
pub mod relief;
pub mod research;
pub mod rest;
pub mod sim;
pub mod snapshot;
pub mod story;
pub mod survival;
pub mod tokamak;
pub mod weather;
pub mod world;
