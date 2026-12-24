// SPDX-License-Identifier: MIT
//! Named properties written by machine code.
#![cfg(feature = "host")]

use libjs::JsEngine;

fn check(source: &str, expected: &str) {
    let mut engine = JsEngine::new();
    engine.set_step_limit(100_000_000);
    assert_eq!(engine.eval(source).to_js_string(), expected, "{source}");
}

/// `set` and `keep` have seen ordinary objects many times before `rest` runs.
fn warm(rest: &str, expected: &str) {
    check(
        &format!(
            "(function () {{ function set(o, v) {{ o.b = v }} function keep(o, v) {{ return o.b = v }}
             for (var i = 0; i < 900; i++) {{ var o = {{ a: 1, b: 2, c: 3 }}; set(o, i); if (keep(o, i + 1) != i + 1 || o.b != i + 1 || o.a != 1) throw i }}
             {rest} }})()"
        ),
        expected,
    );
}

#[test]
fn objects_of_another_order_or_without_the_property() {
    warm("var p = { b: 1, a: 2 }; set(p, 5); var q = { x: 1, y: 2 }; set(q, 6); var r = { x: 1 }; keep(r, 7); return JSON.stringify([p, q, r])",
        r#"[{"b":5,"a":2},{"x":1,"y":2,"b":6},{"x":1,"b":7}]"#);
    warm("var p = { a: 1, b: 2, c: 3 }; delete p.a; set(p, 5); delete p.b; keep(p, 6); return JSON.stringify(p)", r#"{"c":3,"b":6}"#);
}

#[test]
fn properties_that_refuse_or_intercept_writes() {
    warm("var o = Object.freeze({ a: 1, b: 2, c: 3 }); set(o, 9); keep(o, 9); return o.b", "2");
    warm("var o = { a: 1, b: 2 }; Object.defineProperty(o, 'b', { writable: false }); set(o, 9); return o.b", "2");
    warm("var log = []; var o = { a: 1, set b(v) { log.push(v) } }; set(o, 9); keep(o, 8); return log.join()", "9,8");
    warm("var o = Object.create({ set b(v) { this.seen = v } }); set(o, 9); return o.seen + String(o.b)", "9undefined");
    warm("var o = Object.create(Object.freeze({ b: 1 })); set(o, 9); return o.b", "1");
    warm("var log = []; var o = new Proxy({ a: 1, b: 2 }, { set(t, k, v) { log.push(k + v); return true } }); set(o, 9); keep(o, 8); return log.join()", "b9,b8");
    warm("var o = Object.preventExtensions({ a: 1 }); set(o, 9); return String(o.b)", "undefined");
}

#[test]
fn inherited_values_stay_behind_own_ones() {
    warm("function P() {} P.prototype.b = 1; var o = new P(), p = new P(); set(o, 5); return [o.b, p.b, P.prototype.b].join()", "5,1,1");
    warm("var o = { a: 1, b: null }; o.b = o; set(o, 3); return o.b", "3");
    warm("var o = { a: 1, b: 1 }; o.b = { self: o }; return keep(o, o.b.self).b.b.a", "1");
}

/// `put` and `chain` have created properties many times before `rest` runs.
fn creating(rest: &str, expected: &str) {
    check(
        &format!(
            "(function () {{ function put(o, k, v) {{ return o[k] = v }} function drop(o, k, v) {{ o[k] = v }}
             function chain(o) {{ o.x = o.y = o.z = null; return o }}
             for (var i = 0; i < 900; i++) {{ var o = chain({{}}); if (put(o, 'k', i) !== i) throw i; drop(o, 'm', i);
               if (Object.keys(o).join() !== 'z,y,x,k,m' || o.k !== i || o.m !== i) throw i }}
             {rest} }})()"
        ),
        expected,
    );
}

#[test]
fn computed_names_create_ordinary_properties() {
    creating("var o = {}; put(o, '2', 'b'); put(o, 'a', 0); drop(o, '1', 'a'); return JSON.stringify(o)", r#"{"1":"a","2":"b","a":0}"#);
    creating("var o = {}; put(o, '', 1); put(o, '#p', 2); drop(o, '__own', 3); return JSON.stringify(o)", r##"{"":1,"#p":2,"__own":3}"##);
    creating("var s = Symbol('s'), o = {}; put(o, s, 4); return [o[s], Object.keys(o).length, Object.getOwnPropertySymbols(o).length].join()", "4,0,1");
    creating("var p = { q: 7 }, o = {}; put(o, '__proto__', p); return [o.q, Object.keys(o).length].join()", "7,0");
}

#[test]
fn created_properties_respect_prototypes_and_integrity() {
    creating("var o = Object.freeze({}); put(o, 'k', 1); chain(o); return Object.keys(o).length", "0");
    creating("var log = []; var o = Object.create({ set k(v) { log.push(v) } }); put(o, 'k', 1); drop(o, 'k', 2); return log + '|' + Object.keys(o).length", "1,2|0");
    creating("var o = Object.create(Object.freeze({ y: 1 })); chain(o); return Object.keys(o).join()", "z,x");
    creating("var log = []; var o = new Proxy({}, { set(t, k, v) { log.push(k); return true } }); chain(o); put(o, 'k', 1); return log.join()", "z,y,x,k");
    creating("var o = new String('ab'); put(o, 'length', 9); put(o, '0', 'z'); put(o, 'k', 1); return o.length + o[0] + o.k", "2a1");
    creating("'use strict'; var o = Object.freeze({}); try { (function () { 'use strict'; o['k'] = 1 })() } catch (e) { return e.name }", "TypeError");
}

#[test]
fn assigned_objects_keep_getters_setters_and_order() {
    check("var log = []; var t = { set a(v) { log.push(v) } }; Object.assign(t, { get a() { return 5 }, b: 2, 1: 3 }, null, 'xy'); JSON.stringify([log, t.b, t[0], t[1], Object.keys(t)])",
        r#"[[5],2,"x","y",["0","1","a","b"]]"#);
    check("var t = Object.freeze({ a: 1 }); try { Object.assign(t, { b: 1 }) } catch (e) { e.name }", "TypeError");
    check("var s = Symbol('s'); var t = Object.assign({}, { [s]: 1 }); [t[s], Object.keys(t).length].join()", "1,0");
}
