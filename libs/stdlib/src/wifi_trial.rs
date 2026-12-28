//! One-boot wireless driver selection for Device Manager and driverctl.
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

pub fn change(at: [u8; 3], enable: bool) -> Result<(), i32> {
    let name = alloc::format!("WiFi-Test-{:02x}-{:02x}-{}", at[0], at[1], at[2]);
    let action = if enable {
        Action::InstallDriver
    } else {
        Action::RemoveDriver
    };
    let _approval = action.request_for(&name).map_err(|_| -13)?;
    match request(at, if enable { 1 } else { 2 }) {
        1..=3 => Ok(()),
        0 => Err(-19),
        code => Err(code),
    }
}
