//! Scoped interactive authorization for maintenance of shared system files.
//! The kernel decides whether the current thread may perform the action.
//! Only the compositor can display and answer a pending prompt.
use crate::raw::{syscall3, SYS_AUTHORIZE, SYS_RUN_AS_ADMIN};

/// Another request is pending, so no prompt was shown.
pub const SERVICE_BUSY: &str = "Authorization service is busy.";

/// The prompt was declined or expired, distinct from a busy service.
pub const NOT_APPROVED: &str = "Administrator approval was denied or expired.";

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
    /// A foreign program wants to start commands with `aos`. Only the kernel
    /// asks this. The answer is `Prompt::permit` and needs no password.
    Commands = 14,
    /// Run one program as root, see `run_as_admin`. Never asked for with `request`.
    RunAsAdmin = 12,
}

const WAIT: u32 = 1;
const ALLOWED: u32 = 2;
const BUSY: u32 = 4;
const EXPIRED: u32 = 5;
/// As `Subject` in the kernel
const SUBJECT: usize = 128;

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
        self.ask(subject).map_err(|refused| match refused {
            Refused::Busy => SERVICE_BUSY,
            Refused::Failed => "The name is too long.",
            _ => NOT_APPROVED,
        })
    }

    /// The same, and says why there is no approval. For `Applications` the
    /// subject is a path, with `/` at the end for everything in that folder.
    /// Such an approval holds until it is dropped, however long the work takes.
    pub fn ask(self, subject: &str) -> Result<Approval, Refused> {
        let mut name = [0u8; SUBJECT];
        let bytes = subject.as_bytes();
        // The other actions still use the original 64-byte subject on the wire.
        let limit = if self == Self::Applications { SUBJECT - 1 } else { 64 };
        if bytes.len() > limit || bytes.contains(&0) {
            return Err(Refused::Failed);
        }
        name[..bytes.len()].copy_from_slice(bytes);
        // A named approval must also match the place. Only the kernel can
        // compare it with a previous answer held by this thread.
        if self != Self::Applications && self.allowed() {
            return Ok(Approval(None, core::marker::PhantomData));
        }
        let mut state = call(1, self as u32, name.as_ptr() as u64);
        // Only a new question belongs to this guard. A nested call must
        // neither release a prior grant nor acquire it for another place.
        match state {
            ALLOWED => return Ok(Approval(None, core::marker::PhantomData)),
            BUSY => return Err(Refused::Busy),
            WAIT => {}
            _ => return Err(Refused::Denied),
        }
        let guard = Approval(Some(self), core::marker::PhantomData);
        let start = crate::sys::uptime_ms();
        while state == WAIT && crate::sys::uptime_ms().wrapping_sub(start) < 91_000 {
            crate::process::sleep(100);
            state = call(2, self as u32, 0);
        }
        match state {
            ALLOWED => Ok(guard),
            BUSY => Err(Refused::Busy),
            EXPIRED | WAIT => Err(Refused::Expired),
            _ => Err(Refused::Denied),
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

/// LXE maintains the Linux environment for an administrator, whom nobody asks.
/// Until this is dropped, the tools of Debian that this thread starts may
/// rebuild their caches. For other accounts the approval does the same.
pub struct LinuxWork(core::marker::PhantomData<*mut ()>);

const LINUX_WORK: u32 = 15;

impl LinuxWork {
    pub fn begin() -> Option<Self> {
        (call(1, LINUX_WORK, 0) == ALLOWED).then_some(Self(core::marker::PhantomData))
    }
}

impl Drop for LinuxWork {
    fn drop(&mut self) {
        call(3, LINUX_WORK, 0);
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
    /// The program of another system that asks, name and place in two lines
    pub asker: alloc::string::String,
}

impl Command {
    /// A Windows program, with its path on drive C. It does not run as root.
    pub fn windows(&self) -> bool {
        !self.program.starts_with('/')
    }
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

/// How long a yes to `Action::Commands` holds
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Permit {
    /// For the one command that waits
    Once = 1,
    Always = 2,
    /// Until the program ends
    Running = 3,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Prompt {
    id: u32,
    pub action: Action,
    pub requester: u32,
    pub system_image: u32,
    subject: [u8; SUBJECT],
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
            14 => Action::Commands,
            12 => Action::RunAsAdmin,
            _ => return None,
        };
        let mut subject = [0u8; SUBJECT];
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
        let end = self.subject.iter().position(|&b| b == 0).unwrap_or(SUBJECT);
        core::str::from_utf8(&self.subject[..end]).unwrap_or("")
    }

    /// What is to run as root, as the kernel will start it. `None` if that is
    /// not known: then nobody can agree.
    pub fn command(&self) -> Option<Command> {
        let mut data = alloc::vec![0u8; 5120];
        let len = call(8, self.id, data.as_mut_ptr() as u64) as usize;
        let text = core::str::from_utf8(data.get(..len).filter(|d| !d.is_empty())?).ok()?;
        let mut parts = text.split('\0').map(alloc::string::String::from);
        Some(Command { program: parts.next()?, args: parts.next()?, folder: parts.next()?, account: parts.next()?, asker: parts.next().unwrap_or_default() })
    }

    /// The account that manages this computer. `None` if only root does.
    pub fn administrator(&self) -> Option<[u8; 32]> {
        let mut name = [0u8; 32];
        let len = call(10, self.id, name.as_mut_ptr() as u64);
        (1..32).contains(&len).then_some(name)
    }

    pub fn cancel(self) {
        call(5, self.id, 0);
    }

    /// Whether `Commands` can be answered for good. The program always does the
    /// same then, and only administrators can change it.
    pub fn may_last(&self) -> bool {
        self.action == Action::Commands && self.system_image == 1
    }

    /// Yes to `Commands`
    pub fn permit(self, how: Permit) {
        call(9, self.id, how as u64);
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

/// Why a program did not start as root
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Refused {
    /// Nobody agreed, or this program may not ask.
    Denied,
    /// Nobody answered in time.
    Expired,
    /// Too many other questions are open.
    Busy,
    /// After wrong passwords, try again later.
    Later,
    /// sudo runs only programs that others cannot change.
    OpenPlace,
    /// The program did not start.
    Failed,
}

/// Start a program of the system as root, once somebody has agreed at this
/// computer with the password of an administrator. The desktop shows the
/// program with its arguments. It gets the streams of the caller and becomes
/// its child. The caller itself gets no further rights. Which programs can
/// start so is fixed in the kernel. Blocks until there is an answer.
pub fn run_as_admin(program: &str, args: &str) -> Result<u32, Refused> {
    ask_and_start(1, program, args)
}

/// Whether a Windows program does not start for this user without an
/// administrator, as its manifest says.
pub fn windows_needs_admin(path: &str) -> bool {
    let text = alloc::format!("{path}\0");
    syscall3(SYS_RUN_AS_ADMIN, 6, text.as_ptr() as u64, text.len() as u64) == 1
}

/// The same as `run_as_admin` for any Windows program. It runs with the
/// restricted account of approved installations, not as root, and gets
/// neither streams nor variables of the caller.
pub fn run_windows_as_admin(path: &str, args: &str) -> Result<u32, Refused> {
    ask_and_start(5, path, args)
}

fn ask_and_start(ask: u64, program: &str, args: &str) -> Result<u32, Refused> {
    let elevate = |op: u64, ptr: u64, len: u64| syscall3(SYS_RUN_AS_ADMIN, op, ptr, len);
    let text = alloc::format!("{program}\0{args}");
    let mut state = elevate(ask, text.as_ptr() as u64, text.len() as u64);
    let start = crate::sys::uptime_ms();
    while state == WAIT {
        if crate::sys::uptime_ms().wrapping_sub(start) > 91_000 {
            elevate(4, 0, 0);
            return Err(Refused::Denied);
        }
        crate::process::sleep(100);
        state = elevate(2, 0, 0);
    }
    match state {
        ALLOWED => match elevate(3, 0, 0) {
            0 => Err(Refused::Failed),
            tid => Ok(tid),
        },
        BUSY => Err(Refused::Busy),
        5 => Err(Refused::Later),
        6 => Err(Refused::OpenPlace),
        7 => Err(Refused::Failed),
        _ => Err(Refused::Denied),
    }
}
