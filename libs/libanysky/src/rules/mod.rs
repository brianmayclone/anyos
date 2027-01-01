//! The rules. Everything counts in whole numbers and in a fixed order, so the
//! same world and the same commands always give the same result, whether time
//! passes in front of the player or while the game is closed.

pub mod seasons;
pub mod maintenance;
pub mod crops;
pub mod observatory;
pub mod paper;
pub mod delivery;
pub mod belts;
pub mod bench;
pub mod cards;
pub mod carts;
pub mod drones;
pub mod command;
pub mod earth;
pub mod haul;
pub mod wide;
pub mod energy;
pub mod errands;
pub mod farms;
pub mod figures;
pub mod goals;
pub mod goods;
pub mod ideas;
pub mod island;
pub mod kinds;
pub mod land;
pub mod links;
pub mod lotse;
pub mod memory;
pub mod mood;
pub mod people;
pub mod pleas;
pub mod rails;
pub mod relay;
pub mod relief;
pub mod reclaim;
pub mod research;
pub mod save;
pub mod ships;
pub mod shore;
pub mod sites;
pub mod space;
pub mod springs;
pub mod story;
pub mod time;
pub mod trade;
pub mod waste;
pub mod council;
pub mod water;
pub mod weather;
pub mod world;

pub use command::{Command, Refused};
pub use goods::Good;
pub use kinds::Kind;
pub use world::World;
