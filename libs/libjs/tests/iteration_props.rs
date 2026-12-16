// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT

use libjs::JsEngine;

fn evaluate(source: &str) -> String {
    let mut engine = JsEngine::new();
    let value = engine.eval(source);
    if let Some(exc) = engine.last_exception() {
        panic!("{}", exc.to_js_string());
    }
    value.to_js_string()
}

#[test]
fn enumeration_nested_and_abrupt_completion() {
    assert_eq!(
        evaluate(
            r#"
        const proto = {b:0, c:1}, obj = Object.create(proto);
        obj.b=1; obj.z=2; obj[20]=3; obj[2]=4;
        let s = '';
        outer: for (const k in obj) {
            for (const j in {x: 1, y: 1}) {
                if (k === '20') continue;
                if (j === 'y') break;
                s += k + j;
            }
        }
        s
    "#
        ),
        "2xbxzxcx"
    );
}

#[test]
fn enumeration_with_accessors_and_computed_updates() {
    assert_eq!(
        evaluate(
            r#"
        let calls = 0;
        const proto = {get x(){ return ++calls; }, set x(v){calls += v;}};
        const obj = Object.create(proto);
        obj.y = 2;
        for (const key in obj) obj[key] += 3;
        let s = '';
        for (const key in obj) s += key;
        [calls, s, obj.y].join(',')
    "#
        ),
        "5,yx,5"
    );
}

#[test]
fn enumeration_is_independent_of_the_iterator_protocol() {
    assert_eq!(
        evaluate(
            r#"
        const old = Array.prototype[Symbol.iterator];
        let called = 0;
        Array.prototype[Symbol.iterator] = function() { called++; return old.call(this); };
        const items = ['a', 'b'];
        let result = '';
        for (const key in null) result += 'bad';
        for (const key in undefined) result += 'bad';
        for (const key in items) result += key;
        Array.prototype[Symbol.iterator] = old;
        result + ':' + called
    "#
        ),
        "01:0"
    );
}

#[test]
fn suspended_enumeration_resumes_with_the_next_key() {
    assert_eq!(
        evaluate(
            r#"
        function* fields(data) {
            for (const key in data) yield key;
        }
        const it = fields({a:1, b:2});
        it.next().value + it.next().value + it.next().done
    "#
        ),
        "abtrue"
    );
}

#[test]
fn missing_fields_read_current_prototypes_and_computed_keys_keep_side_effects() {
    assert_eq!(
        evaluate(
            r#"
        const obj = {n: 4};
        function optional(o) { return o.customValue; }
        let out = String(optional(obj));
        Object.defineProperty(Object.prototype, 'customValue', {
            configurable: true, get() { return this.n; }
        });
        out += optional(obj);
        delete Object.prototype.customValue;
        out += optional(obj);
        const key = { toString() { obj.n += 1; return 'n'; } };
        obj[key] = 7;
        out + obj[key]
    "#
        ),
        "undefined4undefined8"
    );
}

#[test]
fn computed_access_respects_proxy_and_readonly_properties() {
    assert_eq!(
        evaluate(
            r#"
        let called = '';
        const p = new Proxy({size:1}, {
            get(t,k) { called += 'g'; return t[k] + 1; },
            set(t,k,v) { called += 's'; t[k] = v; return true; }
        });
        let name = 'size';
        p[name] = 2;
        const x = p[name];
        const o = {};
        Object.defineProperty(o, name, {value: 7, writable: false});
        o[name] = 10;
        called + x + o[name]
    "#
        ),
        "sg37"
    );
}

#[test]
#[ignore = "manual timing, run in release mode"]
fn object_iteration_and_property_timing() {
    let cases = [
        (
            "iterate",
            r#"
          function walk() {
            const row = {a:1, b:2, c:3, d:4, e:5};
            let count = 0;
            for (let i=0; i<20000; i++) for (let k in row) count++;
            return count;
          }
          walk()
        "#,
            100000.,
        ),
        (
            "diff",
            r#"
          function diff(a,b) {
            let count = 0;
            for (let k in a) if (!(k in b)) count++;
            for (let k in b) if (a[k] !== b[k]) count++;
            return count;
          }
          function run() {
              const rows = [];
              for (let i=0;i<100;i++) rows.push({id:i, text:'row', on:false, width:64, children:null});
              let sum=0;
              for (let i=0;i<200;i++) {
                  const next = rows.map(o => ({id:o.id, text:o.text, on:!o.on, width:o.width, children:null}));
                  for (let j=0;j<rows.length;j++) sum += diff(rows[j], next[j]);
              }
              return sum;
          }
          run()
        "#,
            20000.,
        ),
        (
            "computed",
            r#"
          function run() {
            let result = 0, o = {x:0, y:0, z:0};
            for (let n=0; n<100000; n++) {
              let k = n%2 ? 'x' : 'y';
              o[k] = o[k] + 1;
              result += o[k];
            }
            return result;
          }
          run()
        "#,
            2500050000.,
        ),
        (
            "optional",
            r#"
          function run() {
            const opts = {data: 3};
            let total = 0;
            for(let i=0;i<100000;i++) {
                if (!opts.hidden && !opts.disabled && !opts.skip) total += opts.data;
            }
            return total;
          }
          run()
        "#,
            300000.,
        ),
    ];
    for (name, source, expected) in cases {
        let mut engine = JsEngine::new();
        engine.set_step_limit(100_000_000);
        let start = std::time::Instant::now();
        let result = engine.eval(source);
        let micros = start.elapsed().as_micros();
        assert_eq!(result.to_number(), expected, "{name}");
        eprintln!("BENCH {name} {micros}");
    }
}
