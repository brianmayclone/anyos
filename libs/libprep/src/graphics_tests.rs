use super::*;
use std::{cell::RefCell, collections::BTreeMap, format, path::PathBuf, string::ToString, vec};

const IDS: [&str; 3] = [
    "00000000-0000-4000-8000-000000000001",
    "00000000-0000-4000-8000-000000000002",
    "00000000-0000-4000-8000-000000000003",
];
fn row(id: &str, version: &str, bytes: usize) -> String {
    format!(
        "<tr id=\"{id}_R0\"><td id=\"{id}_C1_R0\"><a id='{id}_link'>Display {version}</a></td><td id=\"{id}_C2_R0\">Windows 10</td>\
         <td id=\"{id}_C3_R0\">Drivers (Video)</td><td id=\"{id}_C4_R0\">1/2/2026</td><td id=\"{id}_C5_R0\">{version}</td>\
         <span id=\"{id}_originalSize\">{bytes}</span></tr>"
    )
}
/// Answers from a list and notes what was asked
#[derive(Default)]
struct Pages(BTreeMap<String, String>, RefCell<Vec<String>>);
impl Net for Pages {
    type Error = String;
    fn text(&self, url: &str, _: Option<&str>) -> Result<String, String> {
        self.1.borrow_mut().push(url.into());
        Ok(self.0.get(url).cloned().unwrap_or_else(|| "busy".into()))
    }
    fn bytes(&self, _: &str, _: usize, _: &mut dyn FnMut(u64, u64)) -> Result<Vec<u8>, String> {
        unreachable!()
    }
    fn look(&self, _: &str) -> Result<(String, u64, String), String> {
        unreachable!()
    }
    fn wait(&self, _: u64) -> Result<(), String> {
        Ok(())
    }
    fn odd(what: &str) -> String {
        what.into()
    }
    fn damaged() -> String {
        "damaged".into()
    }
}
const CARD: Card = Card { vendor: 0x10de, device: 0x2f04, board: Some([0x1028, 0x5320]), revision: 0xa1 };
fn about(pages: &mut Pages, id: &str, devices: &str) {
    pages.0.insert(catalog::details(id), format!("<div {}>{devices}</div>", catalog::DEVICES));
}

#[test]
fn offers_what_serves_the_board() {
    let mut net = Pages::default();
    let rows = "_updateMatches\"".to_string() + &row(IDS[0], "3.0.0.0", 9) + &row(IDS[1], "2.0.0.0", 9) + &row(IDS[2], "1.0.0.0", 9);
    net.0.insert(catalog::search_board(0x10de, 0x2f04, [0x1028, 0x5320]), "_noResultText\"".into());
    net.0.insert(catalog::search(false, 0x10de, 0x2f04), rows);
    about(&mut net, IDS[0], "pci\\ven_10de&dev_2f04&subsys_00011043");
    about(&mut net, IDS[1], "pci\\ven_10de&amp;dev_2f04&amp;subsys_53201028");
    about(&mut net, IDS[2], "pci\\ven_10de&dev_2f04");
    let versions = |card: &Card| offers(&net, card).unwrap().into_iter().map(|e| e.version).collect::<Vec<_>>();
    assert_eq!(versions(&CARD), ["2.0.0.0", "1.0.0.0"]);
    // Nobody knows the board: only the driver for all of them
    assert_eq!(versions(&Card { board: None, ..CARD }), ["1.0.0.0"]);
}
#[test]
fn a_busy_catalog_is_no_missing_driver() {
    let net = Pages::default();
    assert_eq!(offers(&net, &CARD), Err("catalog".into()));
    assert_eq!(net.1.borrow().len(), 4);
}
#[test]
fn larger_archives_are_left_out() {
    let mut net = Pages::default();
    let rows = "_updateMatches\"".to_string() + &row(IDS[0], "3.0.0.0", ARCHIVE_LIMIT + 1);
    net.0.insert(catalog::search_board(0x10de, 0x2f04, [0x1028, 0x5320]), rows.clone());
    net.0.insert(catalog::search(false, 0x10de, 0x2f04), rows);
    assert_eq!(offers(&net, &CARD), Ok(vec![]));
}
#[test]
fn only_cards_that_start_their_driver() {
    assert!(CARD.served());
    assert!(!Card { vendor: 0x1af4, ..CARD }.served() && !Card { vendor: 0x102b, ..CARD }.served());
    assert_eq!(CARD.place(), "System/Drivers/nt/10de-2f04");
}

struct Memory(Vec<(String, u64)>, BTreeMap<String, Vec<u8>>);
impl Memory {
    fn new(files: &[(&str, &[u8])]) -> Self {
        let all: BTreeMap<String, Vec<u8>> = files.iter().map(|(n, b)| (n.to_string(), b.to_vec())).collect();
        Self(all.iter().map(|(n, b)| (n.clone(), b.len() as u64)).collect(), all)
    }
}
impl Folder for Memory {
    fn files(&self) -> &[(String, u64)] {
        &self.0
    }
    fn load(&self, path: &str) -> Option<Vec<u8>> {
        self.1.get(path).cloned()
    }
}
const INF: &[u8] = b"[Version]\nSignature=\"$WINDOWS NT$\"\nClass=Display\nClassGuid={4d36e968-e325-11ce-bfc1-08002be10318}\nCatalogFile=a.cat\n\
[Manufacturer]\nX=M,NTamd64\n[M.NTamd64]\n\"Card\"=I,PCI\\VEN_10DE&DEV_2F04\n[I]\nCopyFiles=F\n[F]\na.sys\n\
[I.Services]\nAddService=a,2,S\n[S]\nServiceBinary=%13%\\a.sys\n";
#[test]
fn nothing_without_a_signature() {
    let inf = Inf::parse(INF).unwrap();
    assert!(inf.setup(&inf.find(&CARD.hardware()).unwrap()).unwrap().display);
    assert!(pick(&Memory::new(&[("a.inf", INF), ("a.sys", b"MZ")]), &CARD).is_none());
    assert!(pick(&Memory::new(&[("a.inf", INF), ("a.sys", b"MZ"), ("a.cat", b"0")]), &CARD).is_none());
}
/// Intel writes `"Intel(R) HD Graphics" "530"`.
#[test]
fn a_name_in_several_parts_is_stored_without_quotes() {
    let text = String::from_utf8_lossy(INF).replace("\"Card\"=", "%Name%=") + "[Strings]\nName=\"HD Graphics\" \"530\"\n";
    let inf = Inf::parse(text.as_bytes()).unwrap();
    let fit = inf.find(&CARD.hardware()).unwrap();
    assert!(fit.name.contains('"'));
    let notes = libwindrivers::package::notes("a.inf", ["X", "1", "0"], &fit, &inf.setup(&fit).unwrap());
    assert!(notes.contains("\nname=HD Graphics 530\n"), "{notes}");
}

/// A real package: `ANYOS_GRAPHICS=folder ANYOS_CARD=8086:1912 cargo test -- --ignored`
struct Disk(PathBuf, Vec<(String, u64)>, Option<String>);
impl Folder for Disk {
    fn files(&self) -> &[(String, u64)] {
        &self.1
    }
    /// One byte in the middle of one file is another one.
    fn load(&self, path: &str) -> Option<Vec<u8>> {
        let mut data = std::fs::read(self.0.join(path)).ok()?;
        if self.2.as_deref() == Some(path) {
            let middle = data.len() / 2;
            data[middle] ^= 1;
        }
        Some(data)
    }
}
fn tree(root: &std::path::Path, inside: &str, out: &mut Vec<(String, u64)>) {
    for e in std::fs::read_dir(root.join(inside)).unwrap().flatten() {
        let path = format!("{inside}{}", e.file_name().to_str().unwrap());
        if e.path().is_dir() { tree(root, &(path + "/"), out) } else { out.push((path, e.metadata().unwrap().len())) }
    }
}
#[test]
#[ignore]
fn a_real_package_is_whole_and_no_changed_file_passes() {
    let root = PathBuf::from(std::env::var("ANYOS_GRAPHICS").unwrap());
    let id = std::env::var("ANYOS_CARD").unwrap();
    let n: Vec<u16> = id.split(':').map(|n| u16::from_str_radix(n, 16).unwrap()).collect();
    let card = Card { vendor: n[0], device: n[1], board: (n.len() == 4).then(|| [n[2], n[3]]), revision: 0 };
    let mut files = Vec::new();
    tree(&root, "", &mut files);
    let mut disk = Disk(root, files, None);
    let good = pick(&disk, &card).unwrap();
    let conf = String::from_utf8(good.read(&disk, CONF).unwrap()).unwrap();
    assert!(conf.starts_with(&format!("device={:04X}:{:04X}\nclass=display\ninf=", n[0], n[1])) && conf.contains("\nuser="));
    assert!(good.names.iter().all(|n| good.read(&disk, n).is_some()));
    // Each kind of file in turn: a changed INF, list or driver ends the choice,
    // another changed file the reading.
    let plain = |n: &str| locate(&disk.1, &good.inside, n).map(|(p, _)| p.clone());
    let path = |n: &str| plain(n).or_else(|| plain(&packed(n)?));
    let fixed: Vec<String> = good.known.keys().chain([&good.image]).filter_map(|n| path(n)).collect();
    let other = good.names.iter().filter_map(|n| path(n)).find(|p| !fixed.contains(p)).unwrap();
    assert_eq!(fixed.len(), 3);
    for p in fixed {
        disk.2 = Some(p);
        assert!(pick(&disk, &card).is_none(), "{:?}", disk.2);
    }
    disk.2 = Some(other.clone());
    let good = pick(&disk, &card).unwrap();
    assert!(good.read(&disk, &base(&other).to_ascii_lowercase()).is_none());
    println!("{} {}: {} files", good.name, good.version, good.names.len());
}
