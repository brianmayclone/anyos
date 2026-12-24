//! Getters and built-in methods that start from compiled code.

use libjs::JsEngine;

fn check(script: &str, expected: &str) {
    let mut engine = JsEngine::new();
    let source = format!(
        "function run() {{ {script} }} var first = String(run()), last; \
         for (var i = 0; i < 1500; i++) {{ last = String(run()); if (last !== first) break; }} first + '/' + last"
    );
    assert_eq!(engine.eval(&source).to_js_string(), format!("{expected}/{expected}"), "{script}");
}

#[test]
fn getters_run_with_their_receiver() {
    check("class A { constructor(v) { this.v = v } get twice() { return this.v * 2 } get next() { return new A(this.v + 1) } } \
           var a = new A(3); return a.twice + a.next.twice + a.next.next.v", "19");
    check("var o = { n: 1, get f() { this.n++; return function(x) { return this.n + x } } }; return o.f(10) + ',' + o.n", "12,2");
    check("var s = 0, o = { get v() { return s++ } }; for (var i = 0; i < 20; i++) o.v; return s + o.v", "40");
    check("var p = { get me() { return this } }, c = Object.create(p); return c.me === c", "true");
}

#[test]
fn getters_that_throw_or_nest() {
    check("var o = { get bad() { throw 7 } }, n = 0; for (var i = 0; i < 5; i++) try { n += o.bad } catch (e) { n += e } return n", "35");
    check("var o = { get a() { return this.b + 1 }, get b() { try { return this.c } catch (e) { return e } }, get c() { throw 4 } }; return o.a", "5");
    check("function f(o, d) { return d ? o.deep : 0 } var n = 0, o = { get deep() { return ++n < 50 ? this.deep : n } }; return f(o, 1)", "50");
}

#[test]
fn built_in_methods() {
    let text = "'ab\\u00e4\\u{1F600}'.repeat(300)";
    check(&format!("var t = {text}, n = 0; for (var i = 0; i < t.length; i += 7) n += t.charCodeAt(i); return t.length + ',' + (n > 0) + t.charCodeAt(3) + t.charCodeAt(4) + t.charCodeAt(2)"), "1500,true5535756832228");
    check("var t = 'abc'; return [t.charCodeAt(-1), t.charCodeAt(3), t.charCodeAt(1.9), t.charCodeAt(), t.charCodeAt('2'), t.charCodeAt(NaN), t.charCodeAt(-0.5)]", "NaN,NaN,98,97,99,97,97");
    check("var t = 'x'.repeat(2000) + 'end', f = () => t; return f().slice(-3) + t.slice(1999, 2001) + t.slice(5, 2) + '.' + (() => t.length)()", "endxe.2003");
    check("var n = 0; for (var i = 0; i < 5; i++) try { 'a'.charCodeAt({ valueOf() { throw 1 } }) } catch (e) { n += e } return n", "5");
    check("var a = [3, 1, 2]; return a.map(x => x * 2).sort().join('-') + a.indexOf(2) + a.concat([4]).length", "2-4-624");
    check("var t = 'abc'; function g() { return t.charCodeAt((t = 'xyz', 0)) } var r = g(); t = 'abc'; return r", "97");
}

#[test]
fn getters_that_are_no_plain_functions() {
    // Bound, generated and never called before, each at a place that is
    // machine code by then.
    let mut engine = JsEngine::new();
    let script = "function read(o) { var n = 0; for (var i = 0; i < 3; i++) n = o.v; return n } \
        for (var i = 0; i < 1000; i++) read({ v: i }); \
        var bound = {}, step = {}, out = []; \
        Object.defineProperty(bound, 'v', { get: function() { return this.k }.bind({ k: 'b' }) }); \
        Object.defineProperty(step, 'v', { get: function*() { yield 5 } }); \
        out.push(read(bound), read(step).next().value, read({ get v() { return 'first' } }), read({ set v(x) {} })); \
        out.push(read(new Map([[1, 2]])), new Map([[1, 2]]).size); \
        class S { static get v() { return 'static' } } out.push(read(S)); \
        String.prototype.__defineGetter__('v', function() { return this.length }); out.push(read('four')); \
        Array.prototype.__defineGetter__('v', function() { return this.length }); out.push(read([1, 2, 3])); \
        out.join()";
    assert_eq!(engine.eval(script).to_js_string(), "b,5,first,,,1,static,4,3");
}

#[test]
fn legacy_accessor_functions() {
    check("var o = { a: 1 }, f = () => 3, log = 0; o.__defineGetter__('g', f); o.__defineSetter__('g', v => { log = v }); o.g = 8; \
           var d = Object.getOwnPropertyDescriptor(o, 'g'), c = Object.create(o); \
           return [o.g, log, d.enumerable, d.configurable, c.__lookupGetter__('g') === f, typeof c.__lookupSetter__('g'), \
                   o.__lookupGetter__('a'), o.__lookupGetter__('none'), Object.keys(o)]", "3,8,true,true,true,function,,,a,g");
    check("var n = 0; for (var bad of [() => ({}).__defineGetter__('x', 1), () => Object.prototype.__defineSetter__.call(null, 'x', () => 1), \
           () => Object.prototype.__lookupGetter__.call(undefined, 'x')]) try { bad() } catch (e) { n += e instanceof TypeError } return n", "3");
}
