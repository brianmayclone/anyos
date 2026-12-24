// SPDX-License-Identifier: MIT
#![cfg(feature = "host")]

use libjs::{JsEngine, JsValue};

#[test]
#[ignore = "manual timing, run in release mode"]
fn measure_numeric_calls() {
    for (source, expected) in [
        ("function op(x, k, b) { return x * k + b; }", 10000200000.0),
        ("function op(x, k, b) { return x - b; }", 4999650000.0),
        ("const op = (x, k, b) => b + (x - b) * k;", 9999600000.0),
        ("function op(x, k, b) { return {x:x}.x + b; }", 5000250000.0),
    ] {
        let mut engine = JsEngine::new();
        engine.set_step_limit(100_000_000);
        engine.eval(&format!("{source} function bench() {{ let n=0; for(let i=0;i<100000;++i) n += op(i,2,3); return n; }}"));
        let mut elapsed = Vec::new();
        let mut result = 0.0;
        for _ in 0..7 {
            let time = std::time::Instant::now();
            let value = engine.eval("bench()");
            elapsed.push(time.elapsed().as_micros());
            result = value.to_number();
            assert_eq!(result, expected);
        }
        elapsed.sort_unstable();
        eprintln!(
            "{source}  median {}us  total {result}  steps {}",
            elapsed[3],
            engine.vm().steps
        );
    }
}

#[test]
fn arithmetic_matches_unfused_bytecode_at_a_poll_boundary() {
    // At step 1023 the next instruction must go through the dispatch loop.
    for (expression, count) in [
        ("x + y", 4),
        ("x - y", 4),
        ("x * y", 4),
        ("x / y", 4),
        ("x * 0.125 + y", 6),
        ("x + y * 0.25", 6),
        ("x + (y - x) * 0.75", 8),
    ] {
        let mut engine = JsEngine::new();
        let f = engine.eval(&format!("(function(x,y) {{ return {expression}; }})"));
        let vm = engine.vm();
        for (x, y) in [
            (0.0, -0.0),
            (-0.0, 0.0),
            (-7.25, 0.0),
            (1e-310, 2.0),
            (1e300, f64::INFINITY),
            (f64::NAN, 1.0),
            (15.0, 2.5),
        ] {
            let args = [JsValue::Number(x), JsValue::Number(y)];
            let mut run = |start| {
                vm.steps = start;
                let v = vm.call_value(&f, &args, JsValue::Undefined);
                assert_eq!(vm.steps, start + count);
                assert!(vm.frames.is_empty() && vm.stack.is_empty());
                let JsValue::Number(n) = v else {
                    panic!("expected numeric result")
                };
                n
            };
            let (fast, regular) = (run(0), run(1023));
            assert!(fast.to_bits() == regular.to_bits() || fast.is_nan() && regular.is_nan());
        }
    }
}

#[test]
fn fallbacks_preserve_callbacks_conversions_and_exception_order() {
    let mut engine = JsEngine::new();
    let value = engine.eval(
        r#"
        function plus(a,b) { return a+b; }
        let receiver = { op: plus };
        let trace = "";
        let object = {valueOf(){ trace += "x"; return 5; }};
        let bad = {valueOf(){ trace += "y"; throw 8; }};
        let a = receiver.op(4,5), b = plus(object, "x"), c = 0;
        try { plus(bad,5); } catch (e) { c = e; }
        let sorted = [2,9,1,7].sort((a,b) => a-b).join("");
        [a,b,c,trace,sorted,plus.bind(null,7)(3),plus(1,2,99),
          Number.isNaN(plus(1)), plus(2n,3n), plus("v",1)].join("|")
    "#,
    );
    assert_eq!(value.to_js_string(), "9|5x|8|xy|1279|10|3|true|5|v1");
}

#[test]
fn nontrivial_prologues_and_non_numeric_returns_use_full_call_semantics() {
    let mut engine = JsEngine::new();
    let value = engine.eval(
        r#"
        function f(x=10,y=20){ return x*y; }
        function g(x,y){ return arguments[1] - x; }
        function* h(x,y){ return x+y; }
        function C(x,y){ return x-y; }
        async function a(x,y){ return x+y; }
        [f(),g(2,7),h(2,5).next().value,new C(1,2) instanceof C,
         typeof a(1,2).then].join("|")
    "#,
    );
    assert_eq!(value.to_js_string(), "200|5|7|true|function");
}

#[test]
fn arithmetic_does_not_skip_instruction_budget() {
    let mut engine = JsEngine::new();
    engine.set_step_limit(1024);
    engine.eval("function f(x) {return x*2+3;} let i=0; while(i<10000) {f(i++);}");
    assert_eq!(engine.vm().steps, 2048);
}

#[test]
fn successive_scripts_release_results_and_interrupted_frames() {
    let mut engine = JsEngine::new();
    for _ in 0..128 {
        let v = engine.eval("({length: 33})");
        assert!(matches!(v, JsValue::Object(_)));
        assert!(engine.vm().stack.is_empty());
    }
    engine.set_step_limit(1024);
    engine.eval("try { while (true) {} } catch (e) {}");
    let vm = engine.vm();
    assert!(vm.frames.is_empty() && vm.stack.is_empty() && vm.try_handlers.is_empty());
    assert_eq!(engine.eval("6 * 7").to_number(), 42.0);
}

/// Reads that remember a place must notice every other kind of receiver.
#[test]
fn remembered_places_of_properties_stay_correct() {
    let result = libjs::JsEngine::new().eval(r#"
        class Point { constructor(x, y) { this.x = x; this.y = y; } get sum() { return this.x + this.y; } }
        const make = i => {
            switch (i % 9) {
                case 0: return new Point(i, 1);
                case 1: return { y: 1, x: i };
                case 2: return { get x() { return i; }, y: 1 };
                case 3: { const o = Object.create({ x: i }); o.y = 1; return o; }
                case 4: return new Proxy({ x: i, y: 1 }, {});
                case 5: { const o = { a: 0, x: i, y: 1 }; delete o.a; return o; }
                case 6: { const o = { ['x']: 0, y: 1 }; Object.defineProperty(o, 'x', { get: () => i }); return o; }
                case 7: { const o = { y: 1 }; for (let k = 0; k < 12; k++) o['p' + k] = k; o['' + 'x'] = i; return o; }
                default: { const o = [i]; o.x = i; o.y = 1; return o; }
            }
        };
        const read = o => o.x + o.y;
        const same = o => { let n = 0; for (let k = 0; k < 3; k++) n += o.x; return n; };
        const len = o => o.length;
        const deep = i => ({ in: { x: { v: 'a' + i } } }).in.x.v;
        let bad = 0, total = 0;
        for (let i = 0; i < 6000; i++) {
            const o = make(i), p = new Point(i, 2);
            if (read(o) !== i + 1 || same(o) !== 3 * i || read(p) !== i + 2 || p.sum !== i + 2) bad++;
            if (deep(i) !== 'a' + i) bad++;
            p.x = 'neu'; if (p.x !== 'neu') bad++;
            total += len(i % 2 ? { length: 1 } : i % 3 ? 'ab' : new String('abc'));
        }
        let thrown = 0;
        for (const v of [null, undefined, 5]) { try { if (read(v) !== read(v)) thrown++; } catch (e) { thrown++; } }
        [bad, total, thrown].join();
    "#);
    assert_eq!(result.to_js_string(), "0,10000,3");
}
