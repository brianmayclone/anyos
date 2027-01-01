//! Built-in wireless driver for one boot, or for every one, for Device Manager and driverctl.
//! Only driverctl can change the choice with administrator approval.
use crate::{
    authorization::Action,
    raw::{syscall3, SYS_DEVIOCTL},
};

fn request([bus, slot, function]: [u8; 3], operation: u8) -> i32 {
    let args = [bus, slot, function, operation];
    syscall3(SYS_DEVIOCTL, 9, 0x071b, args.as_ptr() as u64) as i32
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum State {
    Available,
    Pending,
    Selected,
}

pub fn state(at: [u8; 3]) -> Option<State> {
    match request(at, 0) {
        1 => Some(State::Available),
        2 => Some(State::Pending),
        3 => Some(State::Selected),
        _ => None,
    }
}

/// The first wireless card that anyOS has its own driver for, and what is
/// planned for it. For a card that no driver runs: nobody else says so there.
pub fn on_offer() -> Option<([u8; 3], State)> {
    crate::sys::pci_devices()?
        .iter()
        .filter(|d| matches!(d.class, [2, 0x80, _]))
        .map(|d| [d.bus, d.device, d.function])
        .find_map(|at| Some((at, state(at)?)))
}

/// What the next start does, once "at every start" was switched on.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Always {
    On,
    /// On, but this start has not proved itself yet.
    Trying,
    /// Off, because the driver did not work at a start.
    Failed,
}

pub fn always(at: [u8; 3]) -> Option<Always> {
    match request(at, 5) {
        1 => Some(Always::On),
        2 => Some(Always::Trying),
        3 => Some(Always::Failed),
        _ => None,
    }
}

/// On works only while the built-in driver is connected: error -16 otherwise.
pub fn set_always(at: [u8; 3], on: bool) -> Result<(), i32> {
    approved(at, on, "Always", if on { 3 } else { 4 }).map(drop)
}

pub fn change(at: [u8; 3], enable: bool) -> Result<(), i32> {
    match approved(at, enable, "Test", if enable { 1 } else { 2 })? {
        0 => Err(-19),
        _ => Ok(()),
    }
}

fn approved(at: [u8; 3], enable: bool, what: &str, operation: u8) -> Result<i32, i32> {
    let name = alloc::format!("WiFi-{what}-{:02x}-{:02x}-{}", at[0], at[1], at[2]);
    let action = if enable {
        Action::InstallDriver
    } else {
        Action::RemoveDriver
    };
    let _approval = action.request_for(&name).map_err(|_| -13)?;
    match request(at, operation) {
        code @ 0..=3 => Ok(code),
        code => Err(code),
    }
}
