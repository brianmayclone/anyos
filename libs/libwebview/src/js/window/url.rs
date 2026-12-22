// SPDX-License-Identifier: MIT
//! Live URL query state. Keep just one reference from URL to URLSearchParams.
//! The pair list carries the original query until a list operation triggers
//! form serialization, avoiding a cycle or VM-global registry of URL objects.
use super::*;

pub(super) fn create(vm: &mut Vm, href: &str) -> JsValue {
    let Some(href) = prepare(vm, href) else {
        return JsValue::Undefined;
    };
    let params = win_url_search_params(vm, &[]);
    let url = JsValue::new_object();
    if let JsValue::Object(obj) = &url {
        let mut obj = obj.borrow_mut();
        obj.properties
            .insert("searchParams".into(), Property::readonly(params));
        obj.properties.insert(
            "href".into(),
            Property::accessor(
                Some(native_fn("get href", stringify)),
                Some(native_fn("set href", set_href)),
            ),
        );
        obj.properties.insert(
            "search".into(),
            Property::accessor(
                Some(native_fn("get search", get_search)),
                Some(native_fn("set search", set_search)),
            ),
        );
    }
    url.set_hidden_property("toString".into(), native_fn("toString", stringify));
    url.set_hidden_property("toJSON".into(), native_fn("toJSON", stringify));
    replace(&url, &href);
    url
}

fn replace(url: &JsValue, href: &str) {
    let (protocol, host, pathname, search, hash, origin) = parse_url_parts(href);
    let prefix = &href[..href.len() - search.len() - hash.len()];
    let prefix = if matches!(protocol.as_str(), "http:" | "https:") && prefix == origin {
        alloc::format!("{prefix}/")
    } else {
        String::from(prefix)
    };
    url.set_hidden_property("__urlPrefix".into(), JsValue::String(prefix.into()));
    store_query(url, &search);
    url.set_property("protocol".into(), JsValue::String(protocol.into()));
    url.set_property("host".into(), JsValue::String(host.clone().into()));
    url.set_property("hostname".into(), JsValue::String(host.into()));
    url.set_property("pathname".into(), JsValue::String(pathname.into()));
    url.set_property("hash".into(), JsValue::String(hash.into()));
    url.set_property("origin".into(), JsValue::String(origin.into()));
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

fn store_query(url: &JsValue, search: &str) {
    let params = url.get_property("searchParams");
    set_search_param_pairs(&params, pairs(search));
    params.set_hidden_property("__urlSearch".into(), JsValue::String(search.into()));
}

fn query(url: &JsValue) -> String {
    let params = url.get_property("searchParams");
    if let JsValue::String(raw) = params.get_property("__urlSearch") {
        if raw.is_empty() || raw.starts_with('?') {
            return raw.into();
        }
    }
    let mut query = serialize_search_params(&params).unwrap_or_default();
    if !query.is_empty() {
        query.insert(0, '?');
    }
    query
}

fn get_search(vm: &mut Vm, _: &[JsValue]) -> JsValue {
    let search = query(&vm.current_this);
    JsValue::String(if search == "?" { String::new().into() } else { search.into() })
}

fn stringify(vm: &mut Vm, _: &[JsValue]) -> JsValue {
    let url = &vm.current_this;
    let JsValue::String(mut href) = url.get_property("__urlPrefix") else {
        return JsValue::Undefined;
    };
    href.make_mut().push_str(&query(url));
    if let JsValue::String(hash) = url.get_property("hash") {
        if !hash.is_empty() {
            if !hash.starts_with('#') {
                href.make_mut().push('#');
            }
            href.make_mut().push_str(&hash);
        }
    }
    JsValue::String(href)
}

fn set_href(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let href = vm
        .to_primitive_for_op(
            args.first().cloned().unwrap_or(JsValue::Undefined),
            "string",
        )
        .to_js_string();
    let Some((scheme, _)) = href.split_once(':') else {
        vm.throw_native(vm.make_type_error("Invalid URL"));
        return JsValue::Undefined;
    };
    if !scheme.starts_with(|c: char| c.is_ascii_alphabetic())
        || !scheme
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'-' | b'.'))
    {
        vm.throw_native(vm.make_type_error("Invalid URL"));
        return JsValue::Undefined;
    }
    if let Some(href) = prepare(vm, &href) {
        replace(&vm.current_this, &href);
    }
    JsValue::Undefined
}

fn set_search(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let value = vm
        .to_primitive_for_op(
            args.first().cloned().unwrap_or(JsValue::Undefined),
            "string",
        )
        .to_js_string();
    let protocol = vm.current_this.get_property("protocol").to_js_string();
    store_query(&vm.current_this, &encode_query(&value, &protocol));
    JsValue::Undefined
}

// Validate HTTP(S) authorities before replacing a live URL. Other protocols
// retain the existing non-network parser (e.g. data: and blob:).
fn prepare(vm: &mut Vm, href: &str) -> Option<String> {
    let Some((scheme, rest)) = href.split_once(':') else {
        return Some(href.into());
    };
    if !scheme.eq_ignore_ascii_case("https") && !scheme.eq_ignore_ascii_case("http") {
        return Some(href.into());
    }
    let raw = alloc::format!("{}:{rest}", scheme.to_ascii_lowercase());
    let Some(origin) = super::super::http::serialized_origin(&raw) else {
        vm.throw_native(vm.make_type_error("Invalid URL"));
        return None;
    };
    let (protocol, _, path, search, hash, _) = parse_url_parts(&raw);
    let mut result = origin;
    for b in path.bytes() {
        match b {
            b'\t' | b'\n' | b'\r' => (),
            b'!'..=b'~' if !matches!(b, b'"' | b'<' | b'>' | b'`' | b'{' | b'}' | b'^') => {
                result.push(b as char)
            }
            _ => escape(&mut result, b),
        }
    }
    result.push_str(&encode_query(&search, &protocol));
    result.push_str(&hash);
    Some(result)
}

fn escape(target: &mut String, b: u8) {
    const HEX: &[u8] = b"0123456789ABCDEF";
    target.push('%');
    target.push(HEX[(b >> 4) as usize] as char);
    target.push(HEX[(b & 15) as usize] as char);
}

fn encode_query(value: &str, protocol: &str) -> String {
    let mut query = String::new();
    if !value.is_empty() {
        let special = matches!(
            protocol,
            "http:" | "https:" | "ws:" | "wss:" | "ftp:" | "file:"
        );
        query.push('?');
        // URL query encoding differs from form encoding. Preserve '+' and '%'.
        for b in value.strip_prefix('?').unwrap_or(&value).bytes() {
            match b {
                b'\t' | b'\r' | b'\n' => continue,
                b'!'..=b'~' if !matches!(b, b'"' | b'#' | b'<' | b'>') && (!special || b != 39) => {
                    query.push(b as char)
                }
                _ => escape(&mut query, b),
            }
        }
    }
    query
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
