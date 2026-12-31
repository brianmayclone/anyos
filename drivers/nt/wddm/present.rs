// SPDX-License-Identifier: MIT
//! The first mode of a display driver and pictures for it. Layouts of the
//! arguments from Microsoft's documentation of d3dkmddi.h, for x64. The caller
//! is the control thread of the card.
use super::vidpn::{self, VidPn};
use alloc::{format, string::String};

/// Functions of the driver, by their place in its table
mod ddi {
    pub const SUPPORTED: usize = 22;
    pub const MODALITY: usize = 24;
    pub const VISIBILITY: usize = 25;
    pub const COMMIT: usize = 26;
    pub const PRESENT: usize = 31;
}
/// `D3DKMDT_EPT_NOPIVOT`: every mode that is not pinned is open.
const NO_PIVOT: u32 = 5;
/// `D3DKMDT_MCC_IGNORE`: the monitor was looked at before.
const NO_CHECK: u32 = 1;
const PENDING: u32 = 0x103;

/// The driver of one card. `None` if it has no such function.
pub trait Driver {
    /// # Safety
    /// `argument` is what the function expects.
    unsafe fn call(&self, function: usize, argument: *mut u64) -> Option<u32>;
}

fn run(driver: &impl Driver, what: &str, function: usize, argument: &mut [u64]) -> Result<(), String> {
    match unsafe { driver.call(function, argument.as_mut_ptr()) } {
        None => Err(format!("driver has no function for {what}")),
        Some(PENDING) => Err(format!("{what} did not finish")),
        Some(status) if (status as i32) < 0 => Err(format!("{what} failed with {status:#x}")),
        Some(_) => Ok(()),
    }
}
fn supported(driver: &impl Driver, network: &VidPn) -> Result<(), String> {
    let mut argument = [network.handle(), 0];
    run(driver, "checking the mode", ddi::SUPPORTED, &mut argument)?;
    if argument[1] as u8 != 0 { Ok(()) } else { Err("driver refuses the mode".into()) }
}
fn modes(driver: &impl Driver, network: &VidPn) -> Result<(), String> {
    let mut argument = [network.handle(), NO_PIVOT.into(), 0];
    run(driver, "listing the modes", ddi::MODALITY, &mut argument)
}
fn visible(driver: &impl Driver, source: u32, on: bool) -> Result<(), String> {
    let mut argument = [u64::from(source) | u64::from(on) << 32];
    run(driver, "switching the picture", ddi::VISIBILITY, &mut argument)
}

/// An output that shows pictures. The network lives as long as its mode.
pub struct Screen {
    _network: VidPn,
    source: u32,
    pub width: u32,
    pub height: u32,
}
/// 32 bits for each point: blue, green, red, unused
pub struct Picture<'a> {
    pub points: &'a [u32],
    pub width: u32,
    pub height: u32,
}
/// Left, top, right and bottom, the last two outside
pub type Rect = [i32; 4];

impl Screen {
    /// Set the mode closest to a wanted size on an output.
    pub fn start(driver: &impl Driver, source: u32, target: u32, wanted: (u32, u32)) -> Result<Self, String> {
        let network = VidPn::new(source, target);
        supported(driver, &network)?;
        modes(driver, &network)?;
        let all = network.pictures();
        let picture = vidpn::choose(&all, wanted.0, wanted.1).ok_or("driver offers no picture")?;
        if !network.pin(picture) {
            return Err("driver offers no signal for the picture".into());
        }
        // What is left open depends on the pinned modes.
        modes(driver, &network)?;
        supported(driver, &network)?;
        visible(driver, source, false)?;
        let mut commit = [network.handle(), u64::from(source) | u64::from(NO_CHECK) << 32, 0, 0];
        run(driver, "setting the mode", ddi::COMMIT, &mut commit)?;
        visible(driver, source, true)?;
        Ok(Self { _network: network, source, width: picture.width, height: picture.height })
    }

    /// Show the changed parts of a picture of the size of the screen.
    pub fn show(&self, driver: &impl Driver, picture: &Picture, changed: &[Rect]) -> Result<(), String> {
        let points = u64::from(picture.width) * u64::from(picture.height);
        if (picture.width, picture.height) != (self.width, self.height) || (picture.points.len() as u64) < points {
            return Err("picture has another size than the screen".into());
        }
        let inside = |r: &Rect| {
            0 <= r[0] && r[0] < r[2] && r[2] as i64 <= self.width.into()
                && 0 <= r[1] && r[1] < r[3] && r[3] as i64 <= self.height.into()
        };
        if changed.is_empty() || !changed.iter().all(inside) {
            return Err("changed part outside the screen".into());
        }
        let pitch = picture.width * 4;
        let mut argument = [
            self.source.into(),
            picture.points.as_ptr() as u64,
            4 | u64::from(pitch) << 32,
            0, // no flags, no moved parts
            0,
            changed.len() as u64,
            changed.as_ptr() as u64,
            progress as *const () as u64,
        ];
        run(driver, "showing a picture", ddi::PRESENT, &mut argument)
    }
    /// Darken the output before the driver stops.
    pub fn hide(&self, driver: &impl Driver) -> Result<(), String> {
        visible(driver, self.source, false)
    }
}

/// Reports of a driver that finishes later. Pictures are complete on return.
extern "win64" fn progress(_adapter: u64, _report: u64) {}
