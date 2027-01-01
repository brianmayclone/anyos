// SPDX-License-Identifier: MIT
//! The first mode of a display driver and pictures for it. Layouts of the
//! arguments from Microsoft's documentation of d3dkmddi.h, for x64. The caller
//! is the control thread of the card.
use super::{
    planes,
    vidpn::{self, VidPn},
};
use alloc::{format, string::String, vec};

/// Functions of the driver, by their place in its table
pub mod ddi {
    pub const SUPPORTED: usize = 22;
    pub const MODALITY: usize = 24;
    pub const VISIBILITY: usize = 25;
    pub const COMMIT: usize = 26;
    pub const PRESENT: usize = 31;
    /// Only drivers with 3D have it, so it has no place in that table.
    pub const ADDRESS: usize = 0x100;
    /// Since WDDM 2.2, in place of `COMMIT`
    pub const TIMINGS: usize = 0x101;
    /// Only drivers that take planes, in place of `ADDRESS`
    pub const PLANES: usize = 0x102;
}
/// `D3DKMDT_EPT_NOPIVOT`: every mode that is not pinned is open.
const NO_PIVOT: u32 = 5;
/// `D3DKMDT_MCC_IGNORE`: the monitor was looked at before.
const NO_CHECK: u32 = 1;
/// ModeChange in DXGK_SETVIDPNSOURCEADDRESS_FLAGS
const MODE_CHANGE: u64 = 1;
const PENDING: u32 = 0x103;
/// D3DKMDT_WIRE_FORMAT_AND_PREFERENCE: red, green and blue with 8 bits each
const WIRE: u32 = 2 << 2;
/// DXGK_PATH_UPDATE_REMOVED in the same flags
const REMOVED: u32 = 3;
/// Input flags of DXGK_SET_TIMING_PATH_INFO: the path is new, and it is used.
const NEW: u32 = 1;
const ACTIVE: u32 = 1 << 2;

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
pub fn visible(driver: &impl Driver, source: u32, on: bool) -> Result<(), String> {
    let mut argument = [u64::from(source) | u64::from(on) << 32];
    run(driver, "switching the picture", ddi::VISIBILITY, &mut argument)
}

/// `DXGKARG_SETTIMINGSFROMVIDPN` with one `DXGK_SET_TIMING_PATH_INFO`. None if the driver
/// is older and has only `COMMIT`.
fn timings(driver: &impl Driver, network: &VidPn, target: u32, flags: u32) -> Option<Result<(), String>> {
    let mut path = [u64::from(target), u64::from(WIRE) | u64::from(flags) << 32, 0, 0, 0, 0, 0];
    let mut results = 0u64;
    let mut argument = [network.handle(), 0, &raw mut results as u64, 1, path.as_mut_ptr() as u64];
    let status = unsafe { driver.call(ddi::TIMINGS, argument.as_mut_ptr()) }?;
    Some(if status == 0 { Ok(()) } else { Err(format!("setting the signal failed with {status:#x}")) })
}

/// An output that shows pictures. The network lives as long as its mode.
pub struct Screen {
    network: VidPn,
    source: u32,
    target: u32,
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

/// Memory of the card with the picture, as DXGKARG_SETVIDPNSOURCEADDRESS counts
#[derive(Clone, Copy)]
pub struct Primary {
    pub allocation: u64,
    pub segment: u32,
    pub address: u64,
    /// The driver's name of the context that draws it
    pub context: u64,
}

/// A mode that the driver agrees to. The output still shows what it did before.
pub struct Plan {
    network: VidPn,
    source: u32,
    target: u32,
    pub width: u32,
    pub height: u32,
    /// Pictures in a second, as a fraction
    pub refresh: (u32, u32),
    /// The signal, for the log
    pub signal: String,
}
impl Plan {
    /// The mode closest to a wanted size
    pub fn new(driver: &impl Driver, source: u32, target: u32, wanted: (u32, u32)) -> Result<Self, String> {
        let network = VidPn::new(source, target);
        supported(driver, &network)?;
        modes(driver, &network)?;
        let all = network.pictures();
        let picture = vidpn::choose(&all, wanted.0, wanted.1)
            .ok_or_else(|| format!("driver offers no picture: {}", network.offered()))?;
        let pinned = network.pin(picture);
        if pinned && !network.signals() {
            modes(driver, &network)?;
        }
        if !pinned || !network.pin_signal(picture) {
            return Err(format!("driver offers no signal for the picture: {}", network.offered()));
        }
        // What is left open depends on the pinned modes.
        modes(driver, &network)?;
        supported(driver, &network)?;
        let (refresh, signal) = (network.refresh(), format!("{}, of this size:{}", network.signal(), network.others()));
        Ok(Self { network, source, target, width: picture.width, height: picture.height, refresh, signal })
    }
    /// From here on the picture of before is gone.
    pub fn start(self, driver: &impl Driver, primary: Option<Primary>) -> Result<Screen, String> {
        let Self { network, source, target, width, height, .. } = self;
        visible(driver, source, false)?;
        let allocation = primary.map_or(0, |p| p.allocation);
        let mut commit = [network.handle(), u64::from(source) | u64::from(NO_CHECK) << 32, allocation, 0];
        match timings(driver, &network, target, NEW | ACTIVE) {
            Some(set) => set?,
            None => run(driver, "setting the mode", ddi::COMMIT, &mut commit)?,
        }
        let taken = primary.and_then(|p| planes::show(driver, source, (width, height), &p, 1)).transpose()?.is_some();
        if let Some(p) = primary.filter(|_| !taken) {
            // Source, segment, address, allocation, no contexts and room for 65 of them,
            // then the flags, and data for linked cards that stays empty.
            let mut argument = vec![0u64; 512];
            argument[0] = u64::from(source) | u64::from(p.segment) << 32;
            (argument[1], argument[2]) = (p.address, p.allocation);
            argument[69] = MODE_CHANGE;
            run(driver, "choosing the picture", ddi::ADDRESS, &mut argument)?;
        }
        visible(driver, source, true)?;
        Ok(Screen { network, source, target, width, height })
    }
}

impl Screen {
    /// Set the mode closest to a wanted size on an output.
    pub fn start(driver: &impl Driver, source: u32, target: u32, wanted: (u32, u32)) -> Result<Self, String> {
        Plan::new(driver, source, target, wanted)?.start(driver, None)
    }

    /// Its source and its target
    pub fn ends(&self) -> (u32, u32) {
        (self.source, self.target)
    }

    /// The picture has the size of the screen, and the changes are inside.
    pub fn check(&self, picture: &Picture, changed: &[Rect]) -> Result<(), String> {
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
        Ok(())
    }

    /// Show the changed parts of a picture of the size of the screen.
    pub fn show(&self, driver: &impl Driver, picture: &Picture, changed: &[Rect]) -> Result<(), String> {
        self.check(picture, changed)?;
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
    /// Black, but the signal goes on: for a driver that hands its monitor over when it stops.
    pub fn blank(&self, driver: &impl Driver) -> Result<(), String> {
        visible(driver, self.source, false)
    }
    /// Show another picture of the card. The driver reports the number, which has to grow
    /// from 2 on.
    pub fn turn(&self, driver: &impl Driver, picture: &Primary, number: u64) -> Result<(), String> {
        let size = (self.width, self.height);
        planes::show(driver, self.source, size, picture, number).unwrap_or(Err("the driver takes no planes".into()))
    }
    /// Darken the output before the driver stops.
    pub fn hide(&self, driver: &impl Driver) -> Result<(), String> {
        visible(driver, self.source, false)?;
        // First the path stays, but without a signal. Then the network has none any more.
        let Some(dark) = timings(driver, &self.network, self.target, 0) else { return Ok(()) };
        dark?;
        self.network.clear();
        timings(driver, &self.network, self.target, REMOVED).unwrap_or(Ok(()))
    }
}

/// Reports of a driver that finishes later. Pictures are complete on return.
extern "win64" fn progress(_adapter: u64, _report: u64) {}
