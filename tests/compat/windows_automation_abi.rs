// SPDX-License-Identifier: MIT
//! From repository root: rustc --test --edition=2021 tests/compat/windows_automation_abi.rs
extern crate alloc;
#[path = "../../libs/libwxecore/src/automation_abi.rs"]
mod automation_abi;
#[allow(dead_code)]
#[path = "../../libs/libwxecore/src/sltg.rs"]
mod sltg;
#[allow(dead_code)]
#[path = "../../libs/libwxecore/src/msft.rs"]
mod msft;
use automation_abi::encode;
use sltg::{Method, Param, TypeInfo};

const IID: [u8; 16] = [0x42; 16];
fn param(vt: u16, flags: u16, pointers: u8) -> Param {
    Param {
        vt,
        flags,
        pointers,
        stack_bytes: Some(4),
    }
}
fn method(slot: u16, arguments: Vec<Param>) -> Method<'static> {
    Method {
        name: "Example",
        slot: Some(slot),
        dispid: slot as i32 - 10,
        invoke: 1,
        params: arguments.len() as u8,
        callconv: 4,
        arguments,
        result: param(25, 1, 0),
    }
}
fn fixture() -> TypeInfo<'static> {
    TypeInfo {
        name: "ITest",
        kind: 3,
        flags: 0x1100,
        vtable_slots: 9,
        methods: vec![
            method(8, vec![]),
            method(7, vec![param(8, 1, 0), param(11, 1, 0), param(3, 10, 1)]),
        ],
    }
}

#[test]
fn rejects_partial_or_unsupported_tables() {
    let changes: &[fn(&mut TypeInfo<'static>)] = &[
        |t| t.flags = 0,
        |t| t.kind = 5,
        |t| t.vtable_slots = 10,
        |t| t.methods[0].slot = Some(7),
        |t| t.methods[0].slot = Some(6),
        |t| t.methods[0].slot = None,
        |t| t.methods[0].callconv = 1,
        |t| t.methods[0].result.vt = 3,
        |t| t.methods[0].result.pointers = 1,
        |t| t.methods[0].params = 1,
        |t| t.methods[1].arguments[0] = param(29, 1, 0),
        |t| t.methods[1].arguments[0] = param(8, 2, 0),
        |t| t.methods[1].arguments[0] = param(8, 10, 1),
        |t| t.methods[1].arguments[0] = param(8, 3, 1),
        |t| t.methods[1].arguments[0].stack_bytes = Some(8),
        |t| t.methods[1].arguments[0].stack_bytes = None,
        |t| t.methods[1].arguments[0].vt = 0x108,
        |t| t.methods[0] = method(8, (0..9).map(|_| param(3, 1, 0)).collect()),
    ];
    for (i, change) in changes.iter().enumerate() {
        let mut t = fixture();
        change(&mut t);
        assert!(encode(&IID, &t).is_none(), "change {i}");
    }
    assert!(encode(&[0; 16], &fixture()).is_none());
}
#[test]
fn full_table_fits() {
    let mut t = fixture();
    t.kind = 4;
    t.flags = 0x40;
    t.vtable_slots = 64;
    t.methods = (7..64)
        .map(|s| method(s, (0..8).map(|_| param(29, 1, 1)).collect()))
        .collect();
    assert_eq!(encode(&IID, &t).unwrap().len(), automation_abi::MAX_BYTES);
    t.methods.push(method(64, vec![]));
    t.vtable_slots += 1;
    assert!(encode(&IID, &t).is_none());
}
#[test]
fn c_decoder_consumes_rust_blob() {
    use std::{
        io::Write,
        process::{Command, Stdio},
    };
    let dir = std::env::temp_dir().join(format!("wxe-abi-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let exe = dir.join("decode");
    let result = Command::new("cc")
        .args([
            "-std=c99",
            "-Wall",
            "-Wextra",
            "-Werror",
            "tests/compat/windows_automation_abi.c",
            "-o",
        ])
        .arg(&exe)
        .status()
        .unwrap();
    assert!(result.success());
    let mut child = Command::new(&exe).stdin(Stdio::piped()).spawn().unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(&encode(&IID, &fixture()).unwrap())
        .unwrap();
    let status = child.wait().unwrap();
    std::fs::remove_file(exe).unwrap();
    std::fs::remove_dir(dir).unwrap();
    assert!(status.success());
}

#[allow(dead_code)]
#[path = "../../libs/libwxecore/src/typelib.rs"]
mod typelib;

#[test]
#[ignore = "set WXE_IDRIVER_EXE to the original InstallShield 11 driver"]
fn installshield_msi_server() {
    let image = std::fs::read(std::env::var("WXE_IDRIVER_EXE").unwrap()).unwrap();
    let lib = typelib::resource(&image).unwrap();
    let iid = [
        0x77, 0xe6, 0x02, 0xa3, 0x0f, 0x93, 0x5f, 0x44,
        0x95, 0x1c, 0xd1, 0x6c, 0x11, 0x9a, 0xe2, 0xc2,
    ];
    let info = sltg::lookup(lib, &iid).unwrap();
    assert_eq!(info.name, "IMsiServer");
    let bytes = encode(&iid, &info).unwrap();
    assert_eq!(&bytes[20..22], &[31, 24]);
    for (slot, index) in [(24, 1), (24, 2), (25, 1), (25, 2), (26, 3), (30, 2)] {
        let pos = 24 + (slot - 7) * 40 + 8 + index * 4;
        assert_eq!(&bytes[pos..pos + 4], &[3, 3, 1, 1]);
    }
}

#[test]
#[ignore = "set WXE_IDRIVER_EXE to the original InstallShield 11 driver"]
fn installshield_window_interfaces() {
    let image = std::fs::read(std::env::var("WXE_IDRIVER_EXE").unwrap()).unwrap();
    let lib = typelib::resource(&image).unwrap();
    let ui = 0xc206dc3d_b91d_4108_92c6_e3b24185afe4u128;
    let window3 = 0x002ed9d1_096a_4a1f_b91c_892cb7128203u128;
    let reboot = 0x559cecb9_8354_4884_9172_119fdad6538fu128;
    let guid = |id: u128| {
        let mut bytes = id.to_be_bytes();
        bytes[..4].reverse();
        bytes[4..6].reverse();
        bytes[6..8].reverse();
        bytes
    };
    let ui = guid(ui);
    let primary = sltg::lookup_local(lib, &ui).unwrap();
    assert_eq!(primary.results.len(), 1);
    let (slot, main) = primary.results[0];
    assert_eq!(slot, 7);
    for (iid, name, first, end) in [
        (ui, "ISetupUserInterface", 7, 10),
        (main, "ISetupMainWindow", 7, 20),
        (guid(window3), "ISetupMainWindow3", 7, 26),
        (guid(reboot), "ISetupRebootable", 3, 4),
    ] {
        let shape = sltg::lookup_local(lib, &iid).unwrap();
        assert_eq!(shape.info.name, name);
        assert_eq!(shape.first, first);
        assert_eq!(shape.info.vtable_slots, end);
        let bytes = automation_abi::encode_sltg_local(&iid, lib).expect(name);
        assert_eq!(&bytes[..3], b"WXL");
        assert!(encode(&iid, &shape.info).is_none());
    }
}

#[test]
#[ignore = "set WXE_IDRIVER_EXE to the original InstallShield 11 driver"]
fn installshield_service_provider() {
    let image = std::fs::read(std::env::var("WXE_IDRIVER_EXE").unwrap()).unwrap();
    let lib = typelib::resource(&image).unwrap();
    let iid = [
        0x78, 0x97, 0xce, 0xc9, 0x0c, 0x21, 0xb4, 0x4c, 0xb4, 0xf0, 0xf5, 0x89, 0xc3, 0xdd, 0xa0,
        0x0b,
    ];
    let shape = sltg::lookup_local(lib, &iid).unwrap();
    assert_eq!(shape.info.name, "ISetupServiceProvider");
    assert_eq!((shape.info.kind, shape.info.flags, shape.first), (3, 0, 3));
    assert!(encode(&iid, &shape.info).is_none());
    let blob = automation_abi::encode_sltg_local(&iid, lib).unwrap();
    assert_eq!(&blob[..4], b"WXL\x02");
    assert_eq!(&blob[20..24], &[6, 3, 0, 0]);
    assert_eq!(
        &blob[28..44],
        &[3, 1, 3, 3, 72, 1, 1, 1, 72, 1, 1, 1, 24, 2, 2, 1]
    );
    assert_eq!(
        &blob[68..88],
        &[4, 1, 4, 4, 72, 1, 1, 1, 72, 1, 1, 1, 13, 1, 0, 1, 3, 2, 1, 1]
    );
    assert_eq!(&blob[108..116], &[5, 1, 1, 1, 3, 1, 0, 1]);
    for name in ["QueryService", "Register", "Revoke"] {
        let mut bad = lib.to_vec();
        let method = shape.info.methods.iter().find(|m| m.name == name).unwrap();
        let offset = method.name.as_ptr() as usize - lib.as_ptr() as usize;
        bad[offset] = b'X';
        assert!(sltg::lookup_local(&bad, &iid).is_some());
        assert!(automation_abi::encode_sltg_local(&iid, &bad).is_none());
    }
}

#[test]
#[ignore = "set WXE_IDRIVER_EXE to the original InstallShield 11 driver"]
fn installshield_typeinfo_writable_values() {
    let image = std::fs::read(std::env::var("WXE_IDRIVER_EXE").unwrap()).unwrap();
    let lib = typelib::resource(&image).unwrap();
    for (iid, name, count) in [
        (
            0x639e4e84_5a2c_f749_baed_0457599f4f1eu128.to_be_bytes(),
            "ISetupInfo",
            4,
        ),
        (
            0xaabda94e_4fae_7d46_8ac0_325dca835d36u128.to_be_bytes(),
            "ISetupTextSubstitution3",
            11,
        ),
    ] {
        let local = sltg::lookup_local(lib, &iid).unwrap();
        assert_eq!(local.info.name, name);
        assert!(encode(&iid, &local.info).is_none());
        assert!(automation_abi::encode_sltg_local(&iid, lib).is_none());
        let blob = automation_abi::encode_sltg_typeinfo(&iid, lib).unwrap();
        assert_eq!(&blob[..4], b"WXT\x02");
        assert_eq!(&blob[20..24], &[7 + count, count, 0, 0]);
    }
}
