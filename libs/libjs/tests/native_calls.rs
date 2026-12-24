// SPDX-License-Identifier: MIT
//! Calls and returns that machine code makes without the interpreter.
#![cfg(feature = "host")]

use libjs::JsEngine;

fn check(source: &str, expected: &str) {
    let mut engine = JsEngine::new();
    engine.set_step_limit(100_000_000);
    assert_eq!(engine.eval(source).to_js_string(), expected, "{source}");
}

#[test]
fn nested_calls_keep_their_operands() {
    check("function add(a, b) { return a + b } function twice(f, x) { return f(x, 1) + f(x, 2) * 10 }
        var s = 0; for (var i = 0; i < 3000; i++) s = twice(add, i) + 1 + [i, twice(add, 1)][1]; s", "33043");
    check("function f(n) { return n < 2 ? n : f(n - 1) + f(n - 2) } String(f(20))", "6765");
    check("function deep(n) { var a = n, b = n * 2; if (n > 0) deep(n - 1); return a + b } var r; for (var i = 0; i < 40; i++) r = deep(600); r", "1800");
}

#[test]
fn missing_and_surplus_arguments() {
    check("function f(a, b) { return String(a) + b } var r; for (var i = 0; i < 900; i++) r = [f(), f(1), f(1, 2, 3)].join(); r",
        "undefinedundefined,1undefined,12");
    check("function f() { return arguments.length + arguments[1] } function g(...a) { return a.length } var r; for (var i = 0; i < 900; i++) r = f(1, 2, 3) + g(1, 2); r", "7");
}

#[test]
fn receivers() {
    check("var o = { x: 5, get() { return this.x }, arrow() { return (() => this.x)() } };
        function loose() { return typeof this } function strict() { 'use strict'; return typeof this }
        var r; for (var i = 0; i < 900; i++) r = [o.get(), o.arrow(), loose(), strict(), strict.call(3)].join(); r",
        "5,5,object,undefined,number");
}

#[test]
fn exceptions_leave_any_number_of_frames() {
    check("function thrower(n) { if (n == 0) throw new Error('x'); return thrower(n - 1) + 1 }
        function catcher(n) { try { return thrower(n) } catch (e) { return e.message + n } finally { count++ } }
        var count = 0, r; for (var i = 0; i < 900; i++) r = catcher(i % 7); r + count", "x3900");
    check("function bad(o) { var a = 1; o.missing(); return a } var n = 0; for (var i = 0; i < 900; i++) { try { bad({}) } catch (e) { if (e instanceof TypeError) n++ } } n", "900");
    check("function inner(a) { return a.map(function (x) { if (x == 2) throw x; return x }) } function outer() { return inner([1, 2, 3]) }
        var n = 0; for (var i = 0; i < 900; i++) { try { outer() } catch (e) { n += e } } n", "1800");
}

#[test]
fn functions_called_by_built_in_ones() {
    check("function up(x) { return x + 1 } function run(a) { return a.map(up).filter(x => up(x) % 2).reduce((a, b) => a + up(b), 0) }
        var r; for (var i = 0; i < 900; i++) r = run([1, 2, 3, 4]); r", "8");
    check("function f(a, b) { return this.k + a + b } var r; for (var i = 0; i < 900; i++) r = f.call({ k: 1 }, 2, 3) + f.apply({ k: 2 }, [3, 4]) + f.bind({ k: 3 }, 1)(2); r", "21");
    check("var o = { get g() { return id(7) }, valueOf() { return id(4) } }; function id(x) { return x } var r; for (var i = 0; i < 900; i++) r = o.g * o + id(o.g); r", "35");
}

#[test]
fn constructors_return_the_instance_or_an_object() {
    check("function A(x) { this.x = x } function B() { return { x: 9 } } function C() { this.x = 3; return 5 }
        class D { constructor() { this.x = id(4) } } class E extends D { constructor() { super(); this.x++ } } function id(x) { return x }
        var r; for (var i = 0; i < 900; i++) r = [new A(1).x, new B().x, new C().x, new D().x, new E().x].join(); r", "1,9,3,4,5");
}

#[test]
fn functions_that_vanish_while_they_run() {
    check("var r = 0; for (var i = 0; i < 60; i++) { var f = new Function('a', 'var s = 0; for (var i = 0; i < 300; i++) s += a; f = null; return s'); r += f(1); } r", "18000");
    check("function make(i) { return new Function('g', 'for (var j = 0, s = 0; j < 300; j++) s += g(j); g(-1); return s + ' + i) }
        var r = 0; for (var i = 0; i < 60; i++) { try { r += make(i)(function (j) { if (j < 0 && i % 2) throw 1; return 1 }) } catch (e) { r += e } } r", "9900");
}

#[test]
fn closures_generators_and_blocks() {
    check("function counter() { var n = 0; return function () { return ++n } } var r = 0; for (var i = 0; i < 500; i++) { var c = counter(); c(); c(); r += c(); } r", "1500");
    check("function* g(n) { for (var i = 0; i < n; i++) yield sq(i) } function sq(x) { return x * x } var r; for (var i = 0; i < 300; i++) { r = 0; for (var v of g(5)) r += v; } r", "30");
}

#[test]
fn endless_recursion_and_loops_end() {
    check("function f() { return f() } var n = 0; for (var i = 0; i < 9; i++) { try { f() } catch (e) { if (e instanceof RangeError) n++ } } n", "9");
    let mut engine = JsEngine::new();
    engine.set_step_limit(300_000);
    engine.eval("function g() { return 1 } while (true) { g(); }");
}
