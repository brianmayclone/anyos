//! Scoped interactive authorization for maintenance of shared system files.
//! The kernel decides whether the current thread may perform the action.
//! Only the compositor can display and answer a pending prompt.
use crate::raw::{syscall3, SYS_AUTHORIZE};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u32)]
pub enum Action {
    LinuxRuntime = 1,
    WindowsRuntime = 2,
    LinuxPackages = 3,
    LinuxRepair = 4,
    LinuxRemoval = 5,
    WindowsRepair = 6,
    /// Install and remove drivers that were built on this computer.
    OwnDrivers = 7,
}

const WAIT: u32 = 1;
const ALLOWED: u32 = 2;
const BUSY: u32 = 4;

fn call(op: u64, arg: u32, ptr: u64) -> u32 {
    syscall3(SYS_AUTHORIZE, op, arg as u64, ptr)
}

impl Action {
    pub fn allowed(self) -> bool {
        call(0, self as u32, 0) == ALLOWED
    }

    /// May block for user input. Call off the event thread in GUI clients.
    pub fn request(self) -> Result<Approval, &'static str> {
        if self.allowed() {
            return Ok(Approval(None, core::marker::PhantomData));
        }
        let guard = Approval(Some(self), core::marker::PhantomData);
        let mut state = call(1, self as u32, 0);
        let start = crate::sys::uptime_ms();
        while state == WAIT && crate::sys::uptime_ms().wrapping_sub(start) < 91_000 {
            crate::process::sleep(100);
            state = call(2, self as u32, 0);
        }
        match state {
            ALLOWED => Ok(guard),
            BUSY => Err("Authorization service is busy."),
            _ => Err("Administrator approval was denied or expired."),
        }
    }
}

/// A non-transferable guard. Dropping the owner releases the authorization.
/// Neither child processes nor other threads inherit the authorization.
pub struct Approval(Option<Action>, core::marker::PhantomData<*mut ()>);

impl Drop for Approval {
    fn drop(&mut self) {
        if let Some(action) = self.0 {
            call(3, action as u32, 0);
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Prompt {
    id: u32,
    pub action: Action,
    pub requester: u32,
    pub system_image: u32,
}

impl Prompt {
    pub fn pending() -> Option<Self> {
        let mut data = [0u32; 4];
        if call(4, 0, data.as_mut_ptr() as u64) != 1 {
            return None;
        }
        let action = match data[1] {
            1 => Action::LinuxRuntime,
            2 => Action::WindowsRuntime,
            3 => Action::LinuxPackages,
            4 => Action::LinuxRepair,
            5 => Action::LinuxRemoval,
            6 => Action::WindowsRepair,
            7 => Action::OwnDrivers,
            _ => return None,
        };
        Some(Self {
            id: data[0],
            action,
            requester: data[2],
            system_image: data[3],
        })
    }

    pub fn cancel(self) {
        call(5, self.id, 0);
    }

    /// The compositor retains the account name and clears the password on
    /// every attempt. True means the same prompt is waiting for another try.
    pub fn retry_required(self, fields: &mut [u8; 160]) -> bool {
        let state = call(6, self.id, fields.as_ptr() as u64);
        for b in &mut fields[32..] {
            unsafe { core::ptr::write_volatile(b, 0) };
        }
        state == WAIT
    }
}
