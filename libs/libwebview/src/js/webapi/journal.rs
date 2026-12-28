//! The files behind `indexedDB`.
//!
//! Each database has a file in the storage folder. It starts with a header:
//! origin, name, a number of the file, version and object stores. The records
//! follow. Every finished transaction adds one frame, so it is there as a
//! whole or not at all. A frame has its length and a checksum before it.
//! What was cut off, for example by a power failure, is left out.
//!
//! Every page has the content in memory. `indexeddb.js` reads what other pages
//! of the origin have added before it starts a transaction. From time to time
//! the file is written anew, without what was replaced. It gets another number
//! then.

use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicU32, Ordering};

#[cfg(not(feature = "host"))]
use libstd::sync::Mutex;
#[cfg(feature = "host")]
use std::sync::Mutex;

use anyos_std::fs;
use libjs::vm::packed::{self, Host};
use libjs::{JsValue, Vm};

use super::super::fetch::snapshot_buffer;
use super::super::window::{blob_data, make_blob_object};

const MAGIC: &[u8] = b"surfidb1";
/// Length and checksum.
const FRAME: usize = 8;
/// Records in a frame of a new file.
const TOGETHER: usize = 500;
/// What all databases of an origin may take.
const LARGEST: u64 = 512 << 20;

/// Number and length of the files, as this program last saw them.
static KNOWN: Mutex<BTreeMap<String, (String, u64)>> = Mutex::new(BTreeMap::new());

#[cfg(all(test, feature = "host"))]
std::thread_local! {
    pub(super) static FOLDER: core::cell::RefCell<Option<String>> = const { core::cell::RefCell::new(None) };
}

/// surf-host shows pages as if for the first time, unless it is told where to
/// keep their data.
#[cfg(feature = "host")]
fn folder() -> Option<String> {
    #[cfg(test)]
    return FOLDER.with(|folder| folder.borrow().clone());
    #[cfg(not(test))]
    std::env::var("SURF_HOST_STORAGE").ok()
}

#[cfg(not(feature = "host"))]
fn folder() -> Option<String> {
    Some(super::super::storage::folder())
}

/// The function `__journal` of a window, which only reaches the files of its
/// own origin.
pub(in crate::js) fn install(window: &JsValue, origin: &str) {
    let function = super::native_fn("journal", native);
    if let JsValue::Function(function) = &function {
        function.borrow_mut().bound_args.push(JsValue::String(origin.into()));
    }
    window.set_hidden_property("__journal".into(), function);
}

fn native(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let text = |index: usize| args.get(index).map(JsValue::to_js_string).unwrap_or_default();
    let value = |index: usize| args.get(index).cloned().unwrap_or(JsValue::Undefined);
    let (origin, task) = (text(0), text(1));
    match task.as_str() {
        "pack" => {
            let packed = packed::pack(vm, &value(2), HOST);
            return packed.map_or(JsValue::Null, |bytes| snapshot_buffer(vm, &bytes));
        }
        "unpack" => {
            let bytes = super::super::http::buffer_bytes(&value(2)).unwrap_or_default();
            return packed::unpack(vm, &bytes, HOST).unwrap_or(JsValue::Undefined);
        }
        _ => {}
    }
    let folder = if origin.is_empty() { None } else { folder() };
    let Some(folder) = folder else { return JsValue::Null };
    let Ok(mut known) = KNOWN.lock() else { return JsValue::Null };
    let mut place = Place { path: file_path(&folder, &origin, &text(2)), folder, origin, name: text(2), known: &mut known };
    let length = |index: usize| value(index).to_number() as u64;
    match task.as_str() {
        "kept" => JsValue::Bool(true),
        "names" => place.names(vm),
        "read" => place.read(vm, &text(3), length(4)).unwrap_or(JsValue::Null),
        "add" => match place.add(vm, &text(3), length(4), &value(5)) {
            Added::Until(end) => JsValue::Number(end as f64),
            Added::Late => JsValue::Null,
            Added::Failed => JsValue::Bool(false),
        },
        "write" => {
            let written = place.write(vm, &text(3), length(4), [value(5), value(6)], &value(7));
            written.map_or(JsValue::Null, |(number, end)| {
                JsValue::new_array([JsValue::String(number.into()), JsValue::Number(end as f64)].into())
            })
        }
        "remove" => {
            fs::unlink(&place.path);
            place.known.remove(&place.path);
            JsValue::Undefined
        }
        _ => JsValue::Null,
    }
}

/// Files of the browser that a page can store.
const HOST: Host = Host {
    pack: |value| {
        let data = blob_data(value)?;
        let mut out = Vec::new();
        for name in ["type", "name", "lastModified"] {
            let part = value.get_property(name);
            let text = if part.is_undefined() { String::from("-") } else { format!("+{}", part.to_js_string()) };
            out.extend((text.len() as u32).to_le_bytes());
            out.extend(text.as_bytes());
        }
        out.extend_from_slice(&data.borrow());
        Some(out)
    },
    unpack: |vm, mut bytes| {
        let mut parts = [const { None }; 3];
        for part in &mut parts {
            let (length, rest) = bytes.split_first_chunk::<4>()?;
            let (text, rest) = rest.split_at_checked(u32::from_le_bytes(*length) as usize)?;
            *part = core::str::from_utf8(text).ok()?.strip_prefix('+').map(String::from);
            bytes = rest;
        }
        let [kind, name, modified] = parts;
        let blob = make_blob_object(vm, bytes.to_vec(), kind.unwrap_or_default());
        if let Some(name) = name {
            blob.set_property("name".into(), JsValue::String(name.into()));
            let modified = JsValue::String(modified.unwrap_or_default().into()).to_number();
            blob.set_property("lastModified".into(), JsValue::Number(modified));
            blob.set_property("webkitRelativePath".into(), JsValue::String("".into()));
            let window = vm.get_global("window");
            let class = vm.get_property_invoking_getter(&window, "File");
            let class = vm.get_property_with_proto(&class, "prototype");
            if let (JsValue::Object(blob), JsValue::Object(class)) = (&blob, class) {
                blob.borrow_mut().prototype = Some(class);
            }
        }
        Some(blob)
    },
};

/// FNV-1a with 64 bits. The header tells if two names had the same.
fn hashed(text: &str) -> String {
    let run = |start: u64| text.bytes().fold(start, |hash, byte| (hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01B3));
    format!("{:016x}", run(0xCBF2_9CE4_8422_2325))
}

fn file_path(folder: &str, origin: &str, name: &str) -> String {
    format!("{folder}/surf_idb_{}_{}.dat", hashed(origin), hashed(name))
}

fn frame(out: &mut Vec<u8>, payload: &[u8]) {
    out.extend((payload.len() as u32).to_le_bytes());
    out.extend(libzip::crc32::crc32(payload).to_le_bytes());
    out.extend_from_slice(payload);
}

/// The content of the frame at the start, and the bytes after it.
fn next_frame(bytes: &[u8]) -> Option<(&[u8], &[u8])> {
    let (length, rest) = bytes.split_first_chunk::<4>()?;
    let (sum, rest) = rest.split_first_chunk::<4>()?;
    let (payload, rest) = rest.split_at_checked(u32::from_le_bytes(*length) as usize)?;
    (libzip::crc32::crc32(payload) == u32::from_le_bytes(*sum)).then_some((payload, rest))
}

fn size(path: &str) -> Option<u64> {
    let mut stat = [0u32; 7];
    (fs::stat(path, &mut stat) == 0).then(|| u64::from(stat[1]))
}

fn load(path: &str, most: usize) -> Option<Vec<u8>> {
    let file = fs::open(path, 0);
    if file == u32::MAX {
        return None;
    }
    let mut bytes = Vec::new();
    loop {
        let start = bytes.len();
        let step = most.saturating_sub(start).min(1 << 20);
        if step == 0 {
            break;
        }
        bytes.resize(start + step, 0);
        let count = fs::read(file, &mut bytes[start..]);
        bytes.truncate(start + if count == u32::MAX { 0 } else { count as usize });
        if bytes.len() == start {
            break;
        }
    }
    fs::close(file);
    Some(bytes)
}

/// Replace a file, which is never seen half written.
fn replace(path: &str, bytes: &[u8]) -> bool {
    let new = format!("{path}.{}", anyos_std::process::getpid());
    if fs::write_bytes(&new, bytes).is_err() {
        fs::unlink(&new);
        return false;
    }
    if fs::rename(&new, path) != 0 {
        fs::unlink(path);
        return fs::rename(&new, path) == 0;
    }
    true
}

enum Added {
    Until(u64),
    /// Another page has changed the file.
    Late,
    Failed,
}

struct Header {
    name: String,
    number: String,
    version: JsValue,
    stores: JsValue,
}

struct Place<'a> {
    folder: String,
    path: String,
    origin: String,
    name: String,
    known: &'a mut BTreeMap<String, (String, u64)>,
}

impl Place<'_> {
    fn header(&self, vm: &mut Vm, payload: &[u8]) -> Option<Header> {
        let JsValue::Array(parts) = packed::unpack(vm, payload, HOST)? else { return None };
        let parts = parts.borrow().to_dense_vec();
        let [origin, name, number, version, stores] = <[JsValue; 5]>::try_from(parts).ok()?;
        (origin.to_js_string() == self.origin).then(|| Header {
            name: name.to_js_string(),
            number: number.to_js_string(),
            version,
            stores,
        })
    }

    /// Whether the file is still the one that a page knows.
    fn is_same(&self, number: &str, end: u64) -> bool {
        self.known.get(&self.path).is_some_and(|(known, length)| known == number && *length == end)
            && size(&self.path) == Some(end)
    }

    fn read(&mut self, vm: &mut Vm, number: &str, end: u64) -> Option<JsValue> {
        if self.is_same(number, end) {
            return None;
        }
        let news = JsValue::new_object();
        let set = |name: &str, value: JsValue| news.set_property(name.into(), value);
        let bytes = load(&self.path, usize::MAX).unwrap_or_default();
        let first = bytes.strip_prefix(MAGIC).and_then(next_frame);
        let header = first.and_then(|(payload, _)| self.header(vm, payload)).filter(|header| header.name == self.name);
        let (Some(header), Some((_, mut rest))) = (header, first) else {
            self.known.remove(&self.path);
            if number.is_empty() || number == "null" {
                return None;
            }
            // Deleted meanwhile.
            set("file", JsValue::Null);
            set("end", JsValue::Number(0.0));
            set("lines", JsValue::new_array(Vec::new()));
            return Some(news);
        };
        if header.number == number {
            if let Some(added) = usize::try_from(end).ok().and_then(|end| bytes.get(end..)) {
                rest = added;
            }
        } else {
            set("version", header.version);
            set("stores", header.stores);
        }
        let mut lines = Vec::new();
        while let Some((payload, after)) = next_frame(rest) {
            let Some(content) = packed::unpack(vm, payload, HOST) else { break };
            lines.push(content);
            rest = after;
        }
        let mut length = bytes.len();
        if !rest.is_empty() {
            // Nothing can follow a damaged frame.
            length -= rest.len();
            if !replace(&self.path, &bytes[..length]) {
                return None;
            }
        }
        self.known.insert(self.path.clone(), (header.number.clone(), length as u64));
        set("file", JsValue::String(header.number.into()));
        set("end", JsValue::Number(length as f64));
        set("lines", JsValue::new_array(lines));
        Some(news)
    }

    fn add(&mut self, vm: &mut Vm, number: &str, end: u64, lines: &JsValue) -> Added {
        if !self.is_same(number, end) {
            return Added::Late;
        }
        let Some(payload) = packed::pack(vm, lines, HOST) else { return Added::Failed };
        let after = end + (FRAME + payload.len()) as u64;
        if after > LARGEST {
            return Added::Failed;
        }
        let mut bytes = Vec::with_capacity(FRAME + payload.len());
        frame(&mut bytes, &payload);
        let file = fs::open(&self.path, fs::O_WRITE | fs::O_APPEND);
        if file == u32::MAX {
            return Added::Failed;
        }
        let mut rest = &bytes[..];
        while !rest.is_empty() {
            let count = fs::write(file, rest) as usize;
            if count == 0 || count > rest.len() {
                break;
            }
            rest = &rest[count..];
        }
        fs::close(file);
        if !rest.is_empty() || size(&self.path) != Some(after) {
            // A full disk, for example. The next reading cuts the rest off.
            self.known.remove(&self.path);
            return Added::Failed;
        }
        self.known.insert(self.path.clone(), (String::from(number), after));
        Added::Until(after)
    }

    /// A new file with all of the content. If `number` names a file, it has to
    /// be the current one.
    fn write(&mut self, vm: &mut Vm, number: &str, end: u64, schema: [JsValue; 2], lines: &JsValue) -> Option<(String, u64)> {
        static COUNT: AtomicU32 = AtomicU32::new(0);
        if number != "null" && !self.is_same(number, end) {
            return None;
        }
        let count = COUNT.fetch_add(1, Ordering::Relaxed);
        let made = format!("{}-{}-{count}", anyos_std::process::getpid(), anyos_std::sys::uptime_ms());
        let [version, stores] = schema;
        let text = |text: &str| JsValue::String(text.into());
        let header = JsValue::new_array([text(&self.origin), text(&self.name), text(&made), version, stores].into());
        let mut bytes = MAGIC.to_vec();
        frame(&mut bytes, &packed::pack(vm, &header, HOST)?);
        let JsValue::Array(lines) = lines else { return None };
        for part in lines.borrow().to_dense_vec().chunks(TOGETHER) {
            frame(&mut bytes, &packed::pack(vm, &JsValue::new_array(part.to_vec()), HOST)?);
        }
        let others: u64 = self.files().iter().filter(|path| **path != self.path).filter_map(|path| size(path)).sum();
        if others + bytes.len() as u64 > LARGEST || !replace(&self.path, &bytes) {
            return None;
        }
        self.known.insert(self.path.clone(), (made.clone(), bytes.len() as u64));
        Some((made, bytes.len() as u64))
    }

    /// The files of all databases of the origin.
    fn files(&self) -> Vec<String> {
        let start = format!("surf_idb_{}_", hashed(&self.origin));
        let Ok(files) = fs::read_dir(&self.folder) else { return Vec::new() };
        let own = files.filter(|file| file.name.starts_with(&start) && file.name.ends_with(".dat"));
        own.map(|file| format!("{}/{}", self.folder, file.name)).collect()
    }

    /// Name and version of all databases.
    fn names(&self, vm: &mut Vm) -> JsValue {
        let mut names = Vec::new();
        for path in self.files() {
            // The header is short unless there are very many stores.
            let header = [4096, usize::MAX].iter().find_map(|&most| {
                let bytes = load(&path, most)?;
                let (payload, _) = next_frame(bytes.strip_prefix(MAGIC)?)?;
                self.header(vm, payload)
            });
            if let Some(header) = header {
                names.push(JsValue::new_array([JsValue::String(header.name.into()), header.version].into()));
            }
        }
        JsValue::new_array(names)
    }
}
