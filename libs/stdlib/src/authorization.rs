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
    /// Install a driver that was built on this computer. It runs in the kernel,
    /// so only driverctl may ask, and administrators are asked as well.
    InstallDriver = 7,
    RemoveDriver = 8,
    /// Install, replace or remove an application in `/Applications`.
    Applications = 9,
    /// Try drivers from outside in a session of its own. Only Remote Driver
    /// Assistance may ask, see `driver_visit`.
    DriverVisit = 10,
    /// Set up LXE and install the program that needs it.
    LinuxSetup = 11,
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
        self.request_for("")
    }

    /// The prompt names the subject, and the approval holds for it alone.
    pub fn request_for(self, subject: &str) -> Result<Approval, &'static str> {
        let mut name = [0u8; 64];
        let bytes = subject.as_bytes();
        name.get_mut(..bytes.len()).ok_or("The name is too long.")?.copy_from_slice(bytes);
        if self.allowed() {
            return Ok(Approval(None, core::marker::PhantomData));
        }
        let guard = Approval(Some(self), core::marker::PhantomData);
        let mut state = call(1, self as u32, name.as_ptr() as u64);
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
    subject: [u8; 64],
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
            7 => Action::InstallDriver,
            8 => Action::RemoveDriver,
            9 => Action::Applications,
            10 => Action::DriverVisit,
            11 => Action::LinuxSetup,
            _ => return None,
        };
        let mut subject = [0u8; 64];
        call(7, data[0], subject.as_mut_ptr() as u64);
        Some(Self {
            id: data[0],
            action,
            requester: data[2],
            system_image: data[3],
            subject,
        })
    }

    /// What the question is about, checked by the kernel.
    pub fn subject(&self) -> &str {
        let end = self.subject.iter().position(|&b| b == 0).unwrap_or(64);
        core::str::from_utf8(&self.subject[..end]).unwrap_or("")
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
