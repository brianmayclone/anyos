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
