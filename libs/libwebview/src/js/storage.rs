//! `localStorage` and `sessionStorage` (https://html.spec.whatwg.org/#webstorage).
//!
//! The items are properties of the storage object, so assigning and deleting
//! them works like calling the methods. After each turn of the scripts,
//! `Areas::save` passes on what has changed: to a file for `localStorage`, and
//! to the browser tab for `sessionStorage`, which lives as long as the tab.
//!
//! A file has one line for each item, `key\tvalue`. Backslash, tab and line
//! ends inside of them are written as `\\`, `\t`, `\n` and `\r`.

use alloc::collections::BTreeMap;
use alloc::rc::Rc;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::cell::RefCell;
use core::sync::atomic::{AtomicU32, Ordering};

#[cfg(not(feature = "host"))]
use libstd::sync::Mutex;
#[cfg(feature = "host")]
use std::sync::Mutex;

use libjs::value::{JsObject, JsStr, Property};
use libjs::vm::native_fn;
use libjs::{JsValue, Vm};

use super::arg_string;

type Items<T> = Vec<(T, T)>;

/// The `sessionStorage` items of a browser tab by origin, each with the value
/// that `FORGOTTEN` had.
pub(crate) type Session = Arc<Mutex<BTreeMap<String, (u32, Items<String>)>>>;

/// How often the user deleted the data of all websites. Tabs may be busy at
/// that time, so older items stay where they are and count as gone.
static FORGOTTEN: AtomicU32 = AtomicU32::new(0);

/// Forget the `sessionStorage` of all tabs.
pub fn forget_sessions() {
    FORGOTTEN.fetch_add(1, Ordering::Relaxed);
}

/// Keys and values of an origin may take this many bytes.
const QUOTA: usize = 5 * 1024 * 1024;

/// Items that a method or another inherited name hides. They live in an
/// object of their own, under this key.
const HIDDEN_ITEMS: &str = "\0items";

fn is_hidden(key: &str) -> bool {
    matches!(key, "getItem" | "setItem" | "removeItem" | "clear" | "key" | "length" | "constructor"
        | "hasOwnProperty" | "isPrototypeOf" | "propertyIsEnumerable" | "toLocaleString" | "toString" | "valueOf"
        | "__proto__" | "__non_extensible__" | "__null_proto__" | HIDDEN_ITEMS)
}

/// Install what all storage objects share.
pub fn populate_prototype(proto: &mut JsObject) {
    proto.set_hidden("getItem".into(), native_fn("getItem", get_item));
    proto.set_hidden("setItem".into(), native_fn("setItem", set_item));
    proto.set_hidden("removeItem".into(), native_fn("removeItem", remove_item));
    proto.set_hidden("clear".into(), native_fn("clear", clear));
    proto.set_hidden("key".into(), native_fn("key", key));
    proto.properties.insert("length".into(), Property::accessor(Some(native_fn("length", length)), None));
}

/// An empty storage. `Areas::open` fills it.
pub fn make_storage(prototype: Option<Rc<RefCell<JsObject>>>) -> JsValue {
    let mut storage = JsObject::new();
    storage.prototype = prototype;
    storage.stores_text = true;
    // The filter only runs for objects with a hook.
    storage.set_hook = Some(|_, _, _| {});
    storage.filter = Some(|storage, key, value| {
        let value = JsValue::String(value.to_js_string().into());
        if !is_hidden(key) {
            return Some(value);
        }
        // `localStorage.getItem = ...` makes an item and leaves the method.
        if let JsValue::Object(hidden) = hidden_items(storage) {
            hidden.borrow_mut().set(hidden_key(key), value);
        }
        None
    });
    JsValue::Object(Rc::new(RefCell::new(storage)))
}

// ── Items of an object ──

/// The object that holds an item, if there is one.
fn holder(storage: &Rc<RefCell<JsObject>>, key: &str) -> Option<Rc<RefCell<JsObject>>> {
    if !is_hidden(key) {
        return Some(storage.clone());
    }
    match &storage.borrow().properties.get(HIDDEN_ITEMS)?.value {
        JsValue::Object(hidden) => Some(hidden.clone()),
        _ => None,
    }
}

/// The object for items under inherited names, made at first use.
fn hidden_items(storage: &mut JsObject) -> JsValue {
    if !storage.properties.contains_key(HIDDEN_ITEMS) {
        storage.set_hidden(HIDDEN_ITEMS.into(), JsValue::Object(Rc::new(RefCell::new(JsObject::new()))));
    }
    storage.properties.get(HIDDEN_ITEMS).map_or(JsValue::Null, |items| items.value.clone())
}

fn put(storage: &Rc<RefCell<JsObject>>, key: String, value: JsValue) {
    // Not under the name itself, as `__proto__` would replace the prototype.
    if !is_hidden(&key) {
        storage.borrow_mut().set(key, value);
    } else if let JsValue::Object(hidden) = hidden_items(&mut storage.borrow_mut()) {
        hidden.borrow_mut().set(hidden_key(&key), value);
    }
}

fn hidden_key(key: &str) -> String {
    alloc::format!("={key}")
}

fn take_out(storage: &Rc<RefCell<JsObject>>, key: &str) {
    if let Some(holder) = holder(storage, key) {
        let mut holder = holder.borrow_mut();
        match is_hidden(key) {
            true => holder.properties.remove(&hidden_key(key)),
            false => holder.properties.remove(key),
        };
        holder.invalidate_shape();
    }
}

fn items(storage: &Rc<RefCell<JsObject>>) -> Items<JsStr> {
    let storage = storage.borrow();
    let text = |property: &Property| match &property.value {
        JsValue::String(text) => text.clone(),
        other => other.to_js_string().into(),
    };
    let mut items: Items<JsStr> = storage
        .properties
        .iter()
        .filter(|(key, property)| property.enumerable && !is_hidden(key))
        .map(|(key, property)| (key.clone(), text(property)))
        .collect();
    if let Some(JsValue::Object(hidden)) = storage.properties.get(HIDDEN_ITEMS).map(|p| &p.value) {
        let hidden = hidden.borrow();
        items.extend(hidden.properties.iter().map(|(key, p)| (JsStr::from(String::from(&key[1..])), text(p))));
    }
    items
}

// ── Methods ──

fn receiver(vm: &mut Vm) -> Option<Rc<RefCell<JsObject>>> {
    match &vm.current_this {
        JsValue::Object(storage) if storage.borrow().stores_text => Some(storage.clone()),
        _ => {
            let error = vm.make_type_error("Illegal invocation");
            vm.throw_native(error);
            None
        }
    }
}

/// The first `count` arguments have to be there.
fn has_arguments(vm: &mut Vm, args: &[JsValue], count: usize) -> bool {
    if args.len() < count {
        let error = vm.make_type_error("Not enough arguments");
        vm.throw_native(error);
    }
    args.len() >= count
}

fn get_item(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let Some(storage) = receiver(vm).filter(|_| has_arguments(vm, args, 1)) else { return JsValue::Undefined };
    let key = arg_string(vm, args, 0);
    let Some(holder) = holder(&storage, &key) else { return JsValue::Null };
    let holder = holder.borrow();
    let found = if is_hidden(&key) { holder.properties.get(&hidden_key(&key)) } else { holder.properties.get(&key) };
    found.map_or(JsValue::Null, |property| property.value.clone())
}

fn set_item(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let Some(storage) = receiver(vm).filter(|_| has_arguments(vm, args, 2)) else { return JsValue::Undefined };
    let (key, value) = (arg_string(vm, args, 0), arg_string(vm, args, 1));
    let others = items(&storage).iter().filter(|(k, _)| **k != *key).map(|(k, v)| k.len() + v.len()).sum::<usize>();
    if others + key.len() + value.len() > QUOTA {
        let error = super::window::exception::make(vm, "The quota has been exceeded.", "QuotaExceededError");
        vm.throw_native(error);
        return JsValue::Undefined;
    }
    put(&storage, key, JsValue::String(value.into()));
    JsValue::Undefined
}

fn remove_item(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    if let Some(storage) = receiver(vm).filter(|_| has_arguments(vm, args, 1)) {
        take_out(&storage, &arg_string(vm, args, 0));
    }
    JsValue::Undefined
}

fn clear(vm: &mut Vm, _: &[JsValue]) -> JsValue {
    if let Some(storage) = receiver(vm) {
        for (key, _) in items(&storage) {
            take_out(&storage, &key);
        }
    }
    JsValue::Undefined
}

fn key(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let Some(storage) = receiver(vm).filter(|_| has_arguments(vm, args, 1)) else { return JsValue::Undefined };
    let index = args[0].to_number();
    let index = if index.is_finite() { index as i64 as u32 as usize } else { 0 };
    items(&storage).into_iter().nth(index).map_or(JsValue::Null, |(key, _)| JsValue::String(key))
}

fn length(vm: &mut Vm, _: &[JsValue]) -> JsValue {
    receiver(vm).map_or(JsValue::Undefined, |storage| JsValue::Number(items(&storage).len() as f64))
}

// ── Where the items stay ──

enum Place {
    File(String),
    Session(Session, String),
}

impl Place {
    fn read(&self) -> Items<String> {
        match self {
            Self::File(path) => anyos_std::fs::read_to_string(path).map(|text| parse(&text)).unwrap_or_default(),
            Self::Session(session, origin) => {
                let time = FORGOTTEN.load(Ordering::Relaxed);
                let session = session.lock().ok();
                let items = session.as_ref().and_then(|session| session.get(origin)).filter(|(then, _)| *then == time);
                items.map(|(_, items)| items.clone()).unwrap_or_default()
            }
        }
    }

    fn write(&self, items: Items<String>) {
        match self {
            Self::File(path) => {
                let _ = anyos_std::fs::write_bytes(path, text_of(&items).as_bytes());
            }
            Self::Session(session, origin) => {
                if let Ok(mut session) = session.lock() {
                    session.insert(origin.clone(), (FORGOTTEN.load(Ordering::Relaxed), items));
                }
            }
        }
    }
}

struct Area {
    storage: Rc<RefCell<JsObject>>,
    place: Place,
    /// The items as last read or passed on.
    known: Items<JsStr>,
}

impl Area {
    fn save(&mut self) {
        let now = items(&self.storage);
        let same = |(a, b): (&(JsStr, JsStr), &(JsStr, JsStr))| {
            (a.0.ptr_eq(&b.0) || a.0 == b.0) && (a.1.ptr_eq(&b.1) || a.1 == b.1)
        };
        if now.len() == self.known.len() && now.iter().zip(&self.known).all(same) {
            return;
        }
        // Another tab or frame may have changed other items meanwhile.
        let mut all = self.place.read();
        all.retain(|(key, _)| {
            now.iter().any(|(k, _)| **k == **key) || !self.known.iter().any(|(k, _)| **k == **key)
        });
        for (key, value) in &now {
            if self.known.iter().any(|(k, v)| k == key && (v.ptr_eq(value) || v == value)) {
                continue;
            }
            match all.iter_mut().find(|(k, _)| **k == **key) {
                Some((_, old)) => *old = String::from(&**value),
                None => all.push((String::from(&**key), String::from(&**value))),
            }
        }
        self.place.write(all);
        self.known = now;
    }
}

/// The storages of a page.
pub(crate) struct Areas {
    areas: Vec<Area>,
    pub(crate) session: Session,
}

impl Default for Areas {
    fn default() -> Self {
        Self { areas: Vec::new(), session: Arc::new(Mutex::new(BTreeMap::new())) }
    }
}

impl Areas {
    /// Fill the storages of a new window. Without an origin they stay empty,
    /// and nothing is kept.
    pub(crate) fn open(&mut self, window: &JsValue, origin: &str) {
        self.areas.clear();
        if origin.is_empty() {
            return;
        }
        let session = Place::Session(self.session.clone(), origin.into());
        for (name, place) in [("localStorage", Place::File(path(origin))), ("sessionStorage", session)] {
            let JsValue::Object(storage) = window.get_property(name) else { continue };
            for (key, value) in place.read() {
                put(&storage, key, JsValue::String(value.into()));
            }
            self.areas.push(Area { known: items(&storage), storage, place });
        }
    }

    /// Pass on what scripts have changed.
    pub(crate) fn save(&mut self) {
        self.areas.iter_mut().for_each(Area::save);
    }

    pub(crate) fn close(&mut self) {
        self.save();
        self.areas.clear();
    }
}

#[cfg(feature = "host")]
pub fn folder() -> String {
    String::from("/tmp")
}

/// In the home folder, out of the reach of other users.
#[cfg(not(feature = "host"))]
pub fn folder() -> String {
    let mut buffer = [0u8; 256];
    let text = |buffer: &[u8], length: u32| {
        let text = buffer.get(..length as usize).and_then(|text| core::str::from_utf8(text).ok());
        text.filter(|text| !text.is_empty()).map(String::from)
    };
    let length = anyos_std::env::get("HOME", &mut buffer);
    let home = text(&buffer, length).or_else(|| {
        let length = anyos_std::process::getusername(anyos_std::process::getuid(), &mut buffer);
        text(&buffer, length).map(|name| alloc::format!("/Users/{name}"))
    });
    let Some(home) = home else { return String::from("/tmp") };
    let mut folder = String::from(home.trim_end_matches('/'));
    for part in ["/.local", "/surf", "/storage"] {
        folder.push_str(part);
        anyos_std::fs::mkdir(&folder);
    }
    folder
}

fn path(origin: &str) -> String {
    let safe = |c: char| if c.is_ascii_alphanumeric() || matches!(c, '-' | '.') { c } else { '_' };
    let name: String = origin.chars().map(safe).collect();
    alloc::format!("{}/surf_ls_{name}.dat", folder())
}

fn text_of(items: &Items<String>) -> String {
    let mut out = String::new();
    for (key, value) in items {
        escape(&mut out, key);
        out.push('\t');
        escape(&mut out, value);
        out.push('\n');
    }
    out
}

fn escape(out: &mut String, text: &str) {
    for c in text.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            other => out.push(other),
        }
    }
}

fn parse(text: &str) -> Items<String> {
    text.lines().filter_map(|line| line.split_once('\t')).map(|(key, value)| (unescape(key), unescape(value))).collect()
}

fn unescape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('t') => out.push('\t'),
            Some('n') => out.push('\n'),
            Some('r') => out.push('\r'),
            Some('\\') | None => out.push('\\'),
            Some(other) => out.extend(['\\', other]),
        }
    }
    out
}

#[cfg(all(test, feature = "host"))]
mod tests {
    use crate::js::JsRuntime;

    fn run(runtime: &mut JsRuntime, script: &str) -> String {
        let dom = crate::html::parse("<!doctype html><body></body>");
        runtime.clear_console();
        runtime.execute_script_sources(&dom, "https://storage.test/", &[script.into()]);
        runtime.get_console().join("\n")
    }

    #[test]
    fn items_are_properties_and_survive_the_page() {
        let _ = std::fs::remove_file(super::path("https://storage.test"));
        let mut runtime = JsRuntime::new();
        let first = "for (const s of [localStorage, sessionStorage]) {
            s.clear(); s.a = 1; s.setItem('b\\n\\t', 'x\\\\y'); s.gone = 1; delete s.gone; s.removeItem('none');
            s.setItem('length', 'l'); s.setItem('__proto__', 'p');
            console.log(s.length, s.getItem('a') === '1', s.getItem('gone'), s.getItem('length'), s.getItem('toString'),
                Object.keys(s).length, s.getItem('__proto__'), typeof s.getItem, JSON.stringify(s.key(0)), s.key(9));
        }";
        assert_eq!(run(&mut runtime, first), "4 true null l null 2 p function \"a\" null\n4 true null l null 2 p function \"a\" null");
        runtime.reset();
        let second = "for (const s of [localStorage, sessionStorage])
            console.log(s.length, s.a, s['b\\n\\t'], s.getItem('length'), 'a' in s, s instanceof Storage);";
        assert_eq!(run(&mut runtime, second), "4 1 x\\y l true true\n4 1 x\\y l true true");
        // Another tab has the same localStorage, but a session of its own.
        let mut other = JsRuntime::new();
        assert_eq!(run(&mut other, "localStorage.c = 3; console.log(localStorage.a, sessionStorage.length)"), "1 0");
        run(&mut runtime, "delete localStorage.a");
        other.reset();
        assert_eq!(run(&mut other, "console.log(localStorage.getItem('a'), localStorage.c)"), "null 3");
        // The user deletes the data of all websites, a tab stays open.
        super::forget_sessions();
        runtime.reset();
        assert_eq!(run(&mut runtime, "console.log(sessionStorage.length); sessionStorage.d = 4"), "0");
        runtime.reset();
        assert_eq!(run(&mut runtime, "console.log(sessionStorage.length, sessionStorage.d)"), "1 4");
    }

    #[test]
    fn a_full_storage_refuses_more() {
        let mut runtime = JsRuntime::new();
        let script = "try { sessionStorage.setItem('big', 'x'.repeat(6e6)) } catch (e) { console.log(e.name, e.code) }
            console.log(sessionStorage.length)";
        assert_eq!(run(&mut runtime, script), "QuotaExceededError 22\n0");
    }

    #[test]
    fn a_method_stays_when_an_item_takes_its_name() {
        let mut runtime = JsRuntime::new();
        assert_eq!(run(&mut runtime, "sessionStorage.getItem = () => 1; sessionStorage['key'] = 5;
            console.log(typeof sessionStorage.getItem, sessionStorage.getItem('key'), sessionStorage.getItem('getItem'), sessionStorage.length)"),
            "function 5 () => 1 2");
    }
}
