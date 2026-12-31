//! Ways to smooth edges that need more than OpenGL ES 2.0: several samples
//! for each point, and SMAA. The versions for other systems have them.

#[cfg(feature = "native")]
pub use libgl_client::{samples_most as most, smaa, smaa_ready, Samples};

#[cfg(not(feature = "native"))]
mod nothing {
    pub struct Samples {
        pub framebuffer: u32,
    }

    impl Samples {
        pub fn new(_: u32, _: u32, _: u32) -> Option<Self> {
            None
        }

        pub fn resolve(&self, _: u32, _: bool) {}

        pub fn release(&self) {}
    }

    pub fn most() -> u32 {
        1
    }

    pub fn smaa_ready() -> bool {
        false
    }

    pub fn smaa(_: u32, _: [u32; 2]) -> bool {
        false
    }
}
#[cfg(not(feature = "native"))]
pub use nothing::{most, smaa, smaa_ready, Samples};
