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
    /// Run one program as root, see `run_as_admin`. Never asked for with `request`.
    RunAsAdmin = 12,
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

/// A command that is to run as root
#[derive(PartialEq, Eq)]
pub struct Command {
    pub program: alloc::string::String,
    /// With the name of the program in front
    pub args: alloc::string::String,
    pub folder: alloc::string::String,
    /// The administrator who has to agree. Empty: any, with the name.
    pub account: alloc::string::String,
}

/// What to start so that a program of the system runs as root: the program
/// itself for root, otherwise sudo, which asks. `args` starts with a name.
/// sudo ends with `NOT_ALLOWED` if nobody agreed.
pub fn as_admin(program: &str, args: &str) -> (alloc::string::String, alloc::string::String) {
    if crate::process::getuid() == 0 {
        return (program.into(), args.into());
    }
    let rest = args.split_once(' ').map_or("", |(_, rest)| rest);
    ("/System/bin/sudo".into(), alloc::format!("sudo {program} {rest}").trim_end().into())
}

pub const NOT_ALLOWED: u32 = 126;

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
            12 => Action::RunAsAdmin,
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

    /// What is to run as root, as the kernel will start it. `None` if that is
    /// not known: then nobody can agree.
    pub fn command(&self) -> Option<Command> {
        let mut data = alloc::vec![0u8; 5120];
        let len = call(8, self.id, data.as_mut_ptr() as u64) as usize;
        let text = core::str::from_utf8(data.get(..len).filter(|d| !d.is_empty())?).ok()?;
        let mut parts = text.split('\0').map(alloc::string::String::from);
        Some(Command { program: parts.next()?, args: parts.next()?, folder: parts.next()?, account: parts.next()? })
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
