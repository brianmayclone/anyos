// SPDX-License-Identifier: MIT
use super::*;
use std::{fs, path::Path, println};

const SAMPLE: &str = r#"
; A package for two boards
[Version]
Signature = "$Windows NT$"
Provider  = %Maker%
DriverVer = 05/06/2021,1.2.3.4
[Manufacturer]
%Maker% = Models, NTx86, NTamd64.6.1, NTamd64.10.0...17763, NTamd64.10.0...22000, NTamd64.10.0.3
[Models.NTx86]
%Card% = X86, PCI\VEN_1234&DEV_5678
[Models.NTamd64.6.1]
%Card% = Old, PCI\VEN_1234&DEV_5678
[Models.NTamd64.10.0...17763]
%Card% = Plain, PCI\VEN_1234&DEV_5678
"Board; special" = Board, pci\ven_1234&dev_5678&subsys_00aa1028 ; comment
[Models.NTamd64.10.0...22000]
%Card% = Later, PCI\VEN_1234&DEV_5678, PCI\VEN_1234&DEV_9999
[Models.NTamd64.10.0.3]
%Card% = Server, PCI\VEN_1234&DEV_5678&REV_01
[Plain.NT]
CopyFiles = Files, @extra.dat
AddReg = Base
AddReg = Own, Params
[Files]
card.sys
target.bin, source.bin,,2
[Base]
HKR,, Speed, 0, "1"
HKR,, Mask, 0x00010001, 0x10
HKR, Ndi\Params\*Flow, ParamDesc, 0, "Flow, control"
HKR, Ndi\Params\*Flow, Default, 0, "3"
HKR, Ndi\Params\*Flow\Enum, 3, 0, "All"
HKLM, Software\X, Y, 0, "no"
[Own]
HKR,, Speed, 0, "2"
HKR,, Table, 1, 01,0a,ff
[Params]
HKR,, *Flow, 0, "0"
[Plain.NT.Services]
AddService = other,, Other_Service
AddService = card, 0x2, Card_Service, Log
[Card_Service]
ServiceType = 1
ServiceBinary = %12%\CARD.sys
[Other_Service]
ServiceBinary = %12%\other.sys
[Strings]
Maker = "Test ""Maker"" Inc."
Card = "Card, fast"
"#;
fn hw(device: u16, subsystem: Option<[u16; 2]>, revision: u8) -> Hardware {
    Hardware { vendor: 0x1234, device, subsystem, revision }
}

#[test]
fn chooses_the_section_for_the_device() {
    let inf = Inf::parse(SAMPLE.as_bytes()).unwrap();
    let plain = inf.find(&hw(0x5678, None, 1)).unwrap();
    assert_eq!((plain.section.as_str(), plain.newer, plain.name.as_str()), ("Plain", false, "Card, fast"));
    let board = inf.find(&hw(0x5678, Some([0x1028, 0x00aa]), 1)).unwrap();
    assert_eq!((board.section.as_str(), board.name.as_str()), ("Board", "Board; special"));
    assert!(board < plain);
    // Only for a later system, but better than nothing
    let later = inf.find(&hw(0x9999, None, 0)).unwrap();
    assert!(later.newer && later.section == "Later" && plain < later);
    assert_eq!(inf.find(&hw(0x1111, None, 0)), None);
    assert_eq!(inf.provider(), "Test \"Maker\" Inc.");
    assert_eq!(inf.version(), ("05/06/2021".into(), "1.2.3.4".into()));
}
#[test]
fn collects_files_service_and_settings() {
    let inf = Inf::parse(SAMPLE.as_bytes()).unwrap();
    let setup = inf.setup(&inf.find(&hw(0x5678, None, 1)).unwrap()).unwrap();
    assert_eq!((setup.service.as_str(), setup.image.as_str()), ("card", "CARD.sys"));
    assert_eq!(setup.files, ["card.sys", "source.bin", "extra.dat"]);
    let value = |k: &str| setup.values.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str());
    assert_eq!(value("Speed"), Some("2"));
    assert_eq!(value("Mask"), Some("16"));
    assert_eq!(value("Table"), Some("hex:010aff"));
    assert_eq!(value("*Flow"), Some("0"));
    assert_eq!(setup.values.len(), 4);
    // No service: nothing to start
    let board = inf.find(&hw(0x5678, Some([0x1028, 0x00aa]), 1)).unwrap();
    assert_eq!(inf.setup(&board), None);
}
#[test]
fn reads_all_encodings() {
    let mut wide = std::vec![0xff, 0xfe];
    wide.extend(SAMPLE.encode_utf16().flat_map(u16::to_le_bytes));
    let mut big = std::vec![0xfe, 0xff];
    big.extend(SAMPLE.encode_utf16().flat_map(u16::to_be_bytes));
    let device = hw(0x5678, None, 1);
    for bytes in [&wide, &big] {
        assert_eq!(Inf::parse(bytes).unwrap().find(&device).unwrap().section, "Plain");
    }
    assert!(mentions(&wide, &[device]) && mentions(SAMPLE.as_bytes(), &[device]));
    assert!(!mentions(&wide, &[hw(0x4321, None, 0)]));
    assert!(Inf::parse(b"[Version]\nSignature=x").is_none() && Inf::parse(b"").is_none());
}
#[test]
fn survives_damaged_files() {
    let mut seed = 1u32;
    for _ in 0..30_000 {
        let mut bytes = SAMPLE.as_bytes().to_vec();
        for _ in 0..6 {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let at = (seed >> 8) as usize % bytes.len();
            bytes[at] = b"[]%\",=;\n\\\xff"[(seed >> 4) as usize % 10];
        }
        if let Some(inf) = Inf::parse(&bytes) {
            if let Some(found) = inf.find(&hw(0x5678, Some([0x1028, 0x00aa]), 1)) {
                inf.setup(&found);
            }
        }
    }
}
/// Vendor packages in the folder INF_FILES, one line per file and device:
/// name of the file, vendor, device, subsystem vendor and device
#[test]
fn finds_devices_in_vendor_packages() {
    let Ok(folder) = std::env::var("INF_FILES") else { return };
    let list = fs::read_to_string(Path::new(&folder).join("devices.txt")).unwrap();
    for line in list.lines() {
        let f: Vec<&str> = line.split_whitespace().collect();
        let n = |i: usize| u16::from_str_radix(f[i], 16).unwrap();
        let hw = Hardware { vendor: n(1), device: n(2), subsystem: Some([n(3), n(4)]), revision: 1 };
        let bytes = fs::read(Path::new(&folder).join(f[0])).unwrap();
        assert!(mentions(&bytes, &[hw]), "{line}");
        let inf = Inf::parse(&bytes).unwrap();
        let found = inf.find(&hw).unwrap_or_else(|| panic!("no match: {line}"));
        let setup = inf.setup(&found).unwrap_or_else(|| panic!("no setup: {line} {found:?}"));
        println!(
            "{} rank {}{} | {} | {} {} | {} values | {:?}",
            f[0], found.rank, if found.newer { " newer" } else { "" }, found.name,
            setup.service, setup.image, setup.values.len(), setup.files
        );
        assert!(Path::new(&folder).join(f[0]).parent().unwrap().join(&setup.image).exists()
            || setup.files.iter().any(|x| x.eq_ignore_ascii_case(&setup.image)));
    }
}
