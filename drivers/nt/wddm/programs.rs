// SPDX-License-Identifier: MIT
//! Connects the calls of programs with the cards that run. `user.rs` checks a
//! call, `client.rs` keeps the handles, and the driver is only asked through
//! `Adapter::request`, always with copies.
use super::{
    abi::ddi,
    adapter::{self, Adapter as Running},
    client::{self, Card, Handles},
    user::{self, Adapter, Adapters, Escape, Luid, Status, INVALID_PARAMETER, NOT_SUPPORTED, SUCCESS},
};
use super::super::{storport::set, wdf::call};
use crate::sync::spinlock::Spinlock;
use alloc::{vec, vec::Vec};

/// STATUS_DEVICE_REMOVED
const GONE: Status = 0xc000_02b6;
/// `DXGKARG_QUERYADAPTERINFO`: kind, input, its size, output, its size, flags
const QUESTION: usize = 48;

static HANDLES: Spinlock<Handles> = Spinlock::new(Handles::new());

/// The cards for the program with this address space
struct Program(u64);

fn find(luid: Luid) -> Option<&'static Running> {
    adapter::running().into_iter().find(|a| a.luid() == luid)
}
impl Program {
    fn card(&self, handle: u32) -> Result<&'static Running, Status> {
        let luid = HANDLES.lock().card(self.0, handle).ok_or(INVALID_PARAMETER)?;
        find(luid).ok_or(GONE)
    }
}
impl Adapters for Program {
    fn list(&self) -> Vec<Adapter> {
        adapter::running().iter().map(|a| Adapter { luid: a.luid(), sources: a.sources() }).collect()
    }
    fn open(&self, luid: Luid) -> Result<u32, Status> {
        find(luid).ok_or(INVALID_PARAMETER)?;
        HANDLES.lock().open(self.0, luid)
    }
    fn close(&self, handle: u32) -> Status {
        HANDLES.lock().close(self.0, handle)
    }
    fn query(&self, handle: u32, kind: u32, data: &mut [u8]) -> Status {
        let card = match self.card(handle) {
            Ok(card) => card,
            Err(status) => return status,
        };
        if kind == client::PRIVATE {
            return ask(card, data);
        }
        let p = &card.host.device;
        Card {
            place: [p.bus, p.device, p.function],
            vendor: p.vendor_id,
            device: p.device_id,
            board: p.subsystem.unwrap_or([0; 2]),
            revision: p.revision_id,
        }
        .answer(kind, data)
    }
    // Off until a driver with 3D has run. It reaches deep into the driver.
    fn escape(&self, escape: Escape, _: &mut [u8]) -> Status {
        match self.card(escape.adapter) {
            Ok(_) => NOT_SUPPORTED,
            Err(status) => status,
        }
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
            set(q, 8, input.as_ptr() as u64);
            set(q, 16, input.len() as u32);
            set(q, 24, output.as_mut_ptr() as u64);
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
pub(crate) fn serve(op: u32, at: u64, narrow: bool, owner: u64, user: &impl user::User) -> Status {
    match user::Op::new(op) {
        Some(op) => user::serve(op, at, narrow, user, &Program(owner)),
        None => NOT_SUPPORTED,
    }
}
/// The program has ended.
pub(crate) fn ended(owner: u64) {
    HANDLES.lock().forget(owner);
}
