// SPDX-License-Identifier: MIT
//! Connects the calls of programs with the cards that run. `user.rs` checks a
//! call, `client.rs` keeps the handles, and the driver is only asked through
//! `Adapter::request`, always with copies.
use super::{
    abi::ddi,
    adapter::{self, find, Adapter as Running},
    client::{self, Card, Drawing, Handles},
    engine::{Keeper, Sound},
    memory::abi::can,
    rendering,
    schedule::abi::{list, list_mut},
    user::{self, Adapter, Adapters, Escape, Luid, Status, INVALID_PARAMETER, NOT_SUPPORTED, SUCCESS},
};
use super::super::{storport::set, wdf::call};
use crate::sync::spinlock::Spinlock;
use alloc::{boxed::Box, sync::Arc, vec, vec::Vec};
use core::sync::atomic::{AtomicU32, Ordering};

/// STATUS_DEVICE_REMOVED
pub(super) const GONE: Status = 0xc000_02b6;
/// `DXGKARG_QUERYADAPTERINFO`: kind, input, its size, output, its size, flags
const QUESTION: usize = 48;

static HANDLES: Spinlock<Handles> = Spinlock::new(Handles::new());

/// Memory of a card in the calling program, as pieces of (address, bytes)
pub(crate) trait Memory {
    /// `combine`: write combining, for memory on the card
    fn show(&self, pieces: &[(u64, u64)], write: bool, combine: bool) -> Option<u64>;
    /// False if a part was not where `show` had put it. Then the memory has to
    /// stay the program's until it ends.
    fn hide(&self, at: u64, pieces: &[(u64, u64)]) -> bool;
    /// The pages of the program from `at` on that it may write to, as many as
    /// follow each other, up to a limit. They stay until the second value is dropped.
    fn hold(&self, at: u64) -> Option<(Vec<u64>, Box<dyn Keeper + Send>)>;
    /// Bring the page at this address, if the program itself could read it or write to it.
    fn bring(&self, page: u64, write: bool) -> bool;
    /// The event behind a handle, if the program may set it
    fn event(&self, handle: u64) -> Result<Arc<dyn Sound>, Status>;
    /// The first address after those that the program can have
    fn end(&self) -> u64;
}

/// Whether the calling program sees this card. Each program sees all, but the graphics
/// service draws on one, and its driver would take the first of two.
fn seen(card: &Running) -> bool {
    crate::drivers::gpu::service_start::only_card().is_none_or(|only| only == card.at())
}

/// The cards for the program with this address space
pub(super) struct Program<'a> {
    pub(super) owner: u64,
    pub(super) user: &'a dyn Memory,
}
impl Program<'_> {
    pub(super) fn luid(&self, handle: u32) -> Result<Luid, Status> {
        HANDLES.lock().card(self.owner, handle).ok_or(INVALID_PARAMETER)
    }
    fn card(&self, handle: u32) -> Result<&'static Running, Status> {
        find(self.luid(handle)?).ok_or(GONE)
    }
}
impl Adapters for Program<'_> {
    fn list(&self) -> Vec<Adapter> {
        adapter::running().iter().filter(|a| seen(a)).map(|a| Adapter { luid: a.luid(), sources: a.sources() }).collect()
    }
    fn open(&self, luid: Luid) -> Result<u32, Status> {
        find(luid).filter(|a| seen(a)).ok_or(INVALID_PARAMETER)?;
        HANDLES.lock().open(self.owner, luid)
    }
    fn close(&self, handle: u32) -> Status {
        HANDLES.lock().close(self.owner, handle)
    }
    fn query(&self, handle: u32, kind: u32, data: &mut [u8]) -> Status {
        let card = match self.card(handle) {
            Ok(card) => card,
            Err(status) => return status,
        };
        if kind == client::PRIVATE {
            let status = ask(card, data);
            note(kind, data.len(), status, &[]);
            return status;
        }
        let p = &card.host.device;
        let status = Card {
            draws: card.graphics(|e| drawing(e.card())),
            place: [p.bus, p.device, p.function],
            vendor: p.vendor_id,
            device: p.device_id,
            board: p.subsystem.unwrap_or([0; 2]),
            revision: p.revision_id,
        }
        .answer(kind, data);
        note(kind, data.len(), status, data);
        status
    }
    // Off until a driver with 3D has run. It reaches deep into the driver.
    #[cfg(not(feature = "display-escape-test"))]
    fn escape(&self, escape: Escape, _: &mut [u8]) -> Status {
        match self.card(escape.adapter) {
            Ok(_) => NOT_SUPPORTED,
            Err(status) => status,
        }
    }
    #[cfg(feature = "display-escape-test")]
    fn escape(&self, escape: Escape, data: &mut [u8]) -> Status {
        self.hand_over(&escape, data).map_or_else(|status| status, |_| SUCCESS)
    }
}

pub(super) fn drawing(card: &super::setup::Card) -> Drawing {
    let memory = card.segments.iter().filter(|s| !s.aperture()).fold(0u64, |sum, s| sum.saturating_add(s.size));
    let (flags, tables) = (card.mmu.flags, can::READ_ONLY | can::NO_EXECUTE);
    Drawing {
        memory,
        // As Windows: half of the computer
        shared: crate::memory::physical::total_frames() as u64 / 2 * 4096,
        tables: flags & tables | if flags & can::COHERENT != 0 { 4 } else { 0 },
        address_bits: card.mmu.address_bits,
    }
}

/// The driver in the program is closed, and its first questions are all there is to go by.
fn note(kind: u32, bytes: usize, status: Status, answer: &[u8]) {
    static LEFT: AtomicU32 = AtomicU32::new(200);
    if LEFT.fetch_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_sub(1)).is_ok() {
        let words = answer.chunks_exact(4).take(8).map(|w| u32::from_le_bytes([w[0], w[1], w[2], w[3]]));
        let words: Vec<u32> = if status == SUCCESS { words.collect() } else { Vec::new() };
        crate::serial_println!("NT display: question {} with {} bytes: {:#x} {:x?}", kind, bytes, status, words);
    }
}

/// `DxgkDdiQueryAdapterInfo` for the half of the driver in the program
fn ask(card: &Running, data: &mut [u8]) -> Status {
    let input = data.to_vec();
    let answer = card.request(move |table, device| {
        let mut output = vec![0u8; input.len()];
        let mut question = [0u64; QUESTION / 8];
        let q = question.as_mut_ptr().cast::<u8>();
        let status = unsafe {
            set(q, 0, client::PRIVATE);
            set(q, 8, list(&input));
            set(q, 16, input.len() as u32);
            set(q, 24, list_mut(&mut output));
            set(q, 32, output.len() as u32);
            call!(table.at(ddi::ADAPTER_INFO), device, q as u64) as u32
        };
        (status, output)
    });
    match answer {
        Some((SUCCESS, output)) => {
            data.copy_from_slice(&output);
            SUCCESS
        }
        // Any other success would leave the program without its data.
        Some((status, _)) if (status as i32) < 0 => status,
        Some(_) => NOT_SUPPORTED,
        None => GONE,
    }
}

/// One call of a program with the address space `owner`. Returns an NTSTATUS.
pub(crate) fn serve(op: u32, at: u64, narrow: bool, owner: u64, user: &(impl user::User + Memory)) -> Status {
    match user::Op::new(op) {
        Some(op) => user::serve(op, at, narrow, user, &Program { owner, user }),
        None => NOT_SUPPORTED,
    }
}
/// The program has ended.
pub(crate) fn ended(owner: u64) {
    rendering::ended(owner);
    HANDLES.lock().forget(owner);
    for adapter in adapter::running() {
        super::super::executive::events::process_ended(adapter.host.domain, owner);
    }
}
