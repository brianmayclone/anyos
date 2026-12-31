// SPDX-License-Identifier: MIT
//! Functions with which a driver with 3D asks for memory and names, mostly from
//! within a call of the engine. See `engine/driver.rs`.
use super::{
    abi::interface as at,
    adapter,
    engine::Engine,
    ground::Kernel,
    memory::abi::{DriverAllocation, DriverMap, DriverRange, DriverUpdate},
};

const INVALID: u32 = 0xc000_000d;
type Machine = Engine<Kernel>;

/// None at the wrong time, or without an engine
fn engine<T>(work: impl FnOnce(&mut Machine) -> T) -> Option<T> {
    // Some of these functions do not name the card.
    adapter::current()?.engine.inside(work)
}
/// What the driver wrote stays its own until it is copied.
unsafe fn copy<T: Copy>(from: *const T) -> Option<T> {
    (!from.is_null()).then(|| from.read_unaligned())
}

unsafe extern "win64" fn new(wish: *mut DriverAllocation) -> u32 {
    let Some(mut own) = copy(wish) else { return INVALID };
    let status = engine(|e| Machine::status(&e.driver_allocation(&mut own))).unwrap_or(INVALID);
    if status == 0 {
        wish.write_unaligned(own);
    } else {
        crate::serial_println!("NT display: {} bytes for the driver refused with {:#x}", own.size, status);
    }
    status
}
unsafe extern "win64" fn end(_adapter: u64, ours: u64) -> u32 {
    engine(|e| Machine::status(&e.end_driver_allocation(ours))).unwrap_or(INVALID)
}
unsafe extern "win64" fn map(_adapter: u64, wish: *const DriverMap) -> u64 {
    let Some(own) = copy(wish) else { return 0 };
    engine(|e| e.driver_map(&own)).and_then(Result::ok).unwrap_or(0)
}
unsafe extern "win64" fn update(_adapter: u64, wish: *const DriverUpdate) -> u32 {
    let Some(own) = copy(wish) else { return INVALID };
    engine(|e| Machine::status(&e.driver_update(&own))).unwrap_or(INVALID)
}
unsafe extern "win64" fn range(_adapter: u64, wish: *mut DriverRange) -> u32 {
    let Some(mut own) = copy(wish) else { return INVALID };
    let status = engine(|e| Machine::status(&e.driver_range(&mut own))).unwrap_or(INVALID);
    if status == 0 {
        wish.write_unaligned(own);
    }
    status
}
/// DXGKARGCB_GETHANDLEDATA: our number, its kind, and whether the name of the
/// device is meant.
unsafe extern "win64" fn name(wish: *const [u32; 3]) -> u64 {
    let Some([ours, _, flags]) = copy(wish) else { return 0 };
    engine(|e| e.driver_name(ours, flags & 1 != 0)).flatten().unwrap_or(0)
}
unsafe extern "win64" fn keep(wish: *const [u32; 3], out: *mut u64) -> u64 {
    let Some([ours, _, flags]) = copy(wish).filter(|_| !out.is_null()) else { return 0 };
    let name = engine(|e| e.keep_name(ours, flags & 1 != 0)).flatten().unwrap_or(0);
    out.write_unaligned(if name == 0 { 0 } else { ours.into() });
    name
}
/// The argument is larger than a register, so its address comes.
unsafe extern "win64" fn let_go(wish: *const u64) {
    let Some(ours) = copy(wish) else { return };
    engine(|e| e.let_name_go(ours as u32));
}

pub(super) fn fill(place: impl Fn(usize, *const ())) {
    place(at::GET_HANDLE_DATA, name as *const ());
    place(at::NEW_ALLOCATION, new as *const ());
    place(at::END_ALLOCATION, end as *const ());
    place(at::MAP_ALLOCATION, map as *const ());
    place(at::UPDATE_ALLOCATION, update as *const ());
    place(at::RESERVE_RANGE, range as *const ());
    place(at::ACQUIRE_HANDLE_DATA, keep as *const ());
    place(at::RELEASE_HANDLE_DATA, let_go as *const ());
}
