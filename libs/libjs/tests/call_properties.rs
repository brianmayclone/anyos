// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT

#![cfg(feature = "host")]

use libjs::JsEngine;

#[test]
fn nested_calls_preserve_captures_after_return_and_unwind() {
    let mut engine = JsEngine::new();
    let result = engine.eval(
        r#"
        function descend(x, depth) {
            let own = x + depth;
            if (depth > 0) descend(x, depth - 1);
            return (n) => own += n;
        }
        let a = descend(1, 24), b = descend(100, 4);
        for (let i=0; i<40; i++) {
            try { descend(i, 8)(1); throw i; } catch (_) {}
        }
        a(2) + b(3) + a(5)
        "#,
    );
    assert_eq!(result.to_number(), 166.0);
}

#[test]
fn closure_arity_survives_binding_and_reflection() {
    let mut engine = JsEngine::new();
    let result = engine.eval(
        r#"
        const make = x => function(a,b,c) { return x + a + b + c; };
        const f = make(4), g = f.bind(null, 10);
        f.length * 100 + Object.getOwnPropertyDescriptor(g, "length").value * 10 + g(1, 2)
        "#,
    );
    assert_eq!(result.to_number(), 337.0);
}

#[test]
#[ignore = "manual timing, run in release mode"]
fn many_receivers_and_small_functions() {
    for _ in 0..5 {
        let mut engine = JsEngine::new();
        engine.set_step_limit(100_000_000);
        let start = std::time::Instant::now();
        let value = engine.eval(
            r#"
            function update(item, step) {
                item.value = item.value + step;
                return item.value;
            }
            function run() {
                const items = [];
                for (let n = 0; n < 256; n++) items.push({value: 0});
                let total = 0;
                for (let i = 0; i < 131072; i++) total += update(items[i & 255], 1);
                return total;
            }
            run()
        "#,
        );
        assert_eq!(value.to_number(), (256 * 512 * 513 / 2) as f64);
        eprintln!("131072 updates: {:?}", start.elapsed());
    }
}

#[test]
fn arguments_are_elided_only_without_observers() {
    use libjs::bytecode::Constant;
    let engine = JsEngine::new();
    for (body, elided) in [
        ("function f(a) { return a + 1; }", true),
        ("function f(a) { return arguments[0]; }", false),
        ("function f(a) { return eval('a'); }", false),
        ("function f(a) { with (a) { return b; } }", false),
        ("function f(...args) { return args[0]; }", false),
        ("function f(a = arguments.length) { return a; }", false),
    ] {
        let chunk = engine.compile(body);
        let function = chunk
            .constants
            .iter()
            .find_map(|value| match value {
                Constant::Function(f) => Some(f),
                _ => None,
            })
            .unwrap();
        assert_eq!(function.call_entry != 0, elided, "{body}");
    }
}

#[test]
fn extra_arguments_reach_all_call_paths() {
    for (source, expected) in [
        ("function f(a) { return arguments[1]; } f(3, 5)", 5),
        (
            "function f(a) { return arguments.length; } f.apply(null, [1,2,3])",
            3,
        ),
        (
            "function f(a) { return arguments[1]; } f.call(null, 2, 4)",
            4,
        ),
        (
            "function f(a, ...tail) { return tail.length + arguments.length; } f(1,2,3)",
            5,
        ),
        (
            "function C() { this.n = arguments.length; } new C(1,2).n",
            2,
        ),
        (
            "function f(a) { let b = 4; return a + b; } f(2, 123, 123)",
            6,
        ),
    ] {
        assert_eq!(
            JsEngine::new().eval(source).to_number(),
            expected as f64,
            "{source}"
        );
    }
}

#[test]
fn property_sites_respect_current_descriptors_and_inheritance() {
    let source = r#"
        function increment(obj) { obj.x = obj.x + 1; return obj.x; }
        let a = {x: 2};
        let b = Object.create({x: 5});
        let c = {x: 9};
        Object.defineProperty(c, "x", {writable: false});
        let storage = 15;
        let d = {get x() { return storage; }, set x(v) { storage = v * 2; }};
        increment(a) + increment(b) + increment(c) + increment(d) + increment(a)
    "#;
    assert_eq!(
        JsEngine::new().eval(source).to_number(),
        3. + 6. + 9. + 32. + 4.
    );
}

#[test]
fn short_native_calls_keep_order_across_nested_callbacks() {
    let mut engine = JsEngine::new();
    let value = engine.eval(r#"
        const sub = Math.pow.bind(null, 2);
        let text = [Math.max(7), Math.pow(2, 5), sub(3),
            'abcdef'.slice(1, 4), String.fromCharCode(65,66,67),
            String.fromCharCode(68,69,70,71), Number('42'),
            [1,2].map(n => Math.pow(n,2)).join('-')].join(':');
        try { (123).toFixed(999); } catch (e) { text += ':caught'; }
        text
    "#);
    assert_eq!(value.to_js_string(), "7:32:8:bcd:ABC:DEFG:42:1-4:caught");
}

#[test]
#[ignore = "release timing for native call overhead"]
fn short_native_calls_timing() {
    let mut engine = JsEngine::new();
    engine.set_step_limit(100_000_000);
    engine.eval("function work() { let n=0; for(let i=0;i<50000;i++) n += Math.max(i,1)+Math.abs(-1)+Math.min(3,2,1); return n; }");
    let mut times = Vec::new();
    for _ in 0..9 {
        let start = std::time::Instant::now();
        let value = engine.eval("work()");
        times.push(start.elapsed().as_micros());
        assert_eq!(value.to_number(), 1_250_075_001.);
    }
    times.sort_unstable();
    eprintln!("150000 native calls median {} us", times[4]);
}

#[test]
fn caught_native_setters_preserve_the_exception_in_dot_and_index_assignments() {
    fn reject(vm: &mut libjs::Vm, args: &[libjs::JsValue]) -> libjs::JsValue {
        vm.throw_native(vm.make_type_error(&args[0].to_js_string()));
        libjs::JsValue::Undefined
    }
    let mut engine = JsEngine::new();
    engine.set_global("reject", libjs::vm::native_fn("reject", reject));
    let result = engine.eval(r#"
        const object = {};
        Object.defineProperty(object, 'level', {set:reject});
        function write(key) { object[key] = 27; }
        let trace = [];
        try { object.level = 13; trace.push('miss'); }
        catch (e) { trace.push(e.name, e.message); }
        try { write('level'); trace.push('miss'); }
        catch (e) { trace.push(e.name, e.message); }
        trace.join('/')
    "#);
    assert_eq!(result.to_js_string(), "TypeError/13/TypeError/27");
}

#[test]
fn function_methods_refuse_receivers_that_are_no_functions() {
    let mut engine = JsEngine::new();
    engine.eval(r#"
        const call = Function.prototype.call, bound = call.bind(call), nothing = undefined;
        const kinds = [
            () => bound(nothing, 1), () => call.call({}, 1), () => Function.prototype.apply.call(null, 1, []),
            () => Function.prototype.bind.call('text'), () => Function.prototype.toString.call(nothing),
            () => Reflect.apply(nothing, null, []),
        ].map(run => { try { return run(); } catch (error) { return error instanceof TypeError; } });
        console.log(kinds.join(), bound(Array.prototype.slice, [1, 2, 3], 1).join(),
            Function.prototype.toString.call(new Proxy(function () {}, {})).includes('function'),
            call.call(new Proxy(() => 'proxy', {}), null));
    "#);
    assert_eq!(engine.console_output().join(" "), "true,true,true,true,true,true 2,3 true proxy");
}
