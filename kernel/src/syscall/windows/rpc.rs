//! Local RPC mailboxes. The kernel owns endpoints, principal information
//! and byte copies. No address or handle from the peer crosses as a pointer.
use super::{current_process_pd, read_wxe_string, security, waits::tell_thread, Spinlock};
use crate::syscall::handlers::helpers::{copy_to_user_bytes, copy_user_bytes};
use crate::task::restriction::{new_loan, Restriction};
use crate::task::scheduler::{current_process_identity, current_thread_credentials, current_thread_uid, current_tid, end_loan, run_thread_as};
use crate::task::users::windows_setup::{manages, serves_machine};
use alloc::{string::String, sync::Arc, vec::Vec};

const LIMIT: usize = 256 * 1024;
const DENIED: u32 = 5;
const INVALID: u32 = 87;
const PENDING: u32 = 997;
const UNAVAILABLE: u32 = 1722;
const BUSY: u32 = 1723;
const FAILED: u32 = 1726;
const NOT_LISTENING: u32 = 1715;
const PORT_CONNECT: u32 = 1;
/// Endpoints of the COM runtime. Programs cannot reserve names of this form,
/// and their own listeners neither see nor stop the calls that arrive here.
const COM_PREFIX: &str = "wxe-com:";
/// SecurityImpersonation
const IMPERSONATION: u8 = 2;

struct Endpoint {
    name: String,
    uid: u16,
    owner: u64,
    policy: security::Policy,
    listening: bool,
    com: bool,
    /// Root or an installation opened it for the machine. A sandbox has the same
    /// number and is not one.
    machine: bool,
}

// Exact layout of the architecture-independent WxePacket header. The
// first 32 bytes contain the syntax ID, opnum, auth service and level.
#[derive(Clone, Copy)]
struct Packet([u8; 48]);
impl Packet {
    fn read(ptr: u64) -> Result<Self, u32> {
        let bytes = copy_user_bytes(ptr, 48, 48).ok_or(INVALID)?;
        Ok(Self(bytes.as_slice().try_into().map_err(|_| INVALID)?))
    }

    fn word(&self, n: usize) -> u32 {
        u32::from_le_bytes(self.0[n..n + 4].try_into().unwrap())
    }

    fn set(&mut self, n: usize, value: u32) {
        self.0[n..n + 4].copy_from_slice(&value.to_le_bytes());
    }

    fn payload(&self, ptr: u64) -> Result<Arc<[u8]>, u32> {
        let n = self.word(32) as usize;
        if n == 0 {
            return Ok(Arc::from([]));
        }
        Ok(Arc::from(copy_user_bytes(ptr, n, LIMIT).ok_or(INVALID)?))
    }
}

#[derive(PartialEq)]
enum Phase {
    Queued,
    Running,
    Replied,
}

struct Call {
    packet: Packet,
    payload: Arc<[u8]>,
    client: u64,
    /// The thread that waits for the answer
    thread: u32,
    server: u64,
    com: bool,
    /// Limits of the calling thread
    limits: Restriction,
    phase: Phase,
    /// Set once a thread of the server ran as the caller
    loan: u64,
}

struct InterfacePolicy {
    server: u64,
    slot: u32,
    policy: security::Policy,
    machine: bool,
}

/// A thread that found no call. It looks again when it is told to.
struct Idle {
    server: u64,
    tid: u32,
    com: bool,
}

struct Bus {
    idle: Vec<Idle>,
    interfaces: Vec<InterfacePolicy>,
    endpoints: Vec<Endpoint>,
    calls: Vec<Call>,
    sequence: u32,
}

static RPC: Spinlock<Bus> = Spinlock::new(Bus {
    idle: Vec::new(),
    interfaces: Vec::new(),
    endpoints: Vec::new(),
    calls: Vec::new(),
    sequence: 0,
});

impl Bus {
    fn next_id(&mut self) -> u32 {
        loop {
            // 0 stands for no call and u32::MAX for one that does not exist.
            self.sequence = (self.sequence.wrapping_add(1) % u32::MAX).max(1);
            if !self
                .calls
                .iter()
                .any(|c| c.packet.word(40) == self.sequence)
            {
                return self.sequence;
            }
        }
    }

    /// The threads to tell about a new call for this server.
    fn take_idle(&mut self, server: u64, com: bool) -> Vec<u32> {
        let mut told = Vec::new();
        self.idle.retain(|i| {
            let named = i.server == server && i.com == com;
            if named {
                told.push(i.tid);
            }
            !named
        });
        told
    }

    /// Answers for a server that goes. Returns the threads that wait for them.
    fn stop(&mut self, pd: u64, exiting: bool) -> Vec<u32> {
        let mut told = Vec::new();
        for call in &mut self.calls {
            if call.server == pd
                && call.phase != Phase::Replied
                && (exiting || (call.phase == Phase::Queued && !call.com))
            {
                call.packet.set(36, FAILED);
                call.packet.set(32, 0);
                call.payload = Arc::from([]);
                call.phase = Phase::Replied;
                told.push(call.thread);
            }
        }
        told
    }
}

pub(super) fn cleanup(pd: u64) {
    let mut bus = RPC.lock();
    bus.interfaces.retain(|i| i.server != pd);
    bus.endpoints.retain(|e| e.owner != pd);
    let mut over = Vec::new();
    bus.calls.retain(|c| {
        if c.client == pd && c.loan != 0 {
            over.push(c.loan);
        }
        c.client != pd
    });
    bus.idle.retain(|i| i.server != pd);
    let clients = bus.stop(pd, true);
    drop(bus);
    over.into_iter().for_each(|loan| end_loan(loan, false));
    clients.into_iter().for_each(tell_thread);
}

/// Run this thread as `who`, a caller whose request this process answers right
/// now. A service gets there with the token of the program that called, and may
/// use another thread for it. The end of the request ends this as well, so the
/// thread that answers one names it in `id`. Otherwise it is 0. Tells whether
/// the thread really has the number of the caller.
pub(super) fn act_for_caller(who: u32, id: u32, more: Restriction, acting: u8) -> Option<bool> {
    let pd = current_process_pd()?;
    // Under the lock, so that the call cannot end in between.
    let mut bus = RPC.lock();
    let mut calls = bus.calls.iter_mut().filter(|c| c.server == pd && c.phase == Phase::Running
        && c.packet.word(44) == who && (id == 0 || c.packet.word(40) == id));
    let call = calls.next()?;
    // The caller can be a sandbox of that user. If it is not clear which one is
    // meant, the thread must not get the rights of the other.
    if calls.any(|other| other.limits != call.limits) {
        return None;
    }
    if call.loan == 0 {
        call.loan = new_loan();
    }
    run_thread_as(who as u16, (who >> 16) as u16, call.limits.with(more), acting, call.loan)
        .then(|| current_thread_uid() == who as u16)
}

/// Whether this process answers a call of an ordinary user that comes from the
/// process with the address space `client`.
pub(super) fn answers(client: u64) -> bool {
    let Some(pd) = current_process_pd() else { return false };
    RPC.lock().calls.iter().any(|c| {
        let (uid, gid) = (c.packet.word(44) as u16, c.packet.word(44) >> 16);
        c.server == pd && c.client == client && c.phase == Phase::Running && uid >= 1000 && gid != 0
    })
}

fn endpoint_name(ptr: u64) -> Result<String, u32> {
    let name = read_wxe_string(ptr, true).ok_or(INVALID)?;
    if name.is_empty()
        || name.encode_utf16().count() > 128
        || name
            .chars()
            .any(|c| c.is_control() || matches!(c, '[' | ']' | ',' | '\\' | '/'))
    {
        return Err(1706);
    }
    Ok(name)
}

/// The endpoint a caller means: one of its own account, or else one of a
/// service of the machine that has an access list. COM classes stay apart.
fn endpoint<'a>(all: &'a [Endpoint], name: &str, uid: u16) -> Result<&'a Endpoint, u32> {
    let named = |e: &&Endpoint| e.name == name;
    all.iter()
        .filter(named)
        .find(|e| e.uid == uid)
        .or_else(|| {
            all.iter()
                .filter(named)
                .filter(|e| !e.com && e.machine && (e.policy.explicit() || uid == 0))
                .min_by_key(|e| e.uid)
        })
        .ok_or(UNAVAILABLE)
}

fn send(pd: u64, port: u64, header: u64, input: u64) -> Result<(), u32> {
    let name = endpoint_name(port)?;
    let uid = current_thread_uid();
    let (_, gid, limits) = current_thread_credentials();
    let process = crate::task::scheduler::thread_limits(crate::task::scheduler::current_tid());
    let limited = !limits.is_none() || process.is_none_or(|l| !l.process.is_none());
    let mut packet = Packet::read(header)?;
    // On ncalrpc the caller can request the local authentication service
    // or none. Identity and transport protection come only from the kernel.
    if !matches!(packet.word(24), 0 | 10) {
        return Err(1747); // RPC_S_UNKNOWN_AUTHN_SERVICE
    }
    packet.set(28, 6); // RPC_C_AUTHN_LEVEL_PKT_PRIVACY
    let bytes = packet.payload(input)?;
    let mut bus = RPC.lock();
    let ep = endpoint(&bus.endpoints, &name, uid)?;
    if !ep.policy.admits(ep.uid, ep.machine, uid, gid, limits, PORT_CONNECT) {
        return Err(DENIED);
    }
    if !ep.listening {
        return Err(NOT_LISTENING);
    }
    let (server, com) = (ep.owner, ep.com);
    if com {
        // Whether the caller runs with fewer rights than its account. A
        // server must not lend such a caller its own token.
        packet.set(24, u32::from(limited));
    }
    // A COM call can lead to calls back, so these queues are apart, too.
    let (all, own) = if com { (128, 32) } else { (32, 16) };
    let waiting = || bus.calls.iter().filter(|c| c.com == com);
    if waiting().count() >= all || waiting().filter(|c| c.client == pd).count() >= own {
        return Err(BUSY);
    }
    let id = bus.next_id();
    packet.set(36, 0);
    packet.set(40, id);
    packet.set(44, u32::from(uid) | (u32::from(gid) << 16));
    bus.calls.push(Call {
        packet,
        payload: bytes,
        client: pd,
        thread: current_tid(),
        server,
        com,
        limits,
        phase: Phase::Queued,
        loan: 0,
    });
    drop(bus);
    if !copy_to_user_bytes(header, &packet.0, 48) {
        RPC.lock()
            .calls
            .retain(|c| !(c.client == pd && c.packet.word(40) == id));
        return Err(INVALID);
    }
    // Only now: the answer must not come before the number of the call.
    let idle = RPC.lock().take_idle(server, com);
    idle.into_iter().for_each(tell_thread);
    Ok(())
}

fn reply(pd: u64, header: u64, data: u64) -> Result<(), u32> {
    let packet = Packet::read(header)?;
    let bytes = packet.payload(data)?;
    let mut bus = RPC.lock();
    let call = bus
        .calls
        .iter_mut()
        .find(|c| {
            c.server == pd && c.packet.word(40) == packet.word(40) && c.phase == Phase::Running
        })
        .ok_or(FAILED)?;
    call.packet.set(32, packet.word(32));
    call.packet.set(36, packet.word(36));
    call.payload = bytes;
    call.phase = Phase::Replied;
    let (loan, client) = (call.loan, call.thread);
    drop(bus);
    if loan != 0 {
        end_loan(loan, true);
    }
    tell_thread(client);
    Ok(())
}

// id zero dequeues a server request. A nonzero id fetches a client reply.
fn receive(pd: u64, id: u32, header: u64, output: u64, com: bool) -> Result<(), u32> {
    let mut bus = RPC.lock();
    let (packet, bytes) = if id == 0 {
        let queued = |c: &Call| c.server == pd && c.com == com && c.phase == Phase::Queued;
        let Some(index) = bus.calls.iter().position(queued) else {
            let tid = current_tid();
            if !bus.idle.iter().any(|i| i.tid == tid && i.server == pd && i.com == com) {
                bus.idle.push(Idle { server: pd, tid, com });
            }
            return Err(PENDING);
        };
        let call = &mut bus.calls[index];
        call.phase = Phase::Running;
        (call.packet, call.payload.clone())
    } else {
        let index = bus
            .calls
            .iter()
            .position(|c| c.client == pd && c.packet.word(40) == id)
            .ok_or(FAILED)?;
        if bus.calls[index].phase != Phase::Replied {
            return Err(PENDING);
        }
        let call = bus.calls.remove(index);
        (call.packet, call.payload)
    };
    drop(bus);
    if !copy_to_user_bytes(header, &packet.0, 48)
        || (!bytes.is_empty() && !copy_to_user_bytes(output, &bytes, LIMIT))
    {
        if id == 0 {
            let mut bus = RPC.lock();
            if let Some(call) = bus.calls.iter_mut().find(|c| {
                c.server == pd && c.packet.word(40) == packet.word(40) && c.phase == Phase::Running
            }) {
                call.phase = Phase::Queued;
            }
        }
        return Err(INVALID);
    }
    Ok(())
}

pub(super) fn dispatch(op: u32, a: u64, b: u64, c: u64) -> Result<(), u32> {
    let pd = current_process_pd().ok_or(DENIED)?;
    match op {
        1 => {
            let uid = current_thread_uid();
            let name = endpoint_name(a)?;
            if name.starts_with(COM_PREFIX) {
                return Err(DENIED);
            }
            let policy = security::Policy::capture(b, security::Kind::Port)?;
            let machine = manages();
            let mut bus = RPC.lock();
            if bus.endpoints.iter().any(|e| e.uid == uid && e.name == name) {
                return Err(1740); // RPC_S_DUPLICATE_ENDPOINT
            }
            if bus.endpoints.iter().filter(|e| !e.com).count() >= 128
                || bus.endpoints.iter().filter(|e| e.owner == pd && !e.com).count() >= 16
            {
                return Err(BUSY);
            }
            bus.endpoints.push(Endpoint {
                name,
                uid,
                owner: pd,
                policy,
                listening: false,
                com: false,
                machine,
            });
        }
        2 => {
            let mut bus = RPC.lock();
            let mut found = false;
            for ep in bus.endpoints.iter_mut().filter(|e| e.owner == pd && !e.com) {
                found = true;
                ep.listening = a != 0;
            }
            if !found {
                return Err(1719); // RPC_S_NO_PROTSEQS
            }
            if a == 0 {
                let mut told = bus.stop(pd, false);
                // The own receivers notice that there is nothing more to wait for.
                told.extend(bus.take_idle(pd, false));
                drop(bus);
                told.into_iter().for_each(tell_thread);
            }
        }
        3 => {
            if a == 0 {
                if RPC
                    .lock()
                    .endpoints
                    .iter()
                    .any(|e| e.owner == pd && e.listening && !e.com)
                {
                    return Ok(());
                }
                return Err(NOT_LISTENING);
            }
            let name = endpoint_name(a)?;
            let uid = current_thread_uid();
            let (_, gid, limits) = current_thread_credentials();
            let bus = RPC.lock();
            let ep = endpoint(&bus.endpoints, &name, uid)?;
            if !ep.policy.admits(ep.uid, ep.machine, uid, gid, limits, PORT_CONNECT) {
                return Err(DENIED);
            }
            if !ep.listening {
                return Err(NOT_LISTENING);
            }
        }
        4 => return send(pd, a, b, c),
        5 => return receive(pd, a as u32, b, c, false),
        6 => return reply(pd, a, b),
        7 if a != 0 => {
            let mut loan = 0;
            RPC.lock().calls.retain(|v| {
                let ended = v.client == pd && v.packet.word(40) == a as u32;
                if ended {
                    loan = v.loan;
                }
                !ended
            });
            if loan != 0 {
                end_loan(loan, false);
            }
        }
        // A server owns at most 32 interface slots. Capture the descriptor
        // while it is valid. A null descriptor releases the slot.
        8 if a < 32 => {
            let policy = security::Policy::capture(b, security::Kind::Port)?;
            let machine = serves_machine();
            let mut bus = RPC.lock();
            let slot = a as u32;
            bus.interfaces.retain(|i| i.server != pd || i.slot != slot);
            if b != 0 {
                bus.interfaces.push(InterfacePolicy {
                    server: pd,
                    slot,
                    policy,
                    machine,
                });
            }
        }
        // Check the principal saved at send(), never an identity supplied
        // by user mode. The server pins this slot until the callback exits.
        9 if a < 32 => {
            let bus = RPC.lock();
            let call = bus
                .calls
                .iter()
                .find(|call| {
                    call.server == pd
                        && call.phase == Phase::Running
                        && u64::from(call.packet.word(40)) == b
                })
                .ok_or(FAILED)?;
            let interface = bus
                .interfaces
                .iter()
                .find(|i| i.server == pd && i.slot == a as u32)
                .ok_or(DENIED)?;
            let principal = call.packet.word(44);
            let (uid, gid) = (principal as u16, (principal >> 16) as u16);
            // Without a list of its own, an interface is open to everyone
            // whom the endpoint let in.
            let server = current_process_identity().0;
            if (server == uid || interface.policy.explicit())
                && !interface.policy.admits(server, interface.machine, uid, gid, call.limits, PORT_CONNECT)
            {
                return Err(DENIED);
            }
        }
        // Run this thread as the caller of a request in progress, with the
        // rights that the calling thread had.
        13 => {
            // Under the lock, so that the call cannot end in between.
            let mut bus = RPC.lock();
            let call = bus
                .calls
                .iter_mut()
                .find(|c| c.server == pd && c.phase == Phase::Running && u64::from(c.packet.word(40)) == a)
                .ok_or(FAILED)?;
            if call.loan == 0 {
                call.loan = new_loan();
            }
            let principal = call.packet.word(44);
            if !run_thread_as(principal as u16, (principal >> 16) as u16, call.limits, IMPERSONATION, call.loan) {
                return Err(DENIED);
            }
        }
        // 10: open a COM endpoint, 11: take its next call, 12: close it.
        // Servers can share a name. The oldest one of the user gets the calls.
        10 => {
            let name = com_name(a)?;
            let policy = security::Policy::capture(b, security::Kind::Port)?;
            let mut bus = RPC.lock();
            if bus.endpoints.iter().any(|e| e.owner == pd && e.name == name) {
                return Err(1740); // RPC_S_DUPLICATE_ENDPOINT
            }
            let com = || bus.endpoints.iter().filter(|e| e.com);
            if com().count() >= 512 || com().filter(|e| e.owner == pd).count() >= 128 {
                return Err(BUSY);
            }
            bus.endpoints.push(Endpoint {
                name,
                uid: current_thread_uid(),
                owner: pd,
                policy,
                listening: true,
                com: true,
                machine: false,
            });
        }
        11 => return receive(pd, 0, b, c, true),
        12 => {
            let name = com_name(a)?;
            let mut bus = RPC.lock();
            let before = bus.endpoints.len();
            bus.endpoints.retain(|e| !(e.owner == pd && e.com && e.name == name));
            if bus.endpoints.len() == before {
                return Err(UNAVAILABLE);
            }
        }
        _ => return Err(INVALID),
    }
    Ok(())
}

fn com_name(ptr: u64) -> Result<String, u32> {
    let name = endpoint_name(ptr)?;
    if name.starts_with(COM_PREFIX) {
        Ok(name)
    } else {
        Err(1706) // RPC_S_INVALID_ENDPOINT_FORMAT
    }
}
