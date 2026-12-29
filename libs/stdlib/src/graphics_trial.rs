//! The supplied i915 module for one local boot, or for every one after that
//! worked. Only driverctl may change either.
use crate::{
    authorization::Action,
    raw::{syscall3, SYS_DEVIOCTL},
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum State {
    Available,
    Pending(u64),
    Selected,
}

fn request(bytes: &mut [u8; 12]) -> i32 {
    syscall3(SYS_DEVIOCTL, 9, 0x071c, bytes.as_mut_ptr() as u64) as i32
}

/// The pending address and request number survive removal of the adapter.
pub fn status() -> Result<Option<([u8; 3], State)>, i32> {
    let mut bytes = [0; 12];
    let code = request(&mut bytes);
    if code == 0 {
        return Ok(None);
    }
    if code < 0 {
        return Err(code);
    }
    let number = u64::from_le_bytes(bytes[4..].try_into().unwrap());
    let state = match (code, bytes[3], number) {
        (1, 1, 0) => State::Available,
        (2, 2, n) if n != 0 => State::Pending(n),
        (3, 3, 0) => State::Selected,
        _ => return Err(-5),
    };
    Ok(Some(([bytes[0], bytes[1], bytes[2]], state)))
}

/// Pass the number shown by status to cancel, or None to request a test.
pub fn change(at: [u8; 3], cancel: Option<u64>) -> Result<(), i32> {
    let (action, operation, number) = match cancel {
        Some(0) => return Err(-22),
        Some(number) => (Action::RemoveDriver, 2, number),
        None => (Action::InstallDriver, 1, 0),
    };
    let subject = alloc::format!(
        "i915-Test-{:02x}-{:02x}-{}-{:016x}",
        at[0],
        at[1],
        at[2],
        number
    );
    let _approval = action.request_for(&subject).map_err(|_| -13)?;
    let mut bytes = [0; 12];
    bytes[..3].copy_from_slice(&at);
    bytes[3] = operation;
    bytes[4..].copy_from_slice(&number.to_le_bytes());
    match request(&mut bytes) {
        0 => Ok(()),
        error => Err(error),
    }
}

/// What the next start does, once "at every start" was switched on.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Always {
    On,
    /// This start or the last one has not proved itself yet.
    Trying,
    /// Off, because a start did not get as far as a sign-in.
    Failed,
    /// Off, because the card or the module is another one.
    Changed,
}

pub fn always() -> Result<Option<Always>, i32> {
    let mut bytes = [0; 12];
    bytes[3] = 5;
    Ok(Some(match request(&mut bytes) {
        0 => return Ok(None),
        1 => Always::On,
        2 => Always::Trying,
        3 => Always::Failed,
        4 => Always::Changed,
        code if code < 0 => return Err(code),
        _ => return Err(-5),
    }))
}

/// On works only while the module shows the desktop.
pub fn set_always(on: bool) -> Result<(), i32> {
    let mut bytes = [0; 12];
    let action = if on {
        let Some((at, State::Selected)) = status()? else { return Err(-16) };
        bytes[..3].copy_from_slice(&at);
        Action::InstallDriver
    } else {
        Action::RemoveDriver
    };
    bytes[3] = if on { 3 } else { 4 };
    let _approval = action.request_for("i915-Always").map_err(|_| -13)?;
    match request(&mut bytes) {
        0 => Ok(()),
        error => Err(error),
    }
}
