// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT

use libjs::JsEngine;

fn check(source: &str, expected: &str) {
    let mut engine = JsEngine::new();
    let result = engine.eval(source);
    if let Some(exc) = engine.last_exception() {
        panic!("{} in {source}", exc.to_js_string());
    }
    assert_eq!(result.to_js_string(), expected, "{source}");
}

#[test]
fn numeric_array_keys_keep_index_and_property_semantics() {
    check(
        r#"
        const a = [10, , 30];
        a[-0] += 2;
        a[1.5] = 15; a[-2] = 9; a[NaN] = 10;
        a[4294967295] = 42; a[6] = 60;
        [a[0], a[1.5], a[-2], a[NaN], a[4294967295], a[6], a.length, 1 in a].join(',')
    "#,
        "12,15,9,10,42,60,7,false",
    );
}

#[test]
fn array_holes_descriptors_and_prototypes_keep_their_hooks() {
    check(
        r#"
        const a = [1,,3];
        let saved = 0;
        function read(array, i) { return array[i]; }
        function write(array, i, v) { return array[i] = v; }
        const before = read(a, 0);
        Object.defineProperty(Array.prototype, '1', {
            configurable: true,
            get() { return saved + 4; },
            set(v) { saved = v; }
        });
        const value = write(a, 1, 8);
        const inherited = read(a, 1);
        delete Array.prototype[1];
        Object.defineProperty(a, '2', {
            get() { return saved * 2; },
            set(v) { saved = v; }
        });
        write(a, 2, 11);
        [before, value, inherited, read(a, 2), a.length].join(',')
    "#,
        "1,8,12,22,3",
    );
}

#[test]
fn ordinary_calls_preserve_this_binding_and_arguments() {
    check(
        r#"
        function add(x) { return this.n + x; }
        function strict() { 'use strict'; return this === undefined; }
        function loose() { return this === globalThis; }
        function arity(a) { return arguments.length + arguments[1]; }
        function rest(a, ...values) { return values.length; }
        const obj = {n: 7, add: add};
        const bound = obj.add.bind({n: 10}, 4);
        const other = {n: 3, add: obj.add.bind(obj)};
        [obj.add(1), other.add(2), bound(20), strict(), loose(), arity(1,2), rest(1,2,3)].join(',')
    "#,
        "8,9,14,true,true,4,2",
    );
}

#[test]
fn reusable_slots_do_not_share_closures_or_old_parameters() {
    check(
        r#"
        function counter(n) { return () => ++n; }
        const first = counter(0), second = counter(40);
        function read(x = 9) { let temp; return x + ':' + typeof temp; }
        function recurse(n) { return n ? recurse(n - 1) + n : 0; }
        [first(), second(), first(), read(4,5,6), read(), recurse(20)].join(',')
    "#,
        "1,41,2,4:undefined,9:undefined,210",
    );
}

#[test]
fn numeric_updates_preserve_conversion_and_expression_results() {
    check(
        r#"
        function test() {
            let hits = 0;
            let x = {valueOf() { hits++; return 7; }};
            const old = x++;
            const a = ++x, b = x--, c = --x;
            let y = 2n;
            let z = '12';
            let neg = -0;
            return [hits,old,a,b,c,x,y++ === 2n,y === 3n,++z,1/neg++,neg].join(',');
        }
        test()
    "#,
        "1,7,9,9,7,7,true,true,13,-Infinity,1",
    );
}

#[test]
fn stores_preserve_expressions_exceptions_and_dynamic_bindings() {
    check(
        r#"
        var g;
        function work() {
            const c = 1;
            let hit = 0;
            try { c++; } catch(e) { hit++; }
            let x = 0;
            const y = (x ||= 2);
            const z = (x &&= 4);
            const result = g = x = y + z;
            const receiver = {x: 1};
            let inScope;
            with (receiver) { inScope = (x = 30); }
            return [hit, c, y, z, result, x, g, receiver.x, inScope].join(',');
        }
        work()
    "#,
        "1,1,2,4,6,6,6,30,30",
    );
}

#[test]
fn fused_operations_respect_instruction_budget() {
    let mut engine = JsEngine::new();
    engine.set_step_limit(1024);
    engine.eval("function f() { let n = 0; while(n < 10000) n++; } f()");
    // Machine code finishes the block it is in.
    assert!((2048..2080).contains(&engine.vm().steps), "{}", engine.vm().steps);
}

#[test]
#[ignore = "manual timing, run in release mode"]
fn interpreter_mix() {
    let cases: &[(&str, &str, f64)] = &[
        (
            "local",
            r#"
            function work() { let n = 0; for(let i=0;i<200000;i++) n += i; return n; }
            work()
        "#,
            19999900000.,
        ),
        (
            "array",
            r#"
            function work() {
                let xs = [];
                for (let n=0;n<1024;n++) xs[n] = 0;
                let total = 0;
                for(let i=0;i<102400;i++) {let j=i&1023; xs[j] = xs[j]+1; total += xs[j];}
                return total;
            }
            work()
        "#,
            5171200.,
        ),
        (
            "function",
            r#"
            function add(a,b) { return a+b; }
            function work(fn) {
                let n = 0;
                for(let i=0;i<120000;i++) n = fn(n,1);
                return n;
            }
            work(add)
        "#,
            120000.,
        ),
        (
            "method",
            r#"
            function work() {
                const state = {n:0, inc(a){this.n += a; return this.n;}};
                for(let i=0;i<120000;i++) state.inc(1);
                return state.n;
            }
            work()
        "#,
            120000.,
        ),
        (
            "closure",
            r#"
            function work() {
                let n=0;
                const f=(a)=> { n += a; };
                for (let i=0;i<100000;i++) f(3);
                return n;
            }
            work()
        "#,
            300000.,
        ),
        (
            "rows",
            r#"
            function walk(rows) {
                let total=0;
                for(let i=0;i<rows.length;i++){
                    const row = rows[i];
                    if (row.visible) total += row.count;
                }
                return total;
            }
            function work() {
               let rows=[];
               for (let i=0;i<100;i++) rows.push({visible:i%2===0, count:1});
               let total=0;
               for(let i=0;i<1000;i++) total+=walk(rows);
               return total;
            }
            work()
        "#,
            50000.,
        ),
        (
            "strings",
            r#"
            function work() {
                const text="abcdefghijklmnop".repeat(256);
                function identity(x){return x;}
                let n=0;
                for(let i=0;i<30000;i++) n+=identity(text).length;
                return n;
            }
            work()
        "#,
            122880000.,
        ),
    ];
    for &(label, source, expected) in cases {
        let mut engine = JsEngine::new();
        engine.set_step_limit(100_000_000);
        let start = std::time::Instant::now();
        let result = engine.eval(source);
        let micros = start.elapsed().as_micros();
        assert_eq!(
            result.to_number(),
            expected,
            "{label}: {}",
            result.to_js_string()
        );
        eprintln!("BENCH {label} {micros}");
    }
}

#[test]
fn short_circuit_preserves_identity_and_runs_each_operand_once() {
    check(
        r#"
        const obj = {name: "value"};
        let calls = 0;
        function read() { calls++; return obj; }
        const value = (false || read()) && (obj || read());
        const zero = 0 && read();
        const empty = "" || "fallback";
        const missing = null && read();
        [value === obj, calls, zero, empty, missing === null,
         !!(false || true && true), 1 / (-0 && read())].join(",")
        "#,
        "true,1,0,fallback,true,true,-Infinity",
    );
}
