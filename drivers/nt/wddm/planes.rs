// SPDX-License-Identifier: MIT
//! Pictures as planes of an output. A driver that can lay several pictures over each
//! other gets even a single one this way, never with `SetVidPnSourceAddress`. Layouts
//! after Microsoft's documentation of d3dkmddi.h, for x64.
use super::present::{ddi, Driver, Primary};
use alloc::{format, string::String};

/// Words for DXGK_DRIVERCAPS. It grows with the versions, so there is room behind it.
pub const ABILITIES: usize = 128;
/// Numbers of a WDDM version: 2.0 and the last one before 4.0
const VERSIONS: core::ops::Range<u32> = 0x2000..0x4000;
/// RetryAtLowerIrql in DXGK_SETVIDPNSOURCEADDRESS_INPUT_FLAGS
const LOWER: u32 = 1 << 3;
/// Enabled and FlipOnNextVSync in DXGK_PLANE_SPECIFIC_INPUT_FLAGS
const SHOWN: u32 = 1 | 1 << 2;
/// The driver has to be called again.
const RETRY: u32 = 0xc000_022d;
const TRIES: u32 = 50;

/// What a driver says about pictures: its version, whether it takes planes and how many
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Abilities {
    pub version: u32,
    pub planes: bool,
    pub most: u32,
}
impl Abilities {
    /// None if this is not the structure that we know.
    pub fn read(words: &[u64; ABILITIES]) -> Option<Self> {
        let word = |at: usize| (words[at / 8] >> (at % 8 * 8)) as u32;
        let version = word(336);
        VERSIONS.contains(&version).then(|| Self { version, planes: word(540) as u8 != 0, most: word(544) })
    }
}

// The gaps have names, so that they are zero and no old content of the stack.

/// DXGK_PRIMARYCONTEXTDATA
#[repr(C)]
struct Source {
    context: u64,
    allocation: u64,
    /// Short in newer headers. Like this both readings are right.
    segment: u32,
    gap: u32,
    address: u64,
}
/// DXGK_MULTIPLANE_OVERLAY_ATTRIBUTES3
#[repr(C)]
struct Look {
    flags: u32,
    from: [i32; 4],
    to: [i32; 4],
    clip: [i32; 4],
    rotation: u32,
    blend: u32,
    colors: u32,
    stretch: u32,
    white: u32,
    dirty: u32,
    gap: u32,
    dirty_list: u64,
}
/// DXGK_MULTIPLANE_OVERLAY_PLANE3
#[repr(C)]
struct Plane {
    layer: u32,
    gap: u32,
    number: u64,
    flags: u32,
    answer: u32,
    /// The last line at which the picture may still change at once. None
    line: u32,
    contexts: u32,
    sources: *const *const Source,
    private_bytes: u32,
    gap2: u32,
    private: u64,
    look: Look,
}
/// DXGKARG_SETVIDPNSOURCEADDRESSWITHMULTIPLANEOVERLAY3
#[repr(C)]
struct Argument {
    source: u32,
    flags: u32,
    answer: u32,
    count: u32,
    planes: *const *mut Plane,
    after: u64,
    duration: u32,
    gap: u32,
    bright: u64,
    time: u64,
}
const _: () = assert!(size_of::<Source>() == 32 && size_of::<Look>() == 88);
const _: () = assert!(size_of::<Plane>() == 144 && size_of::<Argument>() == 56);

/// The whole output shows this one picture from its next turn on. The driver reports the
/// number when it does. None if the driver takes no planes.
pub fn show(driver: &impl Driver, source: u32, size: (u32, u32), p: &Primary, number: u64) -> Option<Result<(), String>> {
    let all = [0, 0, size.0 as i32, size.1 as i32];
    let from = Source { context: p.context, allocation: p.allocation, segment: p.segment, gap: 0, address: p.address };
    let sources = [&raw const from];
    // Not turned, opaque, the usual colours, and the plain filter
    let look = Look {
        flags: 0, from: all, to: all, clip: all, rotation: 1, blend: 0, colors: 0, stretch: 1, white: 0, dirty: 0,
        gap: 0, dirty_list: 0,
    };
    let mut plane = Plane {
        layer: 0, gap: 0, number, flags: SHOWN, answer: 0, line: u32::MAX, contexts: 1, sources: sources.as_ptr(),
        private_bytes: 0, gap2: 0, private: 0, look,
    };
    let planes = [&raw mut plane];
    let mut argument = Argument {
        source, flags: 0, answer: 0, count: 1, planes: planes.as_ptr(), after: 0, duration: 0, gap: 0, bright: 0, time: 0,
    };
    for _ in 0..TRIES {
        argument.answer = 0;
        match unsafe { driver.call(ddi::PLANES, (&raw mut argument).cast()) }? {
            0 => return Some(Ok(())),
            RETRY => argument.flags = LOWER,
            status => return Some(Err(format!("choosing the plane failed with {status:#x}"))),
        }
    }
    Some(Err("the driver never takes the plane".into()))
}
