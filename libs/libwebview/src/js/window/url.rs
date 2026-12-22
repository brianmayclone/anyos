// SPDX-License-Identifier: MIT
//! URL objects (URL Standard). The serialized record without its query is
//! kept as text, the query lives in the URLSearchParams object: a list
//! operation there changes the URL, without a cycle between the two.
use super::*;

mod parse;
pub(super) use parse::Record;

const HREF: &str = "\0url";

type Accessor = fn(&mut Vm, &[JsValue]) -> JsValue;

/// Install the accessors all URL objects share.
pub(super) fn install(constructor: &JsValue) {
    let JsValue::Function(constructor) = constructor else { return };
    let Some(object) = constructor.borrow().prototype.clone() else { return };
    let mut object = object.borrow_mut();
    let list: [(&str, Accessor, Option<Accessor>); 12] = [
        ("href", stringify, Some(set_href)),
        ("origin", |vm, _| read(vm, |r| r.origin()), None),
        ("protocol", |vm, _| read(vm, |r| alloc::format!("{}:", r.scheme)), Some(|vm, args| write(vm, args, Record::set_scheme))),
        ("username", |vm, _| read(vm, |r| r.username.clone()), Some(|vm, args| write(vm, args, Record::set_username))),
        ("password", |vm, _| read(vm, |r| r.password.clone()), Some(|vm, args| write(vm, args, Record::set_password))),
        ("host", |vm, _| read(vm, |r| r.host_and_port()), Some(|vm, args| write(vm, args, Record::set_host))),
        ("hostname", |vm, _| read(vm, |r| r.host.clone().unwrap_or_default()), Some(|vm, args| write(vm, args, Record::set_hostname))),
        ("port", |vm, _| read(vm, |r| r.port.map(|p| alloc::format!("{p}")).unwrap_or_default()), Some(|vm, args| write(vm, args, Record::set_port))),
        ("pathname", |vm, _| read(vm, |r| r.path()), Some(|vm, args| write(vm, args, Record::set_path))),
        ("search", get_search, Some(set_search)),
        ("hash", |vm, _| read(vm, |r| match r.fragment.as_deref() {
            None | Some("") => String::new(),
            Some(text) => alloc::format!("#{text}"),
        }), Some(|vm, args| write(vm, args, Record::set_hash))),
        ("searchParams", |vm, _| vm.current_this.get_property("\0params"), None),
    ];
    for (name, get, set) in list {
        object.properties.insert(name.into(), Property::accessor(
            Some(native_fn(name, get)),
            set.map(|set| native_fn(name, set)),
        ));
    }
    object.set("toString".into(), native_fn("toString", stringify));
    object.set("toJSON".into(), native_fn("toJSON", stringify));
}

fn invalid(vm: &mut Vm) -> JsValue {
    let error = vm.make_type_error("Invalid URL");
    error.set_property("code".into(), JsValue::String("ERR_INVALID_URL".into()));
    vm.throw_native(error);
    JsValue::Undefined
}

pub(super) fn create(vm: &mut Vm, input: &str, base: Option<&str>) -> JsValue {
    let base = match base {
        Some(base) => match Record::parse(base, None) {
            Some(base) => Some(base),
            None => return invalid(vm),
        },
        None => None,
    };
    let Some(record) = Record::parse(input, base.as_ref()) else {
        return invalid(vm);
    };
    let params = win_url_search_params(vm, &[]);
    let mut object = JsObject::new();
    if let JsValue::Function(ctor) = vm.get_global("URL") {
        object.prototype = ctor.borrow().prototype.clone();
    }
    let url = JsValue::Object(Rc::new(RefCell::new(object)));
    url.set_hidden_property("\0params".into(), params);
    store(&url, record);
    url
}

fn store(url: &JsValue, mut record: Record) {
    let query = record.query.take();
    url.set_hidden_property(HREF.into(), JsValue::String(record.href().into()));
    store_query(url, query);
}

fn store_query(url: &JsValue, query: Option<String>) {
    let params = url.get_property("\0params");
    set_search_param_pairs(&params, pairs(query.as_deref().unwrap_or("")));
    let raw = query.map(|q| alloc::format!("?{q}")).unwrap_or_default();
    params.set_hidden_property("__urlSearch".into(), JsValue::String(raw.into()));
}

/// The query with its question mark, also when it is only that.
fn query(url: &JsValue) -> String {
    let params = url.get_property("\0params");
    if let JsValue::String(raw) = params.get_property("__urlSearch") {
        return raw.into();
    }
    let mut query = serialize_search_params(&params).unwrap_or_default();
    if !query.is_empty() {
        query.insert(0, '?');
    }
    query
}

/// The record of the receiver, without its query.
fn record(vm: &mut Vm) -> Option<Record> {
    if let JsValue::String(href) = vm.current_this.get_property(HREF) {
        return Record::parse(&href, None);
    }
    let error = vm.make_type_error("Illegal invocation");
    vm.throw_native(error);
    None
}

fn read(vm: &mut Vm, part: fn(&Record) -> String) -> JsValue {
    record(vm).map_or(JsValue::Undefined, |record| JsValue::String(part(&record).into()))
}

fn argument(vm: &mut Vm, args: &[JsValue]) -> String {
    vm.to_primitive_for_op(args.first().cloned().unwrap_or(JsValue::Undefined), "string").to_js_string()
}

fn write(vm: &mut Vm, args: &[JsValue], change: fn(&mut Record, &str)) -> JsValue {
    let value = argument(vm, args);
    if let Some(mut record) = record(vm) {
        change(&mut record, &value);
        vm.current_this.set_hidden_property(HREF.into(), JsValue::String(record.href().into()));
    }
    JsValue::Undefined
}

fn get_search(vm: &mut Vm, _: &[JsValue]) -> JsValue {
    let search = query(&vm.current_this);
    JsValue::String(if search == "?" { String::new() } else { search }.into())
}

fn set_search(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let value = argument(vm, args);
    let Some(record) = record(vm) else { return JsValue::Undefined };
    let value = value.strip_prefix('?').unwrap_or(&value);
    store_query(&vm.current_this, (!value.is_empty()).then(|| record.encode_query(value)));
    JsValue::Undefined
}

fn stringify(vm: &mut Vm, _: &[JsValue]) -> JsValue {
    let JsValue::String(href) = vm.current_this.get_property(HREF) else {
        return JsValue::Undefined;
    };
    let query = query(&vm.current_this);
    if query.is_empty() {
        return JsValue::String(href);
    }
    let at = href.find('#').unwrap_or(href.len());
    JsValue::String(alloc::format!("{}{query}{}", &href[..at], &href[at..]).into())
}

fn set_href(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let value = argument(vm, args);
    match Record::parse(&value, None) {
        Some(record) => store(&vm.current_this, record),
        None => return invalid(vm),
    }
    JsValue::Undefined
}

pub(super) fn pairs(query: &str) -> Vec<(String, String)> {
    query
        .strip_prefix('?')
        .unwrap_or(query)
        .split('&')
        .filter(|s| !s.is_empty())
        .map(|pair| {
            let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
            (url_decode(key), url_decode(value))
        })
        .collect()
}

#[cfg(all(test, feature = "host"))]
mod url_parameter_tests {
    use super::*;
    use crate::{html, js::JsRuntime};

    #[test]
    fn href_assignment_is_atomic_and_escapes_http_queries() {
        let mut runtime = JsRuntime::new();
        runtime.execute_script_sources(
            &html::parse("<body>"),
            "https://example.test/",
            &[String::from(
                r#"
                const u = new URL("https://example.test/a?x=a b");
                const p = u.searchParams;
                window.start = u.href;
                u.href="https://example.test/new path?x=c d#f";
                try {u.href="https://";} catch(e) {window.invalid=e.name;}
                window.after = [u.href,p.get("x")].join("|");
            "#,
            )],
        );
        let win = runtime.engine.vm().get_global("window");
        assert_eq!(
            win.get_property("start").to_js_string(),
            "https://example.test/a?x=a%20b"
        );
        assert_eq!(win.get_property("invalid").to_js_string(), "TypeError");
        assert_eq!(
            win.get_property("after").to_js_string(),
            "https://example.test/new%20path?x=c%20d#f|c d"
        );
    }

    #[test]
    fn url_search_params_stay_live_for_request_and_fetch() {
        let dom = html::parse("<body></body>");
        let mut runtime = JsRuntime::new();
        let base = "https://example.test/a";
        runtime.set_same_origin_get(base, |url| Some((200, url.as_bytes().to_vec())));
        runtime.execute_script_sources(&dom, base, &[String::from(r#"
            const u = new URL("https://example.test/a?b=1%202&v=1&v=2#end");
            const p = u.searchParams;
            window.initial = u.href;
            p.set("v", "x y+z");
            p.append("a", "ä");
            p.sort();
            const fresh = new Request(u);
            window.current = u.href;
            window.converted = String(u);
            window.query = u.search;
            fetch(u).then(r => r.text()).then(s => window.sent = s);
            u.search = "?dup=1&dup=2&space=hello world#tag";
            window.second = [p===u.searchParams,p.get("space"),p.has("dup","3"),u.href].join("|");
            p.delete("dup","1");
            window.third = u.href;
            u.href = "https://example.test/new?z=3#next";
            window.fourth = [p===u.searchParams,p.get("z"),u.href,u.search,u.hash,u.pathname].join("|");
            p.delete("z");
            window.last = String(u);
            window.snapshot = fresh.url;
            window.jsonTarget = u.toJSON();
        "#)]);
        let win = runtime.engine.vm().get_global("window");
        let value = |key| win.get_property(key).to_js_string();
        assert_eq!(
            value("initial"),
            "https://example.test/a?b=1%202&v=1&v=2#end"
        );
        for key in ["current", "converted", "snapshot"] {
            assert_eq!(
                value(key),
                "https://example.test/a?a=%C3%A4&b=1+2&v=x+y%2Bz#end",
                "{key}"
            );
        }
        assert_eq!(value("query"), "?a=%C3%A4&b=1+2&v=x+y%2Bz");
        assert_eq!(
            value("sent"),
            "https://example.test/a?a=%C3%A4&b=1+2&v=x+y%2Bz"
        );
        assert_eq!(value("second"), "true|hello world#tag|false|https://example.test/a?dup=1&dup=2&space=hello%20world%23tag#end");
        assert_eq!(
            value("third"),
            "https://example.test/a?dup=2&space=hello+world%23tag#end"
        );
        assert_eq!(
            value("fourth"),
            "true|3|https://example.test/new?z=3#next|?z=3|#next|/new"
        );
        assert_eq!(value("last"), "https://example.test/new#next");
        assert_eq!(value("jsonTarget"), "https://example.test/new#next");
    }
}
