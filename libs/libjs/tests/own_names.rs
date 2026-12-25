//! What a named function expression means by its own name.
use libjs::JsEngine;

fn run(code: &str) -> String {
    JsEngine::new().eval(code).to_js_string()
}

#[test]
fn declarations_inside_go_before_the_own_name() {
    assert_eq!(run(r#"[
        (function f(f) { return f })(5), typeof (function f(f) { return f })(), (function f(a, ...f) { return f.length })(1, 2, 3),
        (function f({ f }) { return f })({ f: 8 }), (function f([a, f = 2]) { return f })([1]),
        (function f() { var f; return typeof f })(), (function f() { var f = 3; return f })(),
        (function f() { if (0) { var f } return typeof f })(), (function f() { let f = 4; return f })(),
        (function f() { const { f } = { f: 9 }; return f })(), (function f() { class f { } return typeof new f() })(),
        (function f() { function f() { return 6 } return f() })(), (function f() { try { f; let g = f; let f = 1 } catch (e) { return e.name } })(),
        typeof (function arguments() { return arguments })(), (function f(f) { return () => f })(7)(),
        (function f(e) { return e ? f(e - 1) + 1 : 0 })(4), (function f() { { let f = 1 } return typeof f })(),
        (function f(a = f) { return typeof a })(), (function f() { return () => typeof f })()()
    ].join()"#),
        "5,undefined,2,8,2,undefined,3,undefined,4,9,object,6,ReferenceError,object,7,4,function,function,function");
}

#[test]
fn the_own_name_does_not_change() {
    assert_eq!(run(r#"
        const strict = (f) => { try { return f() } catch (e) { return e.name } };
        const steady = (function f(n) { let i = 0; while (i < n) { f = i; i++; f++ } return typeof f + i });
        [(function f() { f = 1; return typeof f })(), (function f() { return (f = 7) + typeof f })(),
        (function f() { return isNaN(f++) + typeof f })(), (function f() { f += 1; f ||= 2; f &&= 3; return typeof f })(),
        (function f() { for (f of [1]); [f] = [1]; ({ f } = { f: 2 }); return typeof f })(),
        (function f() { return (() => { f = 1; f--; return typeof f })() })(),
        strict(function f() { 'use strict'; f = 1 }), strict(function f() { 'use strict'; f++ }),
        strict(function f() { 'use strict'; (() => { f = 1 })() }), strict(function f() { return (() => { 'use strict'; f = 1 })() }),
        steady(900), (function f(n) { return n ? n + f(n - 1) : 0 })(4),
        strict(() => { const c = 1; c = 2 }), strict(() => { const c = 1; (() => { c++ })() }),
        (() => { function g() { g = 5; return typeof g } return g() })()].join()"#),
        "function,7function,truefunction,function,function,function,TypeError,TypeError,TypeError,TypeError,\
         function900,10,TypeError,TypeError,number");
}
