//! What is a syntax error, and what only looks like one.
use libjs::JsEngine;

fn run(code: &str) -> String {
    let mut engine = JsEngine::new();
    engine.eval(code).to_js_string().to_string()
}

#[test]
fn faulty_text_throws_a_syntax_error_that_scripts_can_catch() {
    for text in ["return 1 +* 2", "return a+", "if (", "a b", "}", "{", "var yield x", "await x", "function* g(){ var a = yield* }", "[1 2]", "f(1 2)"] {
        let code = format!("try {{ Function({text:?}); 'accepted' }} catch (e) {{ e.name }}");
        assert_eq!(run(&code), "SyntaxError", "{text}");
    }
    assert_eq!(run("try { Function('a b') } catch (e) { e.message }"), "Unexpected identifier 'b'");
    assert_eq!(run("try { Function('a', '1 *') } catch (e) { e.message }"), "Unexpected token '}'");
}

#[test]
fn await_and_yield_are_names_outside_of_their_functions() {
    assert_eq!(run("var yield = 3, await = 4; yield + await"), "7");
    assert_eq!(run("Function('yield', 'return yield * 2')(4)"), "8");
    assert_eq!(run("function* g() { var f = function() { var yield = 5; return yield }; yield f(); yield\n f() } [...g()].join()"), "5,");
    assert_eq!(run("var o = ''; async function a() { o += `${await 1}${(() => { var b = 2; return b })()}` } var await = 9; o + await"), "9");
}

#[test]
fn semicolons_after_do_while_may_be_missing() {
    assert_eq!(run("(function() { var i = 0; do i++; while (i < 3) return i })()"), "3");
    assert_eq!(run("var i = 0; if (1) do i++; while (i < 2) else i = 9; i"), "2");
}

#[test]
fn in_is_an_operator_within_functions_of_a_loop_head() {
    assert_eq!(run("for (var c = { a: 1 }, f = function(e) { return e in c }, i = 0; i < 1; i++); f('a') + ',' + f('b')"), "true,false");
    assert_eq!(run("var r = []; for (var k in { x: 1, y: 2 }) r.push(k); r.join()"), "x,y");
    assert_eq!(run("for (var o = { a: 1 }, t = ({ b: 1, c: 'a' in o }), i = 0; i < 1; i++); t.c"), "true");
}

#[test]
fn setters_of_classes_take_apart_their_value() {
    assert_eq!(run("class A { set p([a, b]) { this.s = a + b } static set q({ z }) { this.t = z } } var a = new A; a.p = [1, 2]; A.q = { z: 5 }; a.s + A.t"), "8");
}

#[test]
fn marks_of_html_are_comments_of_one_line() {
    for (code, expected) in [
        ("var a = 1;\n<!-- not included -->\na + 1", "2"),
        ("var a = 5; <!-- a = 6\n/* x */ --> a = 7\na", "5"),
        ("--> first line\n3", "3"),
        ("var a = 3, n = 0; while (a --> 0) n++; n", "3"),
        ("var a = -1, b = 2; a <! --b", "true"),
        ("var a = 4; /* two\nlines */ --> a = 7\na", "4"),
    ] {
        assert_eq!(libjs::JsEngine::new().eval(code).to_js_string(), expected, "{code}");
    }
}

#[test]
fn return_break_and_continue_end_with_their_line() {
    for (code, expected) in [
        ("var n = 0; function f(a) { if (!a) return\n n++ } f(0); f(1); n", "1"),
        ("function g() { return\n 5 } '' + g()", "undefined"),
        ("function h(a) { if (a) return\n const b = 2; return b } h(0) + ',' + h(1)", "2,undefined"),
        ("function k() { return /* two\nlines */ 5 } '' + k()", "undefined"),
        ("function l() { return ( \n 5 ) } l()", "5"),
        ("function m() { return `a\nb` } m().length", "3"),
        ("var i = 0, r = 0; while (i < 3) { i++; if (i == 1) continue\n r += i; if (i == 2) break\n r += 10 } r", "2"),
        ("var a = 1, b = 1; a\n++b; a + ',' + b", "1,2"),
    ] {
        assert_eq!(run(code), expected, "{code}");
    }
}
