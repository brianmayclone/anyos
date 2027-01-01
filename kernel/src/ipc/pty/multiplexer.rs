//! Unix98 master/slave endpoints using the native terminal line discipline.
//! Each installed descriptor or queued SCM_RIGHTS reference owns one end.
//! The master keeps the slave name alive. Unlocking it never grants access
//! to another native user.

use super::*;

const LIMIT: usize = 64;
const CAPACITY: usize = 16 * 1024;
const LINE: usize = 4096;

/// Stable filesystem identity and mount defaults. Kernel endpoints keep
/// their global IDs across detach. Only names are local to the mount.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Instance {
    pub dev: u32,
    pub gid: Option<u16>,
    pub mode: u16,
    pub ptmxmode: u16,
}

impl Instance {
    pub const DEFAULT: Self = Self {
        dev: 0,
        gid: None,
        mode: 0o600,
        ptmxmode: 0o666,
    };

    pub fn lookup(self, number: u32) -> Option<u32> {
        PTYS.lock().iter().find_map(|p| {
            let state = p.dynamic.as_ref()?;
            (state.instance.dev == self.dev && state.number == number && state.masters > 0)
                .then_some(p.id)
        })
    }

    pub fn busy(self) -> bool {
        PTYS.lock().iter().any(|p| {
            p.dynamic
                .as_ref()
                .is_some_and(|s| s.instance.dev == self.dev)
        })
    }

    pub fn entries(self) -> Vec<(u32, u16, u16, u16)> {
        let mut entries = Vec::with_capacity(LIMIT);
        for state in PTYS.lock().iter().filter_map(|p| p.dynamic.as_ref()) {
            if state.instance.dev == self.dev && state.masters > 0 {
                entries.push((state.number, state.uid, state.gid, state.instance.mode));
            }
        }
        entries
    }
}

pub(super) struct State {
    instance: Instance,
    number: u32,
    pub(super) output: VecDeque<u8>,
    uid: u16,
    gid: u16,
    masters: u32,
    slaves: u32,
    opened: bool,
    locked: bool,
    eof: bool,
    // Unix98 packet mode belongs to the master, including all its copies.
    packet: bool,
    control: u8,
    /// Successful transfers of both ends, for edge-triggered pollers.
    writes: u64,
    reads: u32,
    // Native session and foreground process group IDs. The master owns
    // the lifetime of the controlling terminal, independent of slave fds.
    controlling: Option<(u32, u32)>,
}

impl State {
    pub(super) fn foreground(&self) -> Option<u32> {
        self.controlling.map(|(_, group)| group)
    }

    pub(super) fn termios_changed(&mut self, before: &Termios, after: &Termios) {
        if !self.packet {
            return;
        }
        let flow = |t: &Termios| t.iflag & 0x400 != 0 && t.cc[8] == 17 && t.cc[9] == 19;
        if flow(before) != flow(after) {
            // DOSTOP/NOSTOP supersede the previous flow control state.
            self.control = (self.control & !0x30) | if flow(after) { 0x20 } else { 0x10 };
        }
        if (before.lflag | after.lflag) & 0x10000 != 0 {
            self.control |= 0x40; // TIOCPKT_IOCTL for EXTPROC.
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Endpoint {
    pub id: u32,
    pub master: bool,
    pub access: u8,
}

#[derive(Debug)]
pub(crate) enum Error {
    Missing,
    Access,
    Locked,
    Exhausted,
    WouldBlock,
    Hangup,
}

impl Endpoint {
    pub(crate) fn create(
        instance: Instance,
        uid: u16,
        gid: u16,
        access: u8,
    ) -> Result<Self, Error> {
        let mut read_buf = VecDeque::new();
        let mut line_buf = Vec::new();
        let mut output = VecDeque::new();
        read_buf
            .try_reserve_exact(CAPACITY)
            .map_err(|_| Error::Exhausted)?;
        line_buf
            .try_reserve_exact(LINE)
            .map_err(|_| Error::Exhausted)?;
        output
            .try_reserve_exact(CAPACITY)
            .map_err(|_| Error::Exhausted)?;
        let mut ptys = PTYS.lock();
        if ptys.iter().filter(|p| p.dynamic.is_some()).count() >= LIMIT {
            return Err(Error::Exhausted);
        }
        let id = NEXT_PTY_ID
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |v| v.checked_add(1))
            .map_err(|_| Error::Exhausted)?;
        let number = if instance.dev == 0 {
            id
        } else {
            (0..LIMIT as u32)
                .find(|n| {
                    !ptys.iter().any(|p| {
                        p.dynamic
                            .as_ref()
                            .is_some_and(|s| s.instance.dev == instance.dev && s.number == *n)
                    })
                })
                .ok_or(Error::Exhausted)?
        };
        ptys.try_reserve(1).map_err(|_| Error::Exhausted)?;
        ptys.push(Pty {
            id,
            input_pipe: 0,
            output_pipe: 0,
            termios: Termios::default(),
            rows: 25,
            cols: 80,
            read_buf,
            arrived: 0,
            line_buf,
            foreground: 0,
            signals: true,
            typed_signals: 0,
            eof: false,
            closed: false,
            keys_for: None,
            windows: Vec::new(),
            typed_windows: false,
            master: 0,
            redirected: 0,
            unshown: false,
            dynamic: Some(State {
                output,
                uid,
                gid: instance.gid.unwrap_or(gid),
                instance,
                number,
                masters: 1,
                slaves: 0,
                opened: false,
                locked: true,
                eof: false,
                packet: false,
                control: 0,
                writes: 0,
                reads: 0,
                controlling: None,
            }),
        });
        Ok(Self {
            id,
            master: true,
            access,
        })
    }

    pub(crate) fn open(id: u32, uid: u16, group: u16, member: bool, access: u8) -> Result<Self, Error> {
        let mut ptys = PTYS.lock();
        let state = ptys
            .iter_mut()
            .find(|p| p.id == id)
            .and_then(|p| p.dynamic.as_mut())
            .filter(|s| s.masters != 0)
            .ok_or(Error::Missing)?;
        // The membership check was made outside PTYS. If the group
        // changed, neither the group nor the other bits can be trusted.
        if group != state.gid {
            return Err(Error::WouldBlock);
        }
        let wanted = match access {
            0 => 4,
            1 => 2,
            _ => 6,
        };
        let shift = if uid == state.uid {
            6
        } else if member {
            3
        } else {
            0
        };
        if uid != 0 && (state.instance.mode >> shift) & wanted != wanted {
            return Err(Error::Access);
        }
        if state.locked {
            return Err(Error::Locked);
        }
        state.slaves = state.slaves.checked_add(1).ok_or(Error::Exhausted)?;
        state.opened = true;
        Ok(Self {
            id,
            master: false,
            access,
        })
    }

    pub(crate) fn owner(id: u32, by_path: bool) -> Option<(u16, u16, Instance, u32)> {
        let ptys = PTYS.lock();
        let state = ptys.iter().find(|p| p.id == id)?.dynamic.as_ref()?;
        (!by_path || state.masters != 0).then_some((
            state.uid,
            state.gid,
            state.instance,
            state.number,
        ))
    }

    /// Recheck the snapshot after permission checks outside PTYS.
    /// A closed master removes its slave name, even with live slave fds.
    pub(crate) fn update_slave(id: u32, old: (u16, u16, u16), new: (u16, u16, u16)) -> Option<bool> {
        let mut ptys = PTYS.lock();
        let state = ptys.iter_mut().find(|p| p.id == id)?.dynamic.as_mut()?;
        if state.masters == 0 {
            return None;
        }
        if (state.uid, state.gid, state.instance.mode) != old {
            return Some(false);
        }
        // Each endpoint has a copy of the mount defaults.
        (state.uid, state.gid, state.instance.mode) = new;
        Some(true)
    }

    pub(crate) fn controlling(sid: u32) -> Option<(u32, u32)> {
        PTYS.lock().iter().find_map(|p| {
            let state = p.dynamic.as_ref()?;
            let (owner, group) = state.controlling?;
            (state.masters > 0 && sid == owner).then_some((p.id, group))
        })
    }

    pub(crate) fn claim(self, sid: u32, pgid: u32) -> bool {
        let mut ptys = PTYS.lock();
        if self.master || sid == 0 || ptys.iter().any(|p| {
            p.id != self.id && p.dynamic.as_ref().is_some_and(|s| {
                s.masters != 0 && s.controlling.is_some_and(|(owner, _)| owner == sid)
            })
        }) {
            return false;
        }
        let Some(state) = ptys.iter_mut().find(|p| p.id == self.id)
            .and_then(|p| p.dynamic.as_mut()).filter(|s| s.masters != 0)
        else { return false };
        if let Some((owner, _)) = state.controlling {
            return owner == sid;
        }
        state.controlling = Some((sid, pgid));
        true
    }

    pub(crate) fn foreground(self, sid: u32, pgid: u32) -> bool {
        let mut ptys = PTYS.lock();
        let Some(state) = ptys.iter_mut().find(|p| p.id == self.id)
            .and_then(|p| p.dynamic.as_mut()).filter(|s| s.masters != 0)
        else { return false };
        if !state.controlling.is_some_and(|(owner, _)| owner == sid) {
            return false;
        }
        state.controlling = Some((sid, pgid));
        true
    }

    pub(crate) fn incref(self) -> bool {
        let mut ptys = PTYS.lock();
        let Some(s) = ptys
            .iter_mut()
            .find(|p| p.id == self.id)
            .and_then(|p| p.dynamic.as_mut())
        else {
            return false;
        };
        let count = if self.master {
            &mut s.masters
        } else {
            &mut s.slaves
        };
        if *count == 0 || *count == u32::MAX {
            return false;
        }
        *count += 1;
        true
    }

    pub(crate) fn decref(self) {
        let mut ptys = PTYS.lock();
        let Some(i) = ptys.iter().position(|p| p.id == self.id) else {
            return;
        };
        let Some(s) = ptys[i].dynamic.as_mut() else {
            return;
        };
        let count = if self.master {
            &mut s.masters
        } else {
            &mut s.slaves
        };
        *count = count.saturating_sub(1);
        if s.masters == 0 && s.slaves == 0 {
            let removed = ptys.swap_remove(i);
            drop(ptys);
            drop(removed);
        }
    }

    pub(crate) fn lock(self, set: Option<bool>) -> Option<bool> {
        if !self.master {
            return None;
        }
        let mut ptys = PTYS.lock();
        let s = ptys
            .iter_mut()
            .find(|p| p.id == self.id)?
            .dynamic
            .as_mut()?;
        if let Some(value) = set {
            s.locked = value;
        }
        Some(s.locked)
    }

    pub(crate) fn packet(self, setting: Option<bool>) -> Option<bool> {
        if !self.master {
            return None;
        }
        let mut ptys = PTYS.lock();
        let s = ptys.iter_mut().find(|p| p.id == self.id)?.dynamic.as_mut()?;
        if let Some(enable) = setting {
            if s.packet != enable {
                s.control = 0;
                s.packet = enable;
            }
        }
        Some(s.packet)
    }

    pub(crate) fn status(self) -> Option<(usize, bool, bool, bool, bool)> {
        let ptys = PTYS.lock();
        let p = ptys.iter().find(|p| p.id == self.id)?;
        let s = p.dynamic.as_ref()?;
        if self.master {
            let n = s.output.len();
            let control = s.packet && s.control != 0;
            Some((n, n != 0 || control, p.accepts_input(), s.opened && s.slaves == 0, control))
        } else {
            let n = p.read_buf.len();
            Some((
                n,
                n != 0 || s.eof,
                s.output.len() + 2 <= CAPACITY,
                s.masters == 0,
                false,
            ))
        }
    }

    /// Values that change with every write and every read. Read them before
    /// the status itself.
    pub(crate) fn sequence(self) -> (u64, u32) {
        let ptys = PTYS.lock();
        let state = ptys.iter().find(|p| p.id == self.id).and_then(|p| p.dynamic.as_ref());
        state.map_or((0, 0), |s| (s.writes, s.reads))
    }

    pub(crate) fn read(self, buf: &mut [u8]) -> Result<usize, Error> {
        let mut ptys = PTYS.lock();
        let p = ptys
            .iter_mut()
            .find(|p| p.id == self.id)
            .ok_or(Error::Missing)?;
        let s = p.dynamic.as_mut().ok_or(Error::Missing)?;
        if self.master {
            if buf.is_empty() {
                return Ok(0);
            }
            if s.packet && s.control != 0 {
                buf[0] = core::mem::take(&mut s.control);
                return Ok(1);
            }
            if s.output.is_empty() {
                return Err(if s.opened && s.slaves == 0 {
                    Error::Hangup
                } else {
                    Error::WouldBlock
                });
            }
            // TIOCPKT_DATA is prefixed to each master read, including
            // partial reads. A one-byte read consumes no payload.
            let prefix = usize::from(s.packet);
            if s.packet {
                buf[0] = 0;
            }
            let n = s.output.len().min(buf.len() - prefix);
            s.reads = s.reads.wrapping_add(1);
            for b in &mut buf[prefix..prefix + n] {
                *b = s.output.pop_front().unwrap();
            }
            Ok(prefix + n)
        } else if !p.read_buf.is_empty() {
            s.reads = s.reads.wrapping_add(1);
            let n = if p.termios.lflag & ICANON != 0 {
                p.read_buf
                    .iter()
                    .take(buf.len())
                    .position(|&b| b == b'\n')
                    .map_or(buf.len(), |i| i + 1)
            } else {
                buf.len()
            };
            Ok(p.copy_ready(&mut buf[..n]) as usize)
        } else if s.masters == 0 || s.eof {
            s.eof = false;
            Ok(0)
        } else {
            Err(Error::WouldBlock)
        }
    }

    pub(crate) fn write(self, buf: &[u8]) -> Result<usize, Error> {
        let (result, typed) = self.write_locked(buf)?;
        typed.send();
        Ok(result)
    }

    fn write_locked(self, buf: &[u8]) -> Result<(usize, Typed), Error> {
        let mut ptys = PTYS.lock();
        let p = ptys
            .iter_mut()
            .find(|p| p.id == self.id)
            .ok_or(Error::Missing)?;
        let s = p.dynamic.as_mut().ok_or(Error::Missing)?;
        let mut n = 0;
        if self.master {
            for &b in buf {
                if !p.accepts_input() {
                    break;
                }
                n += 1;
                if p.termios.lflag & ICANON != 0 {
                    if b != 0 && b == p.termios.cc[4] {
                        if p.line_buf.is_empty() {
                            p.dynamic.as_mut().unwrap().eof = true;
                        } else {
                            p.read_buf.extend(p.line_buf.drain(..));
                        }
                        continue;
                    }
                    // Discard excess canonical input until a delimiter.
                    if p.line_buf.len() == LINE - 1
                        && !matches!(b, b'\n' | 8 | 127)
                        && !(b == b'\r' && p.termios.iflag & ICRNL != 0)
                    {
                        continue;
                    }
                }
                p.accept_input_byte(b);
            }
        } else {
            if s.masters == 0 {
                return Err(Error::Hangup);
            }
            for &b in buf {
                let cr = b == b'\n' && p.termios.oflag & (OPOST | ONLCR) == (OPOST | ONLCR);
                if s.output.len() + 1 + cr as usize > CAPACITY {
                    break;
                }
                if cr {
                    s.output.push_back(b'\r');
                }
                s.output.push_back(b);
                n += 1;
            }
        }
        if n == 0 {
            Err(Error::WouldBlock)
        } else {
            if let Some(s) = p.dynamic.as_mut() {
                s.writes += 1;
            }
            Ok((n, p.take_typed()))
        }
    }
}

impl Pty {
    fn accepts_input(&self) -> bool {
        self.dynamic.as_ref().is_some_and(|s| {
            !s.eof
                && self.read_buf.len() + self.line_buf.len() < CAPACITY
                && (self.termios.lflag & ECHO == 0 || s.output.len() + 3 <= CAPACITY)
        })
    }
}
