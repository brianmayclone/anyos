// SPDX-License-Identifier: MIT
use super::*;
use std::{fs, path::Path, println};

const SAMPLE: &str = r#"
; A package for two boards
[Version]
Signature = "$Windows NT$"
Provider  = %Maker%
DriverVer = 05/06/2021,1.2.3.4
CatalogFile = card.cat
CatalogFile.NTamd64 = card64.cat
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
fn hw(device: u16, subsystem: Option<[u16; 2]>, revision: u16) -> Hardware {
    Hardware { usb: false, vendor: 0x1234, device, subsystem, revision }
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
    assert_eq!(inf.catalog(), "card64.cat");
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
/// name of the file, vendor, device, subsystem vendor and device, and perhaps the revision
#[test]
fn finds_devices_in_vendor_packages() {
    let Ok(folder) = std::env::var("INF_FILES") else { return };
    let list = fs::read_to_string(Path::new(&folder).join("devices.txt")).unwrap();
    for line in list.lines() {
        let f: Vec<&str> = line.split_whitespace().collect();
        let n = |i: usize| u16::from_str_radix(f[i], 16).unwrap();
        let hw = Hardware { usb: false, vendor: n(1), device: n(2), subsystem: Some([n(3), n(4)]), revision: if f.len() > 5 { n(5) } else { 1 } };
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

struct Host;
impl signature::Crypto for Host {
    fn sha1(data: &[u8]) -> [u8; 20] {
        libtls::crypto::sha1::sha1(data)
    }
    fn sha256(data: &[u8]) -> [u8; 32] {
        libtls::crypto::sha256::sha256(data)
    }
    fn rsa(modulus: &[u8], exponent: &[u8], signature: &[u8], hash: &[u8; 32]) -> bool {
        use libtls::crypto::{bignum::BigUint, rsa};
        let key = rsa::RsaPublicKey {
            n: BigUint::from_be_bytes(modulus),
            e: BigUint::from_be_bytes(exponent),
        };
        rsa::verify_pkcs1_v15(&key, signature, hash, rsa::HashAlgorithm::Sha256)
    }
}
#[test]
fn checks_signature_catalogs() {
    use signature::Catalog;
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../third_party/virtio-win/viostor");
    let read = |name: &str| fs::read(root.join(name)).unwrap();
    let list = read("viostor.cat");
    let catalog = Catalog::verify::<Host>(&list).expect("trusted");
    let (driver, inf) = (read("viostor.sys"), read("viostor.inf"));
    assert!(catalog.covers::<Host>(&driver) && catalog.covers::<Host>(&inf));
    // One changed bit in a file
    for at in [0x400, driver.len() / 2] {
        let mut bad = driver.clone();
        bad[at] ^= 1;
        assert!(!catalog.covers::<Host>(&bad));
    }
    let mut bad = inf.clone();
    bad[100] ^= 1;
    assert!(!catalog.covers::<Host>(&bad));
    // One changed bit anywhere before the time stamp
    for at in (0..list.len() * 3 / 5).step_by(97) {
        let mut bad = list.clone();
        bad[at] ^= 0x10;
        if let Some(c) = Catalog::verify::<Host>(&bad) {
            assert!(c.covers::<Host>(&driver), "accepted a change at {at}");
        }
        Catalog::verify::<Host>(&list[..at]);
    }
}
/// Catalogs of vendor packages in the folder INF_FILES
#[test]
fn checks_vendor_catalogs() {
    let Ok(folder) = std::env::var("INF_FILES") else { return };
    let list = fs::read_to_string(Path::new(&folder).join("devices.txt")).unwrap();
    let mut files: Vec<&str> = list.lines().filter_map(|l| l.split_whitespace().next()).collect();
    files.dedup();
    for name in files {
        let inf = Path::new(&folder).join(name);
        let all: Vec<_> = fs::read_dir(inf.parent().unwrap()).unwrap().map(|e| e.unwrap().path()).collect();
        let cats = all.iter().filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("cat")));
        let good: Vec<_> = cats.filter_map(|p| signature::Catalog::verify::<Host>(&fs::read(p).unwrap())).collect();
        let covered = |p: &Path| good.iter().any(|c| c.covers::<Host>(&fs::read(p).unwrap()));
        let drivers = all.iter().filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("sys")));
        println!("{name}: {} catalogs, inf {}, drivers {:?}", good.len(), covered(&inf), drivers.map(|p| covered(p)).collect::<Vec<_>>());
    }
}

#[test]
fn finds_a_filter_for_a_usb_device() {
    let text = "[Version]\nSignature=\"$WINDOWS NT$\"\n[Manufacturer]\n%M%=R,NTamd64\n[R.NTamd64]\n\"Radio\"=I, USB\\VID_13D3&PID_3617\n[I.NT]\nCopyFiles=C\n[C]\na.sys\nfw.dat\n[I.NT.HW]\nAddReg=F\n[F]\nHKR,,LowerFilters,0x00010000,flt\nHKR,,%P%,0x00000,\"a.hex\"\n[I.NT.Services]\nAddService=tool,0x800,T\nAddService=flt,,S\n[T]\nServiceBinary=%13%\\t.exe\n[S]\nServiceBinary=%13%\\a.sys\nAddReg=P\n[P]\nHKR,Parameters,Power,0x00010001,1\n[Strings]\nM=\"R\"\nP=\"Patch\"\n";
    let radio = Hardware { usb: true, vendor: 0x13d3, device: 0x3617, subsystem: None, revision: 0 };
    let card = Hardware { usb: false, ..radio };
    assert!(mentions(text.as_bytes(), &[radio]) && !mentions(text.as_bytes(), &[card]));
    let inf = Inf::parse(text.as_bytes()).unwrap();
    assert!(inf.find(&card).is_none());
    let setup = inf.setup(&inf.find(&radio).unwrap()).unwrap();
    assert_eq!((setup.service.as_str(), setup.image.as_str()), ("flt", "a.sys"));
    assert_eq!(setup.files, ["a.sys", "fw.dat"]);
    assert_eq!(setup.values, [("Patch".into(), "a.hex".into()), ("Power".into(), "1".into())]);
}

#[test]
fn choices_of_the_user() {
    let text = b"device=8086:10D3\r\nskip=8087:0026\nskip=8087:zz\n\ndevice=1:2";
    assert_eq!(crate::chosen(text), [(0x8086, 0x10d3), (1, 2)]);
    assert_eq!(crate::skipped(text), [(0x8087, 0x0026)]);
    assert!(crate::skipped(b"").is_empty() && crate::skipped(b"\xff\xfe").is_empty());
}

const GRAPHICS: &str = r#"
[Version]
Signature="$WINDOWS NT$"
Class=Display
ClassGuid={4d36e968-e325-11ce-bfc1-08002be10318}
[Manufacturer]
%M%=Cards,NTamd64.10.0...16299
[Cards.NTamd64.10.0...16299]
"Card"=Section1, PCI\VEN_10DE&DEV_2B85&SUBSYS_41991458
[Section1]
CopyFiles=Kernel,User
AddReg=Libraries,More
[Kernel]
card.sys,,,0x100
[User]
card_um.dll,,,0x100
card_vk.json
tool.exe
[Libraries]
HKR,,UserModeDriverName,%MULTI%,%13%\card_um.dll,%13%\card_um.dll,"%13%\card_um.dll"
HKR,,VulkanDriverName,,%13%\card_vk.json
HKR,,Features,%MULTI%,one,two
HKR,Sub,Other,,x.dll
HKR,,Blob,1,01,02
[More]
HKR,,UserModeDriverName,0x00010008,extra.dll
[Section1.Services]
AddService=card,2,Service
[Service]
ServiceBinary=%13%\card.sys
[Strings]
M="Maker"
MULTI=0x00010000
"#;
#[test]
fn keeps_the_libraries_of_a_graphics_driver() {
    let card = Hardware { usb: false, vendor: 0x10de, device: 0x2b85, subsystem: Some([0x1458, 0x4199]), revision: 0xa1 };
    let inf = Inf::parse(GRAPHICS.as_bytes()).unwrap();
    let setup = inf.setup(&inf.find(&card).unwrap()).unwrap();
    assert!(setup.display && setup.image == "card.sys");
    assert_eq!(setup.needed().count(), 4);
    let um = "%13%\\card_um.dll";
    assert_eq!(setup.user, [
        ("UserModeDriverName".into(), std::vec![um.into(), um.into(), um.into(), "extra.dll".into()]),
        ("VulkanDriverName".into(), std::vec!["%13%\\card_vk.json".into()]),
    ]);
    // Another board of the same chip, and a class that only looks like it
    assert_eq!(inf.find(&Hardware { subsystem: Some([0x1458, 1]), ..card }), None);
    let other = GRAPHICS.replace("4d36e968", "4d36e972");
    let inf = Inf::parse(other.as_bytes()).unwrap();
    let setup = inf.setup(&inf.find(&card).unwrap()).unwrap();
    assert!(!setup.display && setup.user.is_empty());
    assert_eq!(setup.needed().collect::<Vec<_>>(), ["card.sys", "card_vk.json"]);
}
