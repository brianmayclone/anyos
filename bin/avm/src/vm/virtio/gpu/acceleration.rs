//! The part of the card for 3D: it checks what the guest sends and hands it to
//! the thread of `renderer.rs`. The answer follows when the work is done.
//! Only Vulkan exists, as the commands of Venus. OpenGL runs on top of it in
//! the guest.
use super::{
    super::queue::{self, Request},
    renderer::{Done, Job, Order},
    Reader, ERROR, HEADER, OK, WRONG_PARAMETER, WRONG_RESOURCE,
};
use alloc::{collections::BTreeMap, vec::Vec};

pub(super) const RESOURCE_CREATE_BLOB: u32 = 0x10c;
pub(super) const GET_CAPSET_INFO: u32 = 0x108;
pub(super) const GET_CAPSET: u32 = 0x109;
const CTX_CREATE: u32 = 0x200;
const CTX_DESTROY: u32 = 0x201;
const CTX_ATTACH_RESOURCE: u32 = 0x202;
const CTX_DETACH_RESOURCE: u32 = 0x203;
const SUBMIT_3D: u32 = 0x207;
const MAP_BLOB: u32 = 0x208;
const UNMAP_BLOB: u32 = 0x209;

pub(super) const OK_CAPSET_INFO: u32 = 0x1102;
pub(super) const OK_CAPSET: u32 = 0x1103;
const OK_MAP_INFO: u32 = 0x1106;

/// 3D, memory of the host, and contexts that say what they are for
pub(super) const FEATURES: u64 = 1 | 1 << 3 | 1 << 4;
/// Flags of a request: the answer waits for the work, on a timeline of its own.
const FENCE: u32 = 1;
const TIMELINE: u32 = 2;
/// The commands of Venus
const VENUS: u32 = 4;
const HOST_MEMORY: u32 = 2;
/// Memory that the processors of the guest see as usual.
const CACHED: u32 = 1;
const COMMANDS_LIMIT: usize = 64 << 10;
const RESOURCES: usize = 4096;

/// Memory of the host with a number of the guest.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Blob {
    /// The order that creates it
    ticket: u64,
    /// Zero until it exists
    pub address: u64,
    pub bytes: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Pending {
    request: Request,
    header: [u8; HEADER],
    /// For memory that is being created
    number: u32,
    shows: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Acceleration {
    /// What the renderer can do, for the driver in the guest
    pub abilities: Vec<u8>,
    pub blobs: BTreeMap<u32, Blob>,
    pending: BTreeMap<u64, Pending>,
    orders: Vec<Job>,
    ticket: u64,
    window: Option<u64>,
}

impl Acceleration {
    pub fn new(abilities: Vec<u8>) -> Self {
        Self {
            abilities,
            blobs: BTreeMap::new(),
            pending: BTreeMap::new(),
            orders: Vec::new(),
            ticket: 0,
            window: None,
        }
    }

    pub fn reset(&mut self) {
        self.blobs.clear();
        self.pending.clear();
        self.send(Order::Reset);
    }

    /// Nobody waits for the result.
    fn send(&mut self, order: Order) {
        self.orders.push(Job { ticket: 0, order, fence: None });
    }

    pub fn place_window(&mut self, at: Option<u64>) {
        if at != self.window {
            self.window = at;
            self.send(Order::Window(at));
        }
    }

    pub fn take_orders(&mut self) -> Vec<Job> {
        core::mem::take(&mut self.orders)
    }

    /// A driver that sends without waiting for answers has to stop for a while.
    pub fn full(&self) -> bool {
        self.pending.len() >= queue::SIZE as usize
    }

    /// `None`: the answer comes later. `header` is that of the answer.
    pub fn control(
        &mut self,
        command: u32,
        sent: &[u8],
        header: &[u8; HEADER],
        taken: impl Fn(u32) -> bool,
        request: &Request,
    ) -> Option<Result<(), u32>> {
        let (order, number) = match self.order(command, sent, taken) {
            Some(Ok(Some(order))) => order,
            Some(Ok(None)) => return Some(Ok(())),
            Some(Err(error)) => return Some(Err(error)),
            // The request ends too early.
            None => return Some(Err(WRONG_PARAMETER)),
        };
        self.ticket += 1;
        if let Order::Create { bytes, .. } = order {
            self.blobs.insert(number, Blob { ticket: self.ticket, address: 0, bytes });
        }
        let flags = sent[4] as u32;
        let fence = matches!(order, Order::Commands { .. }) && flags & FENCE != 0;
        let shows = matches!(order, Order::Show { .. });
        let timeline = if flags & TIMELINE != 0 { sent[20] } else { 0 };
        self.pending.insert(self.ticket, Pending { request: request.clone(), header: *header, number, shows });
        self.orders.push(Job { ticket: self.ticket, order, fence: fence.then_some(timeline) });
        None
    }

    /// The order and the number of its memory. No order: there is nothing to do.
    #[allow(clippy::type_complexity)]
    fn order(&mut self, command: u32, sent: &[u8], taken: impl Fn(u32) -> bool) -> Option<Result<Option<(Order, u32)>, u32>> {
        let context = u32::from_le_bytes([sent[16], sent[17], sent[18], sent[19]]);
        let mut reader = Reader(&sent[HEADER..]);
        let order = match command {
            CTX_CREATE => {
                reader.u32()?;
                if reader.u32()? & 0xff != VENUS {
                    return Some(Err(ERROR));
                }
                (Order::Open { context }, 0)
            }
            CTX_DESTROY => (Order::Close { context }, 0),
            // Memory belongs to the context that has created it.
            CTX_ATTACH_RESOURCE | CTX_DETACH_RESOURCE => {
                let number = reader.u32()?;
                let known = self.blobs.contains_key(&number) || taken(number);
                return Some(if known { Ok(None) } else { Err(WRONG_RESOURCE) });
            }
            SUBMIT_3D => {
                let bytes = reader.u32()? as usize;
                reader.u32()?;
                if bytes > COMMANDS_LIMIT || bytes % 4 != 0 {
                    return Some(Err(WRONG_PARAMETER));
                }
                (Order::Commands { context, data: reader.0.get(..bytes)?.to_vec() }, 0)
            }
            RESOURCE_CREATE_BLOB => {
                let (number, kind) = (reader.u32()?, reader.u32()?);
                let (_flags, places) = (reader.u32()?, reader.u32()?);
                let (object, bytes) = (reader.u64()?, reader.u64()?);
                if number == 0 || self.blobs.contains_key(&number) || taken(number) {
                    return Some(Err(WRONG_RESOURCE));
                }
                if kind != HOST_MEMORY || places != 0 || self.blobs.len() >= RESOURCES {
                    return Some(Err(ERROR));
                }
                (Order::Create { context, number, bytes, object }, number)
            }
            MAP_BLOB => {
                let number = reader.u32()?;
                reader.u32()?;
                (Order::Show { number, offset: reader.u64()? }, 0)
            }
            UNMAP_BLOB => (Order::Hide { number: reader.u32()? }, 0),
            _ => return Some(Err(ERROR)),
        };
        Some(Ok(Some(order)))
    }

    /// Give memory back. The card does not look at it from here on.
    pub fn free(&mut self, number: u32) -> bool {
        let known = self.blobs.remove(&number).is_some();
        if known {
            self.send(Order::Free { number });
        }
        known
    }

    /// The request that is finished, and its answer.
    pub fn finish(&mut self, done: Done) -> Option<(Request, Vec<u8>)> {
        // A driver that started over does not wait any more.
        let pending = self.pending.remove(&done.ticket)?;
        if let Some(blob) = self.blobs.get_mut(&pending.number).filter(|blob| blob.ticket == done.ticket) {
            match done.result {
                Ok(address) => blob.address = address,
                Err(_) => {
                    self.blobs.remove(&pending.number);
                }
            }
        }
        let mut answer = pending.header.to_vec();
        let kind = match done.result {
            Ok(_) if pending.shows => {
                answer.extend([CACHED, 0].iter().flat_map(|word| word.to_le_bytes()));
                OK_MAP_INFO
            }
            Ok(_) => OK,
            Err(error) => error,
        };
        answer[..4].copy_from_slice(&kind.to_le_bytes());
        Some((pending.request, answer))
    }

    pub fn ability_info(&self, index: u32) -> [u32; 4] {
        match index {
            0 => [VENUS, 0, self.abilities.len() as u32, 0],
            _ => [0; 4],
        }
    }

    pub fn ability(&self, kind: u32) -> Option<&[u8]> {
        (kind == VENUS).then_some(&self.abilities)
    }
}
