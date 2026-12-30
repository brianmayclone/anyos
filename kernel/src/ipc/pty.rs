//! Minimal pseudo-terminal line discipline.
//!
//! The terminal application remains the master side via its existing named
//! stdin/stdout pipes. Processes see fd 0/1/2 as a PTY slave with termios state,
//! canonical input, echo, and basic output post-processing.

use crate::sync::spinlock::Spinlock;
use alloc::collections::VecDeque;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicU32, Ordering};

/// Terminal of a program that has none. It takes all output and its input has
/// ended. No real terminal ever gets this number.
pub const HIDDEN: u32 = 0;

const ICRNL: u32 = 0x0100;
const OPOST: u32 = 0x0001;
const ONLCR: u32 = 0x0004;
const ISIG: u32 = 0x0001;
const ICANON: u32 = 0x0002;
const ECHO: u32 = 0x0008;
const NOFLSH: u32 = 0x0080;
const ECHOCTL: u32 = 0x0200;

const EAGAIN_SENTINEL: u32 = u32::MAX - 10;
/// A signal ended the wait of a Linux program. Its delivery restarts the read
/// or turns this into EINTR.
pub const INTERRUPTED: u32 = -crate::syscall::linux::ERESTARTSYS as u32;

#[derive(Clone, Copy)]
pub struct Termios {
    pub iflag: u32,
    pub oflag: u32,
    pub cflag: u32,
    pub lflag: u32,
    pub line: u8,
    pub cc: [u8; 19],
}

impl Termios {
    pub const fn default() -> Self {
        Self {
            iflag: 0x0500, // ICRNL | IXON
            oflag: 0x0005, // OPOST | ONLCR
            cflag: 0x00bf, // B38400 | CS8 | CREAD
            lflag: 0x8a3b, // ISIG | ICANON | ECHO | ECHOE | ECHOK | IEXTEN ...
            line: 0,
            cc: [
                3, 28, 127, 21, 4, 0, 1, 0, 17, 19, 26, 0, 18, 15, 23, 22, 0, 0, 0,
            ],
        }
    }
}

mod multiplexer;
pub use multiplexer::Endpoint;
pub(crate) use multiplexer::{Error as EndpointError, Instance};

struct Pty {
    id: u32,
    input_pipe: u32,
    output_pipe: u32,
    termios: Termios,
    rows: u16,
    cols: u16,
    read_buf: VecDeque<u8>,
    line_buf: Vec<u8>,
    /// Changes when something new can be read.
    arrived: u64,
    /// Foreground process group set by a shell, 0 until then. Terminals
    /// with a Linux master keep it with their session in `dynamic`.
    foreground: u32,
    /// Linux programs expect signals from the keyboard. Native ones read the
    /// keys, and their terminal ends them.
    signals: bool,
    /// Signals typed since they were last sent, a bit for each number.
    typed_signals: u32,
    /// Ctrl+D on an empty line: the next read ends once.
    eof: bool,
    /// The terminal has closed its side. Reads end after what is left.
    closed: bool,
    /// Native program that reads single keys without echo, for example for a
    /// password. Ends with this program, however it ends.
    keys_for: Option<u32>,
    /// Descriptor that goes to the output pipe of the program instead, for
    /// `> file` (1) and `2> file` (2). 0 for none.
    redirected: u32,
    /// Its errors go on to a file or a program, see `create_errors`.
    unshown: bool,
    /// First threads of the Windows console programs in this terminal, and
    /// whether Ctrl+C is a key for them. For the others it is an event.
    windows: Vec<(u32, bool)>,
    typed_windows: bool,
    /// The process with the window of this terminal.
    master: u32,
    dynamic: Option<multiplexer::State>,
}

/// Signals from the keyboard with their receivers. Sent once PTYS is free,
/// as delivery takes the scheduler lock.
#[must_use]
struct Typed {
    /// 0 for a terminal with a Linux master, where only the session counts.
    pty: u32,
    group: u32,
    signals: u32,
    /// Windows programs that get Ctrl+C.
    windows: Vec<u32>,
}

impl Typed {
    fn send(self) {
        #[cfg(target_arch = "x86_64")]
        if !self.windows.is_empty() {
            crate::syscall::windows::console_events::typed(&self.windows);
        }
        let mut left = self.signals;
        while left != 0 {
            let sig = left.trailing_zeros();
            left &= left - 1;
            crate::task::scheduler::send_terminal_signal(self.pty, self.group, sig);
        }
    }
}

static PTYS: Spinlock<Vec<Pty>> = Spinlock::new(Vec::new());
static NEXT_PTY_ID: AtomicU32 = AtomicU32::new(1);

pub fn create(input_pipe: u32, output_pipe: u32) -> u32 {
    if input_pipe == 0 {
        return 0;
    }
    add(input_pipe, output_pipe)
}

fn add(input_pipe: u32, output_pipe: u32) -> u32 {
    if output_pipe == 0 {
        return 0;
    }
    remove_unused();
    let master = own_leader();
    let id = NEXT_PTY_ID.fetch_add(1, Ordering::Relaxed);
    PTYS.lock().push(Pty {
        id,
        input_pipe,
        output_pipe,
        termios: Termios::default(),
        rows: 25,
        cols: 80,
        read_buf: VecDeque::new(),
        arrived: 0,
        line_buf: Vec::new(),
        foreground: 0,
        signals: false,
        typed_signals: 0,
        eof: false,
        closed: false,
        keys_for: None,
        redirected: 0,
        unshown: false,
        windows: Vec::new(),
        typed_windows: false,
        master,
        dynamic: None,
    });
    id
}

/// Like `create`, but descriptor `fd` (1, 2 or 3 for both) of the programs is
/// no terminal.
pub fn create_redirected(input_pipe: u32, output_pipe: u32, fd: u32) -> u32 {
    let id = create(input_pipe, output_pipe);
    if let Some(pty) = PTYS.lock().iter_mut().find(|pty| pty.id == id && id != 0) {
        pty.redirected = fd;
    }
    id
}

/// A terminal that only shows what is written, over a pipe that others write
/// to as well: the errors of a program whose output goes to the next one. No
/// program is in it, and it goes with the pipe. Line ends stay as they are,
/// like those of the output, and a shell can put the errors into a file.
/// `shown` says that a user sees them. Otherwise it is a terminal only inside
/// the kernel, and the program must not write colors or progress into it.
pub fn create_errors(output_pipe: u32, shown: bool) -> u32 {
    let id = add(0, output_pipe);
    if let Some(pty) = PTYS.lock().iter_mut().find(|pty| pty.id == id && id != 0) {
        pty.termios.oflag &= !ONLCR;
        pty.unshown = !shown;
    }
    id
}

/// What a program is told about a descriptor of this terminal.
pub fn is_terminal(id: u32) -> bool {
    !PTYS.lock().iter().any(|pty| pty.id == id && pty.unshown)
}

/// A terminal whose window belongs to an anyOS program and is still open.
pub fn has_window(id: u32) -> bool {
    PTYS.lock().iter().any(|pty| pty.id == id && pty.dynamic.is_none() && !pty.unshown && !pty.closed)
}

/// A slave descriptor can outlive its native terminal. None means that the
/// window closed, even if the terminal has since been removed from PTYS.
/// HIDDEN is a permanent sink and never had a window.
pub fn slave_terminal(id: u32) -> Option<bool> {
    if id == HIDDEN {
        return Some(true);
    }
    match PTYS.lock().iter().find(|pty| pty.id == id) {
        Some(pty) if pty.unshown => Some(false),
        Some(pty) if !pty.closed => Some(true),
        _ => None,
    }
}

/// Standard descriptors for a program in this terminal.
pub fn stdio(id: u32) -> [crate::fs::fd_table::FdKind; 3] {
    use crate::fs::fd_table::FdKind;
    let redirected = PTYS.lock().iter().find(|pty| pty.id == id).map_or(0, |pty| pty.redirected);
    core::array::from_fn(|fd| match redirected & fd as u32 != 0 {
        true => FdKind::Tty,
        false => FdKind::PtySlave { pty_id: id },
    })
}

/// Terminals whose window side is closed go once no program has them.
fn remove_unused() {
    // Asking the scheduler takes its lock, so not under PTYS.
    let closed: Vec<u32> = PTYS.lock().iter().filter(|pty| pty.closed).map(|pty| pty.id).collect();
    for id in closed {
        if !crate::task::scheduler::pty_in_use(id) {
            destroy(id);
        }
    }
}

/// The named pipe with the input of a terminal was closed, or the one under
/// terminals that only show errors.
pub fn input_closed(pipe: u32) {
    let of = |pty: &Pty| pty.input_pipe == pipe || pty.only_shows() && pty.output_pipe == pipe;
    for pty in PTYS.lock().iter_mut().filter(|pty| pipe != 0 && of(pty)) {
        pty.closed = true;
        pty.arrived += 1;
    }
}

/// What was typed for programs that have ended without reading it. The
/// terminal gets it back for its command line.
pub fn take_unread(input_pipe: u32, buf: &mut [u8]) -> u32 {
    let find = |pty: &Pty| {
        input_pipe != 0 && pty.input_pipe == input_pipe && !(pty.read_buf.is_empty() && pty.line_buf.is_empty())
    };
    let Some(id) = PTYS.lock().iter().find(|pty| find(pty)).map(|pty| pty.id) else { return 0 };
    if crate::task::scheduler::pty_in_use(id) {
        return 0;
    }
    let mut ptys = PTYS.lock();
    let Some(pty) = ptys.iter_mut().find(|pty| pty.id == id) else { return 0 };
    let line = core::mem::take(&mut pty.line_buf);
    pty.read_buf.extend(line);
    pty.arrived += 1;
    pty.copy_ready(buf)
}

fn own_leader() -> u32 {
    let tid = crate::task::scheduler::current_tid();
    crate::task::scheduler::process_of(tid).map_or(tid, |process| process.leader)
}

/// Another process than the creator shows this terminal.
pub fn set_master(id: u32, tid: u32) {
    if let Some(pty) = PTYS.lock().iter_mut().find(|pty| pty.id == id) {
        pty.master = tid;
    }
}

/// A Windows console program starts in this terminal, named by its first
/// thread.
pub fn windows_joins(id: u32, pid: u32) {
    if let Some(pty) = PTYS.lock().iter_mut().find(|pty| pty.id == id && id != 0) {
        pty.windows.push((pid, false));
    }
}

pub fn windows_leaves(pid: u32) {
    for pty in PTYS.lock().iter_mut() {
        pty.windows.retain(|(other, _)| *other != pid);
    }
}

/// Whether Ctrl+C is a key for this program.
pub fn windows_keys(pid: u32, on: bool) {
    for (other, keys) in PTYS.lock().iter_mut().flat_map(|pty| pty.windows.iter_mut()) {
        if *other == pid {
            *keys = on;
        }
    }
}

pub fn windows_programs(id: u32) -> Vec<u32> {
    PTYS.lock().iter().find(|pty| pty.id == id && id != 0).map_or(Vec::new(), Pty::windows_programs)
}

/// The window of the terminal with this input closes. `tell` sends the event
/// for it. How many Windows programs still run there. Only the process with
/// the window may ask.
pub fn hang_up(input_pipe: u32, tell: bool) -> Option<u32> {
    let own = own_leader();
    let programs = PTYS.lock().iter()
        .find(|pty| input_pipe != 0 && pty.input_pipe == input_pipe && pty.master == own)
        .map(Pty::windows_programs)?;
    #[cfg(target_arch = "x86_64")]
    if tell && !programs.is_empty() {
        crate::syscall::windows::console_events::closes(&programs);
    }
    #[cfg(not(target_arch = "x86_64"))]
    let _ = tell;
    Some(programs.len() as u32)
}

/// A Linux or Windows program or one that reads single keys runs in the
/// terminal with this input.
pub fn takes_interrupt(input_pipe: u32) -> bool {
    let find = |pty: &Pty| input_pipe != 0 && pty.input_pipe == input_pipe;
    check_keys(find);
    let found = PTYS.lock().iter().find(|pty| find(pty))
        .map(|pty| (pty.id, pty.keys_for.is_some() || !pty.windows.is_empty()));
    if found.is_some_and(|(_, keys)| keys) {
        return true;
    }
    let id = found.map(|(id, _)| id);
    id.is_some_and(crate::task::scheduler::pty_has_linux)
}

pub fn foreground(id: u32) -> u32 {
    PTYS.lock().iter().find(|pty| pty.id == id).map_or(0, |pty| pty.foreground)
}

pub fn set_foreground(id: u32, group: u32) {
    if let Some(pty) = PTYS.lock().iter_mut().find(|pty| pty.id == id) {
        pty.foreground = group;
    }
}

/// A Linux program starts in this terminal.
pub fn enable_signals(id: u32) {
    if let Some(pty) = PTYS.lock().iter_mut().find(|pty| pty.id == id && id != 0) {
        pty.signals = true;
    }
}

pub fn destroy(id: u32) {
    if id == 0 {
        return;
    }
    let mut ptys = PTYS.lock();
    ptys.retain(|pty| pty.id != id || pty.dynamic.is_some());
}

/// A native program starts or stops reading single keys without echo.
pub fn set_keys(id: u32, tid: u32, on: bool) -> bool {
    let mut ptys = PTYS.lock();
    let Some(pty) = ptys.iter_mut().find(|pty| pty.id == id && id != 0) else { return false };
    // What was typed until now belongs to the old mode.
    pty.pump_master_input();
    if on {
        pty.read_buf.extend(pty.line_buf.drain(..));
        pty.arrived += 1;
        pty.keys_for = Some(tid);
    } else if pty.keys_for == Some(tid) {
        pty.keys_for = None;
    }
    true
}

/// Gives the terminal its echo back if the program with the keys has ended.
fn check_keys(find: impl Fn(&Pty) -> bool) {
    // Asking the scheduler takes its lock, so not under PTYS.
    let owner = PTYS.lock().iter().find(|pty| find(pty)).and_then(|pty| pty.keys_for);
    if owner.is_some_and(|tid| !crate::task::scheduler::thread_exists(tid)) {
        if let Some(pty) = PTYS.lock().iter_mut().find(|pty| find(pty) && pty.keys_for == owner) {
            pty.keys_for = None;
        }
    }
}

pub fn get_termios(id: u32) -> Option<Termios> {
    PTYS.lock()
        .iter()
        .find(|pty| pty.id == id)
        .map(|pty| pty.termios)
}

pub fn set_termios(id: u32, termios: Termios) -> bool {
    let mut ptys = PTYS.lock();
    if let Some(pty) = ptys.iter_mut().find(|pty| pty.id == id) {
        if pty.dynamic.is_some() && termios.lflag & ICANON == 0 {
            pty.read_buf.extend(pty.line_buf.drain(..));
            pty.arrived += 1;
        }
        if let Some(state) = pty.dynamic.as_mut() {
            state.termios_changed(&pty.termios, &termios);
        }
        pty.termios = termios;
        true
    } else {
        false
    }
}

pub fn get_winsize(id: u32) -> Option<(u16, u16)> {
    PTYS.lock()
        .iter()
        .find(|pty| pty.id == id)
        .map(|pty| (pty.rows, pty.cols))
}

/// The size is unknown, 0 by 0, until the terminal reports it.
pub fn clear_winsize(id: u32) {
    if let Some(pty) = PTYS.lock().iter_mut().find(|pty| pty.id == id) {
        (pty.rows, pty.cols) = (0, 0);
    }
}

pub fn set_winsize(id: u32, rows: u16, cols: u16) -> bool {
    if rows == 0 || cols == 0 {
        return false;
    }
    let (changed, group) = {
        let mut ptys = PTYS.lock();
        let Some(pty) = ptys.iter_mut().find(|pty| pty.id == id) else { return false };
        let changed = pty.rows != rows || pty.cols != cols;
        pty.rows = rows;
        pty.cols = cols;
        (changed, pty.dynamic.as_ref().map(|state| state.foreground().unwrap_or(0)))
    };
    match group {
        _ if !changed => {}
        // Programs in a terminal of tmux belong to it by their session only.
        Some(group) => crate::task::scheduler::send_terminal_signal(0, group, crate::ipc::signal::SIGWINCH),
        None => {
            let _ = crate::task::scheduler::send_signal_to_pty(id, crate::ipc::signal::SIGWINCH);
        }
    }
    true
}

pub fn set_winsize_by_input_pipe(input_pipe: u32, rows: u16, cols: u16) -> bool {
    if input_pipe == 0 || rows == 0 || cols == 0 {
        return false;
    }
    let (id, changed) = {
        let mut ptys = PTYS.lock();
        if let Some(pty) = ptys.iter_mut().find(|pty| pty.input_pipe == input_pipe) {
            let changed = pty.rows != rows || pty.cols != cols;
            pty.rows = rows;
            pty.cols = cols;
            (pty.id, changed)
        } else {
            return false;
        }
    };
    if changed {
        let _ = crate::task::scheduler::send_signal_to_pty(id, crate::ipc::signal::SIGWINCH);
    }
    true
}

/// Called by the named-pipe layer when a terminal master writes input bytes.
///
/// This makes PTY echo and canonical editing happen at input time, just like a
/// real terminal driver.  Previously the input pipe was only pumped when the
/// slave process called `read()`, so interactive echo could be delayed until the
/// next completed line.
pub fn notify_input_pipe_written(input_pipe: u32) {
    if input_pipe == 0 {
        return;
    }

    check_keys(|pty| pty.input_pipe == input_pipe);
    let typed = {
        let mut ptys = PTYS.lock();
        // Each pipe is the input of one terminal.
        let Some(pty) = ptys.iter_mut().find(|pty| pty.input_pipe == input_pipe) else { return };
        pty.pump_master_input();
        pty.take_typed()
    };
    typed.send();
}

pub fn read_slave(id: u32, buf: &mut [u8], blocking: bool) -> u32 {
    if buf.is_empty() {
        return 0;
    }

    check_keys(|pty| pty.id == id);
    loop {
        let (n, ended, typed) = {
            let mut ptys = PTYS.lock();
            let Some(pty) = ptys.iter_mut().find(|pty| pty.id == id) else {
                return 0;
            };
            pty.pump_master_input();
            let n = pty.copy_ready(buf);
            let ended = n == 0 && (pty.closed || pty.only_shows() || core::mem::take(&mut pty.eof));
            (n, ended, pty.take_typed())
        };
        typed.send();

        if n != 0 || ended {
            return n;
        }
        if !blocking || crate::task::scheduler::user_retirement_requested() {
            return EAGAIN_SENTINEL;
        }
        if crate::task::scheduler::current_thread_abi().is_linux()
            && crate::task::scheduler::current_signal_interrupts_io()
        {
            return INTERRUPTED;
        }

        let wake_at = crate::arch::hal::timer_current_ticks().wrapping_add(1);
        crate::task::scheduler::sleep_until(wake_at);
    }
}

pub fn bytes_available(id: u32) -> u32 {
    let (n, typed) = {
        let mut ptys = PTYS.lock();
        let Some(pty) = ptys.iter_mut().find(|pty| pty.id == id) else {
            return 0;
        };
        pty.pump_master_input();
        (pty.read_buf.len().min(u32::MAX as usize) as u32, pty.take_typed())
    };
    typed.send();
    n
}

/// Whether a read returns at once, also because the input has ended.
pub fn readable(id: u32) -> bool {
    input_state(id).0
}

/// The same with a number that changes with everything that arrives. Whoever
/// waits only for new input would miss a key typed since the last read.
pub fn input_state(id: u32) -> (bool, u64) {
    let (state, typed) = {
        let mut ptys = PTYS.lock();
        let Some(pty) = ptys.iter_mut().find(|pty| pty.id == id) else {
            return (true, 0);
        };
        pty.pump_master_input();
        let ready = !pty.read_buf.is_empty() || pty.eof || pty.closed || pty.only_shows();
        ((ready, pty.arrived), pty.take_typed())
    };
    typed.send();
    state
}

pub fn write_slave(id: u32, data: &[u8]) -> u32 {
    if data.is_empty() {
        return 0;
    }
    if id == HIDDEN {
        return data.len() as u32;
    }

    let output_pipe = {
        let ptys = PTYS.lock();
        let Some(pty) = ptys.iter().find(|pty| pty.id == id) else {
            return u32::MAX;
        };
        pty.output_pipe
    };

    let termios = get_termios(id).unwrap_or_else(Termios::default);
    let mut out = Vec::with_capacity(data.len().saturating_mul(2).min(4096));
    for &byte in data {
        if byte == b'\n' && (termios.oflag & (OPOST | ONLCR)) == (OPOST | ONLCR) {
            out.push(b'\r');
            out.push(b'\n');
        } else {
            out.push(byte);
        }
        if out.len() >= 4096 {
            crate::ipc::pipe::write_all(output_pipe, &out, false);
            out.clear();
        }
    }
    if !out.is_empty() {
        crate::ipc::pipe::write_all(output_pipe, &out, false);
    }
    data.len() as u32
}

impl Pty {
    /// See `create_errors`.
    fn only_shows(&self) -> bool {
        self.input_pipe == 0 && self.dynamic.is_none()
    }

    fn copy_ready(&mut self, buf: &mut [u8]) -> u32 {
        let n = self.read_buf.len().min(buf.len());
        for dst in buf.iter_mut().take(n) {
            *dst = self.read_buf.pop_front().unwrap_or(0);
        }
        n as u32
    }

    fn lflag(&self) -> u32 {
        let off = if self.keys_for.is_some() { ICANON | ECHO } else { 0 };
        let signals = if self.native_keys() { ISIG } else { 0 };
        self.termios.lflag & !(off | signals)
    }

    fn pump_master_input(&mut self) {
        let mut tmp = [0u8; 256];
        loop {
            let n = crate::ipc::pipe::read(self.input_pipe, &mut tmp);
            if n == 0 || n == u32::MAX {
                break;
            }
            for &byte in &tmp[..n as usize] {
                let before = (self.read_buf.len(), self.eof);
                self.accept_input_byte(byte);
                self.arrived += (self.read_buf.len() > before.0 || self.eof != before.1) as u64;
            }
        }
    }

    fn accept_input_byte(&mut self, mut byte: u8) {
        if byte == b'\r' && (self.termios.iflag & ICRNL) != 0 {
            byte = b'\n';
        }
        if self.accept_signal(byte) {
            return;
        }

        if self.lflag() & ICANON != 0 {
            match byte {
                byte if byte != 0 && byte == self.termios.cc[4] => {
                    if self.line_buf.is_empty() {
                        self.eof = true;
                    } else {
                        self.read_buf.extend(self.line_buf.drain(..));
                    }
                }
                0x08 | 0x7f => {
                    if self.line_buf.pop().is_some() && self.lflag() & ECHO != 0 {
                        self.echo(b"\x08 \x08");
                    }
                }
                b'\n' => {
                    self.line_buf.push(b'\n');
                    if self.lflag() & ECHO != 0 {
                        self.echo(b"\r\n");
                    }
                    self.read_buf.extend(self.line_buf.drain(..));
                }
                byte => {
                    self.line_buf.push(byte);
                    if self.lflag() & ECHO != 0 {
                        self.echo(&[byte]);
                    }
                }
            }
        } else {
            self.read_buf.push_back(byte);
            if self.lflag() & ECHO != 0 {
                self.echo(&[byte]);
            }
        }
    }

    /// Ctrl+C, Ctrl+\ and Ctrl+Z, unless the program reads them itself.
    fn accept_signal(&mut self, byte: u8) -> bool {
        use crate::ipc::signal::{SIGINT, SIGQUIT, SIGTSTP};
        let cc = self.termios.cc;
        let interrupts_windows = byte == 3 && self.interrupts_windows();
        if interrupts_windows {
            self.typed_windows = true;
            self.line_buf.clear();
            self.read_buf.clear();
            if self.lflag() & ECHO != 0 {
                self.echo(b"^C");
            }
            // Linux programs beside them get their signal below.
            if self.signals && self.termios.lflag & ISIG != 0 && cc[0] == byte {
                self.typed_signals |= 1 << SIGINT;
            }
            return true;
        }
        if !self.signals || self.lflag() & ISIG == 0 || byte == 0 {
            return false;
        }
        let Some((_, sig)) = [(cc[0], SIGINT), (cc[1], SIGQUIT), (cc[10], SIGTSTP)]
            .into_iter().find(|(key, _)| *key == byte)
        else { return false };
        self.typed_signals |= 1 << sig;
        if self.termios.lflag & NOFLSH == 0 {
            self.line_buf.clear();
            self.read_buf.clear();
        }
        if self.termios.lflag & (ECHO | ECHOCTL) == ECHO | ECHOCTL && byte < 32 {
            self.echo(&[b'^', byte + b'@']);
        }
        true
    }

    /// A program of anyOS reads single keys, and Ctrl+C is one of them.
    fn native_keys(&self) -> bool {
        self.keys_for.is_some_and(|tid| self.windows.iter().all(|(pid, _)| *pid != tid))
    }

    /// Ctrl+C is an event for the Windows programs, unless one of them or
    /// another program reads it as a key.
    fn interrupts_windows(&self) -> bool {
        let linux = self.signals && self.termios.lflag & ISIG == 0;
        !self.windows.is_empty() && !self.native_keys() && !linux && self.windows.iter().all(|(_, keys)| !keys)
    }

    fn windows_programs(&self) -> Vec<u32> {
        self.windows.iter().map(|(pid, _)| *pid).collect()
    }

    fn take_typed(&mut self) -> Typed {
        let windows = if core::mem::take(&mut self.typed_windows) { self.windows_programs() } else { Vec::new() };
        let (pty, group) = match self.dynamic.as_ref() {
            Some(state) => (0, state.foreground().unwrap_or(0)),
            None => (self.id, self.foreground),
        };
        Typed { pty, group, signals: core::mem::take(&mut self.typed_signals), windows }
    }

    fn echo(&mut self, bytes: &[u8]) {
        if let Some(state) = self.dynamic.as_mut() {
            state.output.extend(bytes);
            return;
        }
        let _ = crate::ipc::pipe::write_no_pty_notify(self.output_pipe, bytes);
    }
}
