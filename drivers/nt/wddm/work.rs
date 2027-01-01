// SPDX-License-Identifier: MIT
//! Lets the driver write operations into paging buffers.
//!
//! The driver fills a buffer until it is full, and may need several for one
//! operation. What it reports is checked, because it moves the pointer itself.
//! The driver, the buffers and all handles are behind traits, so that the same
//! code runs in host tests.
use super::memory::{
    abi::{
        can, mode, operation, Entry, Fill, Flush, InitContext, UpdateContext, MapAperture, Paging, Physical, Residency, SegmentId, Transfer, UnmapAperture,
        UpdateTable, Work, REPEAT,
    },
    paging::{Entries, Operation},
    PAGE,
};
use alloc::{vec, vec::Vec};

/// More buffers than this for one operation, and the driver goes in circles.
const MOST_BUFFERS: u32 = 4_096;

const OK: u32 = 0;
/// STATUS_GRAPHICS_INSUFFICIENT_DMA_BUFFER
const FULL: u32 = 0xc01e_0001;
/// STATUS_GRAPHICS_ALLOCATION_BUSY
const BUSY: u32 = 0xc01e_0102;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// The books have no such allocation, process or table.
    Unknown,
    NoBuffer,
    /// The driver left its buffer, or does not get on. It is not to be trusted.
    Broken,
    /// Any other status
    Failed(u32),
}

/// A paging buffer that the card does not use
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Buffer {
    pub memory: u64,
    pub bytes: u32,
    /// Where the card sees it
    pub address: u64,
    pub private: u64,
    pub private_bytes: u32,
}

/// The driver's names for things
pub trait Names {
    fn allocation(&self, id: u32) -> Option<u64>;
    /// None is the process of the system.
    fn process(&self, space: Option<u32>) -> Option<u64>;
    fn root(&self, space: Option<u32>) -> Option<Physical>;
    /// DXGK_GPUMMUCAPS says how tables are changed.
    fn mode(&self) -> u32;
    /// Its bits, see `abi::can`
    fn can(&self) -> u32;
    /// How to reach a page table in this way, see `abi::mode`
    fn table(&self, table: Physical, mode: u32) -> Option<Physical>;
    /// The pages of the computer, as an MDL
    fn list(&self, allocation: u32) -> Option<u64>;
    /// Where the processor sees memory that the driver fills itself
    fn seen(&self, _allocation: u32) -> Option<u64> {
        None
    }
    /// A page that belongs to nobody, for the empty part of an aperture
    fn dummy(&self) -> u64;
    fn context(&self) -> u64;
}

pub trait Queue {
    /// DxgkDdiBuildPagingBuffer
    fn build(&mut self, paging: &mut Paging) -> u32;
    fn buffer(&mut self) -> Option<Buffer>;
    /// The first bytes of it are for the card, after everything before.
    fn submit(&mut self, buffer: Buffer, bytes: u32, private_bytes: u32) -> Result<(), Error>;
    /// It was not submitted and never will be. The driver may have written to it.
    fn give_back(&mut self, buffer: Buffer);
    /// Waits until the card has done all that was submitted.
    fn idle(&mut self) -> Result<(), Error>;
}

/// Changes page tables at once, through the processor and without the card. The
/// first tables of the system need this, as the card cannot work without them.
/// `private_bytes`: what the driver wants for itself with each paging buffer. It uses
/// that also where it gets no buffer.
pub fn now(
    operations: &[Operation], names: &impl Names, queue: &mut impl Queue, private_bytes: u32,
) -> Result<(), Error> {
    let mut private = vec![0u64; private_bytes.div_ceil(8) as usize];
    for wanted in operations {
        if !matches!(wanted, Operation::Update { .. }) {
            return Err(Error::Unknown);
        }
        let mut list = Vec::new();
        let (operation, work) = fill(wanted, names, mode::PROCESSOR, &mut list)?;
        let mut paging = empty(names, operation, work);
        if private_bytes != 0 {
            (paging.private, paging.private_bytes) = (private.as_mut_ptr() as u64, private_bytes);
        }
        match queue.build(&mut paging) {
            OK => {}
            status => return Err(Error::Failed(status)),
        }
    }
    Ok(())
}

/// Hands all operations to the card, in this order.
///
/// After an error nobody knows which of them the card has got: earlier ones may
/// sit in a buffer that is never submitted, such as the order to hide memory. So
/// all steps of this call count as open. The card has to be reset, and
/// `Memory::forget` gets all of them, before any memory serves something else.
pub fn run(operations: &[Operation], names: &impl Names, queue: &mut impl Queue) -> Result<(), Error> {
    let mut open = None;
    let result = write(operations, names, queue, &mut open);
    if let Some((buffer, ..)) = open {
        queue.give_back(buffer);
    }
    result
}

/// `open` is the buffer that is not submitted yet, and how much of it is used.
fn write(
    operations: &[Operation], names: &impl Names, queue: &mut impl Queue, open: &mut Option<(Buffer, u32, u32)>,
) -> Result<(), Error> {
    for wanted in operations {
        // The driver reads the list during the call only.
        let mut list = Vec::new();
        let (operation, work) = fill(wanted, names, names.mode(), &mut list)?;
        if operation == operation::UPDATE_TABLE && names.mode() == mode::PROCESSOR {
            // This happens at once. What stands in the buffer still needs the old tables.
            if let Some((buffer, bytes, private_bytes)) = open.take_if(|(_, bytes, _)| *bytes != 0) {
                queue.submit(buffer, bytes, private_bytes)?;
                queue.idle()?;
            }
        }
        let mut paging = empty(names, operation, work);
        let (mut waited, mut buffers) = (false, 0);
        loop {
            let (buffer, used, private_used) = match *open {
                Some(open) => open,
                None => (queue.buffer().ok_or(Error::NoBuffer)?, 0, 0),
            };
            *open = Some((buffer, used, private_used));
            let before = paging.progress;
            paging.buffer = buffer.memory + u64::from(used);
            paging.bytes = buffer.bytes - used;
            paging.private = buffer.private + u64::from(private_used);
            paging.private_bytes = buffer.private_bytes - private_used;
            paging.buffer_address = buffer.address;
            paging.written = used;
            let status = queue.build(&mut paging);
            let now = moved(buffer.memory, used, buffer.bytes, paging.buffer)?;
            let private_now = moved(buffer.private, private_used, buffer.private_bytes, paging.private)?;
            *open = Some((buffer, now, private_now));
            match status {
                OK => break,
                FULL => {
                    // With a whole buffer it has to get on, or it never will.
                    buffers += 1;
                    if now == 0 || (used == 0 && before == paging.progress) || buffers > MOST_BUFFERS {
                        return Err(Error::Broken);
                    }
                    *open = None;
                    queue.submit(buffer, now, private_now)?;
                    // It got on, so it may have to wait again.
                    waited = false;
                }
                BUSY if !waited => {
                    if now != 0 {
                        *open = None;
                        queue.submit(buffer, now, private_now)?;
                    }
                    queue.idle()?;
                    waited = true;
                }
                status => return Err(Error::Failed(status)),
            }
        }
    }
    match open.take_if(|(_, bytes, _)| *bytes != 0) {
        Some((buffer, bytes, private_bytes)) => queue.submit(buffer, bytes, private_bytes),
        None => Ok(()),
    }
}

/// How much of a buffer is used, if the driver's pointer is still inside
fn moved(start: u64, used: u32, bytes: u32, pointer: u64) -> Result<u32, Error> {
    let now = pointer.checked_sub(start).filter(|n| (u64::from(used)..=u64::from(bytes)).contains(n));
    now.map(|n| n as u32).ok_or(Error::Broken)
}

fn empty(names: &impl Names, operation: u32, work: Work) -> Paging {
    Paging {
        buffer: 0, bytes: 0, private: 0, private_bytes: 0, operation, progress: 0, work, context: names.context(),
        buffer_address: 0, written: 0,
    }
}

/// `list` holds what the structure points to.
fn fill(
    wanted: &Operation, names: &impl Names, mode: u32, list: &mut Vec<Entry>,
) -> Result<(u32, Work), Error> {
    use Error::Unknown;
    // Bytes that a smaller part leaves over are zero.
    let mut work = Work { reserved: [0; 64] };
    let name = |id: u32| names.allocation(id).ok_or(Unknown);
    let kind = match *wanted {
        Operation::Update { space, level, table, address, first, count, ref entries, of, protection } => {
            let mut flags = 0;
            // Only small pages are used, so the other table is never there.
            let two = level == 1 && names.can() & can::TWO_TABLES != 0;
            match entries {
                Entries::Same(entry) => {
                    list.push(entry.fit(names.can()));
                    flags = REPEAT;
                }
                _ => {
                    for i in 0..count {
                        list.push(entries.get(i).ok_or(Unknown)?.fit(names.can()));
                    }
                }
            }
            let small = list.len();
            if two {
                list.resize(2 * small, Entry::INVALID);
            }
            work.update = UpdateTable {
                level: level as u32,
                allocation: of.map_or(Ok(0), |(id, _)| name(id))?,
                table: names.table(table, mode).ok_or(Unknown)?,
                entries: list.as_ptr() as u64,
                first,
                count,
                reserved: 0,
                flags,
                protection,
                offset: of.map_or(0, |(_, offset)| offset),
                process: names.process(space).ok_or(Unknown)?,
                mode,
                entries_64k: if two { list[small..].as_ptr() as u64 } else { 0 },
                first_address: address,
            };
            operation::UPDATE_TABLE
        }
        Operation::Flush { space, start, end } => {
            let (root, process) = (names.root(space).ok_or(Unknown)?, names.process(space).ok_or(Unknown)?);
            work.flush = Flush { root, process, start, end };
            operation::FLUSH
        }
        Operation::Copy { allocation, offset, bytes, source, target, to_card } => {
            // DXGK_MEMORY_TRANSFER_DIRECTION: 0 to the computer, 1 to the card
            let direction = to_card.into();
            let allocation = name(allocation)?;
            work.transfer = Transfer { allocation, offset, bytes, source, target, direction, ..Default::default() };
            operation::TRANSFER
        }
        Operation::Clear { allocation, offset, bytes, target } => {
            work.fill = Fill { allocation: name(allocation)?, offset, bytes, pattern: 0, target };
            operation::FILL
        }
        Operation::Attach { allocation, at, bytes } => {
            work.map = MapAperture {
                allocation: name(allocation)?,
                segment: SegmentId::card(at.segment).ok_or(Unknown)?,
                first_page: at.offset / PAGE,
                pages: bytes / PAGE,
                list: names.list(allocation).ok_or(Unknown)?,
                ..Default::default()
            };
            operation::MAP_APERTURE
        }
        Operation::Detach { allocation, at, bytes } => {
            work.unmap = UnmapAperture {
                device: 0,
                allocation: name(allocation)?,
                segment: SegmentId::card(at.segment).ok_or(Unknown)?,
                first_page: at.offset / PAGE,
                pages: bytes / PAGE,
                dummy: names.dummy(),
            };
            operation::UNMAP_APERTURE
        }
        Operation::Init { allocation, at, address } => {
            let segment = SegmentId::card(at.segment).ok_or(Unknown)?;
            let seen = names.seen(allocation).unwrap_or(0);
            work.init = InitContext { allocation: name(allocation)?, segment, offset: at.offset, seen, address };
            operation::INIT_CONTEXT
        }
        Operation::Residency { allocation, at } => {
            let place = match at {
                Some(at) => Physical::card(at).ok_or(Unknown)?,
                None => Physical::default(),
            };
            work.residency = Residency { allocation: name(allocation)?, place, there: at.is_some().into() };
            operation::NOTIFY_RESIDENCY
        }
        Operation::Context { address, bytes, private, private_bytes } => {
            work.context = UpdateContext { address, bytes, private, private_bytes };
            operation::UPDATE_CONTEXT
        }
    };
    Ok((kind, work))
}
