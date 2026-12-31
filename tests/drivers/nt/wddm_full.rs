// SPDX-License-Identifier: MIT
//! What a display driver with 3D registers. No driver runs here.
//!     rustc --edition 2021 --test tests/drivers/nt/wddm_full.rs -o build/wddm-full && build/wddm-full
#[path = "../../../drivers/nt/wddm/abi_full.rs"]
mod full;
use full::*;

/// From a C compiler, fed with the declaration that Microsoft shows.
#[test]
fn places_match_the_published_interface() {
    assert_eq!(MOST, 192);
    let places = [(Place::AddDevice, 0), (Place::QueryAdapterInfo, 16), (Place::CreateAllocation, 18), (Place::SubmitCommand, 25), (Place::PreemptCommand, 26), (Place::BuildPagingBuffer, 27), (Place::ResetFromTimeout, 31), (Place::CommitVidPn, 41), (Place::CreateContext, 57), (Place::RenderKm, 67), (Place::QueryVidPnHWCapability, 69), (Place::SubmitCommandVirtual, 89), (Place::SetRootPageTable, 90), (Place::CreateProcess, 95), (Place::CreateHwQueue, 111), (Place::ControlInterrupt3, 152), (Place::ResetDisplayEngine, 191)];
    for (place, at) in places {
        assert_eq!(place as usize, at, "{place:?}");
    }
}

#[test]
fn a_table_has_the_length_of_its_version() {
    let lengths = [
        (0x1052, 61), (0x2005, 70), (0x300e, 82), (0x4002, 88), (0x5023, 103), (0x6011, 109), (0x700a, 128),
        (0x8001, 131), (0x9006, 143), (0xa00b, 148), (0xb004, 152), (0xc004, 153), (0xd001, 153), (0xe003, 157),
        (0xf003, 161), (0x1_0004, 171), (0x1_1007, 192),
    ];
    for (version, length) in lengths {
        assert_eq!(functions(version), Some(length), "{version:#x}");
        let read = |i: usize| {
            assert!(i < length, "read behind the table of {version:#x}");
            0x1000 + i as u64
        };
        let table = Table::new(version, read, |_| true);
        assert_eq!(table.is_ok(), version >= FIRST);
        if let Ok(table) = table {
            assert_eq!(table.get(Place::SetRootPageTable), Some(0x1000 + 90));
            assert_eq!(table.get(Place::ResetDisplayEngine).is_some(), length == MOST);
        }
    }
    assert_eq!(functions(0xc005), None);
}

#[test]
fn damaged_tables_are_refused() {
    let good = |i: usize| 0x1000 + i as u64;
    let code = |f: u64| (0x1000..0x2000).contains(&f);
    assert!(Table::new(0xc004, good, code).is_ok());
    assert!(Table::new(0xc005, good, code).is_err());
    let with = |place: Place, value: u64| {
        Table::new(0xc004, move |i| if i == place as usize { value } else { good(i) }, code)
    };
    assert!(with(Place::BuildPagingBuffer, 0).is_err(), "no way to move memory");
    assert!(with(Place::Escape, 0x9000).is_err(), "points outside the driver");
    assert_eq!(with(Place::Escape, 0).unwrap().get(Place::Escape), None);
    assert_eq!(with(Place::Reserved1, 0x9000).unwrap().get(Place::Reserved1), None, "never called");
}
