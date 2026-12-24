//! Operators on texts, iterators and `try` in functions that run often
//! enough to become machine code.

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
fn addition_of_changing_types() {
    check("function add(a, b) { return a + b } \
           return [add('a', 'b'), add(1, 2), add('a', 1), add(1.5, 'b'), add(null, 'x'), add(undefined, 1), add(true, 2), \
                   add([1, 2], 'z'), add({ valueOf() { return 4 } }, 'q'), add(add('\\ud83d', '\\ude00'), '').length]",
          "ab,3,a1,1.5b,nullx,NaN,3,1,2z,4q,2");
    check("function add(a, b) { return a + b } var n = 0; for (var i = 0; i < 4; i++) try { add(Symbol('s'), 't') } catch (e) { n += e instanceof TypeError } return n", "4");
    check("var s = '', n = 0; for (var i = 0; i < 40; i++) { s = s + i; n = n + i } return s.length + ',' + n", "70,780");
    check("var a = 'x', b = a + a, c = b + a; return a + b + c", "xxxxxx");
}

#[test]
fn unary_plus() {
    check("function f(v) { return +v } return [f('12'), f(' 0x1f '), f(''), f('a'), f(3), f(true), f(null), f({ valueOf: () => 7 }), f('1e3')]",
          "12,31,0,NaN,3,1,0,7,1000");
    check("var n = 0; try { +Symbol('1') } catch (e) { n = e instanceof TypeError } return n", "true");
}

#[test]
fn for_of_over_all_sources() {
    check("var n = 0; for (var v of [1, 2, 3]) n += v; for (var v of new Set([4, 5])) n += v; for (var [k, v] of new Map([[1, 6], [2, 7]])) n += k * v; return n", "35");
    check("var o = ''; for (var c of 'a\\u{1F600}b') o += c.length; for (var v of [1, , 3]) o += v; return o", "1211undefined3");
    check("var o = [], a = [1, 2]; for (var v of a) { o.push(v); if (a.length < 5) a.push(v * 10) } return o", "1,2,10,20,100");
    check("function* g() { yield 1; yield 2 } var n = 0; for (var v of g()) n += v; for (var v of [5, 6].values().map(x => x * 2)) n += v; return n", "25");
    check("var closed = 0, it = { [Symbol.iterator]() { return { next: () => ({ value: 1, done: false }), return() { closed++; return {} } } } }; \
           for (var v of it) break; var [a, b] = it; return closed + ',' + a + b", "2,11");
}

#[test]
fn exceptions() {
    check("var o = ''; for (var i = 0; i < 6; i++) { try { if (i % 2) throw i; o += 'a' } catch (e) { o += e } finally { o += '.' } } return o", "a.1.a.3.a.5.");
    check("function deep(n) { if (n) return deep(n - 1) + 1; throw 'd' } function f() { try { return deep(5) } catch (e) { return e } } return f() + f()", "dd");
    check("function f() { for (var i = 0; i < 9; i++) { try { if (i == 4) return i; if (i < 3) continue } finally { n += 1 } } } var n = 0; return f() + ',' + n", "4,5");
    check("var a = 1, b = 2; try { a = a + b * 2; null.x } catch (e) { b = a + b; try { undefined.y } catch (e2) { b += 1 } } return a + ',' + b", "5,8");
    check("var x = 3 * 2 + (function() { try { throw 4 } catch (e) { return e } })() * 2; return x", "14");
    check("var o = []; for (var v of [1, 2, 3]) { try { if (v == 2) throw v; o.push(v) } catch (e) { o.push(-e) } } return o", "1,-2,3");
}

#[test]
fn instances_and_patterns() {
    check("class A {} class B extends A {} var f = () => 1, P = new Proxy({}, { getPrototypeOf: () => A.prototype }); \
           return [new B instanceof A, new A instanceof B, [] instanceof Array, [] instanceof Object, f instanceof Function, 1 instanceof Number, \
                   null instanceof A, new B instanceof A.bind(null), P instanceof A]",
          "true,false,true,true,true,false,false,true,true");
    check("var n = 0; for (var i = 0; i < 4; i++) try { ({}) instanceof {} } catch (e) { n += e instanceof TypeError } return n", "4");
    check("function f({ a, b: { c = 5 } = {} }) { return a + c } var n = f({ a: 1 }) + f({ a: 2, b: { c: 3 } }); \
           for (var bad of [null, undefined]) try { f(bad) } catch (e) { n += e instanceof TypeError ? 100 : 0 } return n", "211");
}
