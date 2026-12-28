//! Pictures that are drawn small and made large by the graphics card, from
//! what it has seen in the pictures before. On NVIDIA cards that is DLSS.
//!
//! So far only the versions for other systems can do it, like the rays.

#[cfg(feature = "native")]
pub use libgl_client::{enlarge, enlarge_maker as maker, enlarge_size as size, Small};

#[cfg(not(feature = "native"))]
mod nothing {
    #[allow(dead_code)]
    pub struct Small {
        pub color: u32,
        pub about: u32,
        pub size: [u32; 2],
        pub large: [u32; 2],
        pub quality: u8,
        pub aside: [f32; 2],
        pub fresh: bool,
        pub milliseconds: f32,
    }

    /// Who has to be named for it: a line for the start, and more for the
    /// page about the game.
    pub struct Maker {
        pub short: &'static str,
        pub about: &'static [&'static str],
    }

    pub fn maker() -> Option<Maker> {
        None
    }

    pub fn size(_: [u32; 2], _: u8) -> Option<[u32; 2]> {
        None
    }

    pub fn enlarge(_: &Small) -> Option<u32> {
        None
    }
}
#[cfg(not(feature = "native"))]
pub use nothing::{enlarge, maker, size, Small};
