// SPDX-License-Identifier: MIT
//! Install, query, repeat and remove a package whose payload lies next to it.
//! WXE_MEDIA_MSI names such a package, WXE_MEDIA_DRIVE an existing directory
//! on a volume with room for the product, WXE_MEDIA_CODE its product code and
//! WXE_MEDIA_TARGET the default installation directory with a final backslash. Nothing from the package runs. The
//! client below answers every callback and records it.
use super::fs;
use std::collections::BTreeMap;
use std::io::{Cursor, Read};

#[derive(Default)]
struct Client {
    seen: usize,
    reply: Cursor<Vec<u8>>,
    location: &'static str,
    session: Vec<u16>,
}

thread_local! {
    static CALLS: std::cell::RefCell<Vec<String>> = Default::default();
    static REGISTRY: std::cell::RefCell<BTreeMap<String, Vec<u8>>> = Default::default();
    static FAIL: std::cell::RefCell<Option<&'static str>> = Default::default();
}

fn text(units: &[u8]) -> String {
    let words: Vec<_> = units.chunks_exact(2).map(|p| u16::from_le_bytes([p[0], p[1]])).collect();
    String::from_utf16(&words).unwrap()
}

impl Client {
    fn answer(&mut self) -> Vec<u8> {
        let request = fs::OUTPUT.with(|pipe| pipe.borrow()[self.seen..].to_vec());
        self.seen += request.len();
        let field = |i: usize| {
            u32::from_le_bytes(request[4 * i..4 * i + 4].try_into().unwrap()) as usize
        };
        let words = |values: &[u32]| values.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<_>>();
        let log = |line: String| CALLS.with(|calls| calls.borrow_mut().push(line));
        match field(0) {
            0x5256473b => {
                let mut reply = words(&[self.location.len() as u32]);
                reply.extend(self.location.encode_utf16().flat_map(u16::to_le_bytes));
                reply
            }
            0x52564735 => {
                let name = text(&request[12..12 + 2 * field(1)]);
                let initial = &request[12 + 2 * field(1)..];
                if !initial.is_empty() {
                    self.session =
                        initial.chunks_exact(2).map(|p| u16::from_le_bytes([p[0], p[1]])).collect();
                }
                log(name.clone());
                if name == "SetARPINSTALLLOCATION" {
                    let mut target = std::env::var("WXE_MEDIA_TARGET").unwrap();
                    let all = String::from_utf16(&self.session).unwrap();
                    let mut pairs = all.split('\0');
                    while let (Some(key), Some(value)) = (pairs.next(), pairs.next()) {
                        if key == "INSTALLDIR" {
                            target = value.into();
                        }
                    }
                    let pair = format!("ARPINSTALLLOCATION\0{target}\0");
                    self.session.extend(pair.encode_utf16());
                }
                let mut reply = words(&[0, self.session.len() as u32]);
                reply.extend(self.session.iter().flat_map(|w| w.to_le_bytes()));
                reply
            }
            0x52564736 => {
                let name = text(&request[16..16 + 2 * field(2)]);
                let data = text(&request[16 + 2 * field(2)..]);
                log(format!("{name} {} {data}", field(1)));
                let status = FAIL.with(|fail| *fail.borrow() == Some(name.as_str())) as u32;
                words(&[1603 * status, 1])
            }
            op @ 0x52564731..=0x52564733 => {
                let at = 16 + 2 * (field(2) + field(3));
                let key = format!("{} {}", field(1), text(&request[16..at]));
                REGISTRY.with(|registry| {
                    let mut registry = registry.borrow_mut();
                    let value = request.get(at..).unwrap_or_default().to_vec();
                    match op {
                        0x52564731 => match registry.get(&key) {
                            Some(value) => {
                                let kind = u32::from_le_bytes(value[..4].try_into().unwrap());
                                let mut reply = words(&[0, kind, value.len() as u32 - 8]);
                                reply.extend_from_slice(&value[8..]);
                                reply
                            }
                            None => words(&[2, 0, 0]),
                        },
                        0x52564732 => {
                            assert!(registry.insert(key, value).is_none());
                            words(&[0, 0, 0])
                        }
                        _ => {
                            assert_eq!(registry.remove(&key), Some(value));
                            words(&[0, 0, 0])
                        }
                    }
                })
            }
            other => panic!("unexpected request {other:#x}"),
        }
    }
}

impl Read for Client {
    fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
        let n = self.reply.read(out)?;
        if n != 0 || out.is_empty() {
            return Ok(n);
        }
        self.reply = Cursor::new(self.answer());
        self.reply.read(out)
    }
}

fn exchange(op: u16, data: Vec<u8>, properties: &str) -> u32 {
    let mut request = op.to_le_bytes().to_vec();
    request.extend_from_slice(&(properties.encode_utf16().count() as u16).to_le_bytes());
    request.extend_from_slice(&(data.len() as u32).to_le_bytes());
    request.extend_from_slice(&data);
    request.extend(properties.encode_utf16().flat_map(u16::to_le_bytes));
    let client = Client { location: r"C:\Setup\", ..Client::default() };
    CALLS.with(|calls| calls.borrow_mut().clear());
    fs::OUTPUT.with(|pipe| pipe.borrow_mut().clear());
    fs::INPUT.with(|pipe| *pipe.borrow_mut() = Some(Box::new(Cursor::new(request).chain(client))));
    super::msi::worker::run();
    fs::INPUT.with(|pipe| *pipe.borrow_mut() = None);
    let reply = fs::OUTPUT.with(|pipe| std::mem::take(&mut *pipe.borrow_mut()));
    let end = if op == 3 && reply.len() >= 260 { reply.len() - 256 } else { reply.len() };
    u32::from_le_bytes(reply[end - 4..end].try_into().unwrap())
}

fn tree(root: &std::path::Path) -> Vec<String> {
    let mut found = Vec::new();
    let mut open = vec![root.to_path_buf()];
    while let Some(dir) = open.pop() {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            let name = path.strip_prefix(root).unwrap().to_str().unwrap().to_string();
            if name != "Setup" {
                if path.is_dir() {
                    open.push(path);
                }
                found.push(name);
            }
        }
    }
    found.sort();
    found
}

#[test]
#[ignore = "requires WXE_MEDIA_MSI and WXE_MEDIA_DRIVE"]
fn external_media_round_trip() {
    let package = std::path::PathBuf::from(std::env::var("WXE_MEDIA_MSI").unwrap());
    let options = std::env::var("WXE_MEDIA_OPTIONS").unwrap_or_default();
    let root = std::path::Path::new(&std::env::var("WXE_MEDIA_DRIVE").unwrap())
        .join(format!("media-{}", std::process::id()));
    for dir in ["Windows/Temp", "Program Files (x86)"] {
        std::fs::create_dir_all(root.join(dir)).unwrap();
    }
    std::os::unix::fs::symlink(package.parent().unwrap(), root.join("Setup")).unwrap();
    fs::DRIVE.with(|drive| *drive.borrow_mut() = root.to_str().unwrap().into());
    // The generated runtime that a redistributable package replaces.
    if std::env::var_os("WXE_MEDIA_RUNTIME").is_some() {
        std::fs::create_dir_all(root.join("Windows/System32")).unwrap();
        std::fs::write(root.join("Windows/System32/vcruntime140.dll"), b"generated").unwrap();
    }
    let content = |root: &std::path::Path| std::fs::read(root.join("Windows/System32/vcruntime140.dll")).ok();
    let original = content(&root);
    let bytes = std::fs::read(&package).unwrap();
    let before = tree(&root);
    let time = std::time::Instant::now();
    let report = |what: &str, status: u32| {
        println!("{what}: {status} after {:?}", time.elapsed());
        CALLS.with(|calls| calls.borrow().iter().for_each(|call| println!("  {call}")));
    };
    // A failing action late in the script has to undo everything.
    if let Ok(name) = std::env::var("WXE_MEDIA_FAIL") {
        FAIL.with(|fail| *fail.borrow_mut() = Some(name.leak()));
        let status = exchange(1, bytes.clone(), &options);
        report("failed install", status);
        FAIL.with(|fail| *fail.borrow_mut() = None);
        assert_eq!((status, tree(&root)), (1603, before.clone()));
        assert!(REGISTRY.with(|registry| registry.borrow().is_empty()));
    }
    let status = exchange(1, bytes.clone(), &options);
    report("install", status);
    assert_eq!(status, 0);
    let after = tree(&root);
    println!("{} entries", after.len());
    after.iter().filter(|name| name.ends_with(".lnk")).for_each(|name| println!("  {name}"));
    REGISTRY.with(|registry| registry.borrow().keys().for_each(|key| println!("  {key}")));
    // Later requests may not depend on the media.
    let code = std::env::var("WXE_MEDIA_CODE").unwrap().into_bytes();
    std::fs::remove_file(root.join("Setup")).unwrap();
    report("query", exchange(3, code.clone(), ""));
    let status = exchange(2, code, "");
    report("remove", status);
    assert_eq!((status, tree(&root)), (0, before));
    assert_eq!(content(&root), original);
    assert!(REGISTRY.with(|registry| registry.borrow().is_empty()));
    std::fs::remove_dir_all(root).unwrap();
}
