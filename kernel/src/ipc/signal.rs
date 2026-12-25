//! POSIX-style process signals with bitmask-based pending/blocked tracking.
//!
//! Native signals use bits 1..=31. Linux adds the real-time signals 32..=64,
//! where signal 64 occupies the otherwise unused bit zero. Real-time signals
//! queue: each instance arrives on its own, in the order of sending.
//! Each thread has a [`SignalState`] with pending/blocked bitmasks and a handler table.
//!
//! Handler types:
//! - `SIG_DFL` (0): default action (terminate for most, ignore for SIGCHLD/SIGURG)
//! - `SIG_IGN` (1): ignore the signal
//! - Any other value: user-space handler address (delivered via signal trampoline)

/// Standard POSIX signal numbers (Linux i386 ABI).
pub const SIGHUP: u32 = 1;
pub const SIGINT: u32 = 2;
pub const SIGQUIT: u32 = 3;
pub const SIGILL: u32 = 4;
pub const SIGTRAP: u32 = 5;
pub const SIGABRT: u32 = 6;
pub const SIGBUS: u32 = 7;
pub const SIGFPE: u32 = 8;
pub const SIGKILL: u32 = 9;
pub const SIGUSR1: u32 = 10;
pub const SIGSEGV: u32 = 11;
pub const SIGUSR2: u32 = 12;
pub const SIGPIPE: u32 = 13;
pub const SIGALRM: u32 = 14;
pub const SIGTERM: u32 = 15;
pub const SIGCHLD: u32 = 17;
pub const SIGCONT: u32 = 18;
pub const SIGSTOP: u32 = 19;
pub const SIGTSTP: u32 = 20;
pub const SIGTTIN: u32 = 21;
pub const SIGTTOU: u32 = 22;
pub const SIGURG: u32 = 23;
pub const SIGWINCH: u32 = 28;

/// Sentinel value meaning "default action" (matches libc SIG_DFL = 0).
pub const SIG_DFL: u64 = 0;
/// Sentinel value meaning "ignore this signal" (matches libc SIG_IGN = 1).
pub const SIG_IGN: u64 = 1;

#[derive(Clone, Copy)]
pub struct SignalInfo {
    pub code: i32,
    pub pid: u32,
    pub uid: u32,
    pub status: u32,
    /// Linux sigval, see `has_value`. With SI_TIMER `pid` holds the timer ID
    /// and `uid` the number of overruns, as in the union of siginfo_t.
    pub value: u64,
}

/// Linux si_code of a signal sent by a timer_create timer.
pub const SI_TIMER: i32 = -2;
/// Linux si_code of a signal sent to one thread.
pub const SI_TKILL: i32 = -6;

/// The mask bit of a signal.
pub const fn signal_bit(sig: u32) -> u64 {
    1u64.rotate_left(sig)
}

impl SignalInfo {
    pub const fn empty() -> Self {
        Self {
            code: 0,
            pid: 0,
            uid: 0,
            status: 0,
            value: 0,
        }
    }

    /// Codes below zero come from sigqueue or a timer and carry a value.
    pub fn has_value(&self) -> bool {
        self.code < 0 && self.code != SI_TKILL
    }
}

/// Real-time signals that one thread can hold (_POSIX_SIGQUEUE_MAX). The queue
/// is part of the thread, as signals are sent with the scheduler locked.
const QUEUE: usize = 32;

#[derive(Clone, Copy)]
struct Queued {
    sig: u32,
    private: bool,
    info: SignalInfo,
}

/// Signal sets of a thread for /proc, bit 0 is signal 1.
pub struct SignalSets {
    pub private: u64,
    pub shared: u64,
    pub blocked: u64,
    pub ignored: u64,
    pub caught: u64,
}

/// Per-process signal state: pending mask, blocked mask, and handler table.
///
/// Handler values: 0 = SIG_DFL, 1 = SIG_IGN, >1 = user-space function address.
#[derive(Clone)]
pub struct SignalState {
    /// Threads with CLONE_SIGHAND share actions inside one address space.
    /// A clone with private dispositions starts its own group.
    pub disposition_group: u32,
    /// Bitmask of signals that have been sent but not yet delivered.
    pending: u64,
    // Linux SI_TKILL coalesces independently from process signals.
    private_pending: u64,
    private_infos: [SignalInfo; 32],
    /// Records of the pending real-time signals, oldest first.
    queue: [Queued; QUEUE],
    queued: usize,
    // Keep handler metadata stable if a new signal arrives after dequeue.
    delivered: (u32, SignalInfo),
    /// Per-thread Linux sigaltstack (base, length). A zero length disables it.
    pub altstack: (u64, u64),
    /// Bitmask of signals that are currently blocked from delivery.
    pub blocked: u64,
    /// Mask to restore on return from an interrupted Linux masked wait.
    pub wait_restore_mask: Option<u64>,
    /// Handler address for each signal (0=SIG_DFL, 1=SIG_IGN, else user addr).
    pub handlers: [u64; 65],
    /// Per-signal action flags, as passed by Linux rt_sigaction.
    pub flags: [u64; 65],
    /// Per-signal restorer address for SA_RESTORER-style Linux handlers.
    pub restorers: [u64; 65],
    /// Per-signal handler mask.
    pub masks: [u64; 65],
    /// Siginfo payload of each pending classic signal.
    pub infos: [SignalInfo; 32],
    /// Count new arrivals per signal so epoll can distinguish a drain
    /// and refill between waits, without counting unrelated signals.
    pub arrivals: [u32; 64],
}

impl SignalState {
    /// Create a new signal state with default handlers and nothing pending/blocked.
    pub const fn new() -> Self {
        SignalState {
            disposition_group: 0,
            pending: 0,
            private_pending: 0,
            private_infos: [SignalInfo::empty(); 32],
            queue: [Queued { sig: 0, private: false, info: SignalInfo::empty() }; QUEUE],
            queued: 0,
            delivered: (0, SignalInfo::empty()),
            altstack: (0, 0),
            blocked: 0,
            wait_restore_mask: None,
            handlers: [SIG_DFL; 65],
            flags: [0; 65],
            restorers: [0; 65],
            masks: [0; 65],
            infos: [SignalInfo::empty(); 32],
            arrivals: [0; 64],
        }
    }

    /// Mark a signal as pending. SIGKILL and SIGSTOP cannot be blocked.
    pub fn send(&mut self, sig: u32) {
        self.send_with_info(sig, SignalInfo::empty());
    }

    pub fn pending(&self) -> u64 {
        self.pending | self.private_pending
    }

    /// The sets as /proc shows them, where bit 0 is signal 1.
    pub fn sets(&self) -> SignalSets {
        let handled = |want: fn(u64) -> bool| (1..=64u32)
            .filter(|&sig| want(self.handlers[sig as usize]))
            .fold(0, |set, sig| set | 1u64 << (sig - 1));
        SignalSets {
            private: self.private_pending.rotate_right(1),
            shared: self.pending.rotate_right(1),
            blocked: self.blocked.rotate_right(1),
            ignored: handled(|h| h == 1),
            caught: handled(|h| h > 1),
        }
    }

    /// The queued signal that keeps a Linux timer from queueing its own. Timers
    /// share a classic signal. Of a real-time signal each timer has its own.
    pub fn timer_blocker(&mut self, sig: u32, timer: SignalInfo) -> Option<&mut SignalInfo> {
        if sig < 32 {
            let pending = self.pending & signal_bit(sig) != 0;
            return pending.then_some(&mut self.infos[sig as usize]);
        }
        let own = |q: &Queued| q.sig == sig && q.info.code == timer.code && q.info.pid == timer.pid;
        let queue = &mut self.queue[..self.queued];
        let at = queue.iter().position(own).or((queue.len() == QUEUE).then_some(0))?;
        Some(&mut queue[at].info)
    }

    pub fn clear_pending(&mut self, mask: u64) {
        self.pending &= !mask;
        self.private_pending &= !mask;
        let mut kept = 0;
        for i in 0..self.queued {
            if signal_bit(self.queue[i].sig) & mask == 0 {
                self.queue[kept] = self.queue[i];
                kept += 1;
            }
        }
        self.queued = kept;
    }

    pub fn send_with_info(&mut self, sig: u32, info: SignalInfo) {
        self.enqueue(sig, info, false);
    }

    /// Returns false if the queue of real-time signals is full.
    pub fn enqueue(&mut self, sig: u32, info: SignalInfo, linux: bool) -> bool {
        if !(1..32).contains(&sig) && !(linux && (32..=64).contains(&sig)) {
            return true;
        }
        let bit = signal_bit(sig);
        let private = linux && info.code == SI_TKILL;
        let arrivals = &mut self.arrivals[(sig % 64) as usize];
        let pending = if private { &mut self.private_pending } else { &mut self.pending };
        if sig >= 32 {
            if self.queued < QUEUE {
                self.queue[self.queued] = Queued { sig, private, info };
                self.queued += 1;
            } else if info.code != 0 {
                return false;
            }
            // Like Linux, kill() succeeds without room for its record.
            *pending |= bit;
            *arrivals = arrivals.wrapping_add(1);
            return true;
        }
        if *pending & bit == 0 {
            *arrivals = arrivals.wrapping_add(1);
        } else if linux {
            // Preserve the first sender and status within this queue.
            return true;
        }
        *pending |= bit;
        let infos = if private { &mut self.private_infos } else { &mut self.infos };
        infos[sig as usize] = info;
        true
    }

    /// Linux checks the private queue first, then the process queue.
    /// Each queue independently selects its lowest eligible number.
    pub fn take_matching(&mut self, mask: u64) -> Option<(u32, SignalInfo)> {
        let private = self.private_pending & mask != 0;
        let (pending, infos) = if private {
            (&mut self.private_pending, &self.private_infos)
        } else {
            (&mut self.pending, &self.infos)
        };
        let eligible = *pending & mask;
        if eligible == 0 {
            return None;
        }
        // Select in Linux numbering so signal 64 follows all others.
        let sig = eligible.rotate_right(1).trailing_zeros() + 1;
        if sig < 32 {
            *pending &= !signal_bit(sig);
            return Some((sig, infos[sig as usize]));
        }
        let matches = |q: &Queued| q.sig == sig && q.private == private;
        let mut info = SignalInfo::empty();
        if let Some(i) = self.queue[..self.queued].iter().position(matches) {
            info = self.queue[i].info;
            self.queue.copy_within(i + 1..self.queued, i);
            self.queued -= 1;
        }
        if !self.queue[..self.queued].iter().any(matches) {
            *pending &= !signal_bit(sig);
        }
        Some((sig, info))
    }

    pub fn dequeue(&mut self) -> Option<u32> {
        let mask = !self.blocked | (1 << SIGKILL) | (1 << SIGSTOP);
        self.delivered = self.take_matching(mask)?;
        Some(self.delivered.0)
    }

    /// Check if there are any pending, unblocked signals.
    pub fn has_pending(&self) -> bool {
        let effective_blocked = self.blocked & !((1 << SIGKILL) | (1 << SIGSTOP));
        (self.pending() & !effective_blocked) != 0
    }

    /// Only deliverable, non-ignored signals can interrupt a pipe wait.
    /// In particular, default SIGCHLD must not break a parent's read().
    pub fn interrupts_io(&self) -> bool {
        let mut pending = self.pending() & (!self.blocked | (1 << SIGKILL) | (1 << SIGSTOP));
        while pending != 0 {
            let sig = (pending.trailing_zeros().wrapping_sub(1) & 63) + 1;
            pending &= pending - 1;
            match self.get_handler(sig) {
                SIG_IGN => continue,
                SIG_DFL if Self::default_is_ignore(sig) => continue,
                _ => return true,
            }
        }
        false
    }

    /// Set handler for a signal. Returns the old handler. SIGKILL/SIGSTOP cannot be caught.
    pub fn set_handler(&mut self, sig: u32, handler: u64) -> u64 {
        if sig == 0 || sig >= 32 || sig == SIGKILL || sig == SIGSTOP {
            return SIG_DFL;
        }
        let old = self.handlers[sig as usize];
        self.handlers[sig as usize] = handler;
        self.flags[sig as usize] = 0;
        self.restorers[sig as usize] = 0;
        self.masks[sig as usize] = 0;
        old
    }

    /// Set full signal action. Returns old handler, flags, restorer, and mask.
    pub fn set_action(
        &mut self,
        sig: u32,
        handler: u64,
        flags: u64,
        restorer: u64,
        mask: u64,
    ) -> (u64, u64, u64, u64) {
        if sig == 0 || sig > 64 || sig == SIGKILL || sig == SIGSTOP {
            return (SIG_DFL, 0, 0, 0);
        }
        let idx = sig as usize;
        let old = (
            self.handlers[idx],
            self.flags[idx],
            self.restorers[idx],
            self.masks[idx],
        );
        self.handlers[idx] = handler;
        self.flags[idx] = flags;
        self.restorers[idx] = restorer;
        self.masks[idx] = mask;
        old
    }

    /// Get handler for a signal.
    pub fn get_handler(&self, sig: u32) -> u64 {
        if sig > 64 {
            SIG_DFL
        } else {
            self.handlers[sig as usize]
        }
    }

    /// Get full signal action: handler, flags, restorer, mask.
    pub fn get_action(&self, sig: u32) -> (u64, u64, u64, u64) {
        if sig > 64 {
            (SIG_DFL, 0, 0, 0)
        } else {
            let idx = sig as usize;
            (
                self.handlers[idx],
                self.flags[idx],
                self.restorers[idx],
                self.masks[idx],
            )
        }
    }

    pub fn get_info(&self, sig: u32) -> SignalInfo {
        if sig == self.delivered.0 {
            self.delivered.1
        } else {
            SignalInfo::empty()
        }
    }

    /// Reset caught signal handlers for execve().
    ///
    /// POSIX/Linux exec preserves ignored dispositions and the blocked mask, but
    /// handlers pointing into the old program image must become SIG_DFL.
    pub fn reset_caught_for_exec(&mut self) {
        self.altstack = (0, 0);
        for sig in 1..self.handlers.len() {
            let handler = self.handlers[sig];
            if handler != SIG_DFL && handler != SIG_IGN {
                self.handlers[sig] = SIG_DFL;
                self.flags[sig] = 0;
                self.restorers[sig] = 0;
                self.masks[sig] = 0;
            }
        }
    }

    /// Returns true if the default action for this signal is to terminate the process.
    pub fn default_is_terminate(sig: u32) -> bool {
        matches!(
            sig,
            SIGHUP
                | SIGINT
                | SIGQUIT
                | SIGILL
                | SIGTRAP
                | SIGABRT
                | SIGBUS
                | SIGFPE
                | SIGKILL
                | SIGUSR1
                | SIGSEGV
                | SIGUSR2
                | SIGPIPE
                | SIGALRM
                | SIGTERM
                // STKFLT, XCPU, XFSZ, VTALRM, PROF, IO, PWR, SYS, real-time signals
                | 16 | 24..=27 | 29..=64
        )
    }

    /// Returns true if the default action for this signal is to ignore it.
    pub fn default_is_ignore(sig: u32) -> bool {
        matches!(sig, SIGCHLD | SIGCONT | SIGURG | SIGWINCH)
    }

    /// Returns true if the default action for this signal is to stop the process.
    pub fn default_is_stop(sig: u32) -> bool {
        matches!(sig, SIGTSTP | SIGSTOP | SIGTTIN | SIGTTOU)
    }
}
