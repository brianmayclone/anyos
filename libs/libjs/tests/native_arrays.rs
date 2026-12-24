// SPDX-License-Identifier: MIT
//! Elements and lengths of arrays that machine code reads itself.
#![cfg(feature = "host")]

use libjs::JsEngine;

/// Each body runs often enough to be translated, first with ordinary arrays.
fn check(setup: &str, body: &str, expected: &str) {
    let mut engine = JsEngine::new();
    engine.set_step_limit(100_000_000);
    let source = format!(
        "{setup}; function f(a, i, o) {{ {body} }}
         var warm = {{ list: [1, 2, 3], at: 1 }};
         for (var n = 0; n < 2000; n++) f(warm.list, n % 3, warm);
         String(run())"
    );
    let result = engine.eval(&source).to_js_string();
    assert_eq!(result, expected, "{setup} / {body}");
}

#[test]
fn indices_of_every_kind() {
    for body in [
        "return a[i];",
        "var x = i; return a[x];",
        "return o.list[i];",
        "return (function () { return a[i]; })();",
        "return [a][0][i];",
        "var s = 0; for (var j = 0; j < 3; j++) s = a[i]; return s;",
    ] {
        check(
            "function run() { var l = [10, 'b', {}.x, null, 5n, , true];
               return [0, 1, 2, 3, 4, 5, 6, 7, -1, 0.5, NaN, Infinity, 4294967296, '1', 'length', 'none', -0]
                 .map(function (i) { return String(f(l, i, { list: l })); }).join() }",
            body,
            "10,b,undefined,null,5,undefined,true,undefined,undefined,undefined,undefined,undefined,undefined,b,7,undefined,10",
        );
    }
}

#[test]
fn calculated_indices() {
    for body in ["var k = i + 1; return a[k - 1];", "return o.list[i * 1];"] {
        check("function run() { var l = [10, 'b', , 4]; return [0, 1, 2, 3, 4, -1, 0.5].map(i => String(f(l, i, { list: l }))).join() }",
            body, "10,b,undefined,4,undefined,undefined,undefined");
    }
}

#[test]
fn constant_places_and_lengths() {
    check("function run() { return f([7, 8]) + '|' + f([]) + '|' + f([1, 2, 3, 4]) + '|' + f('xy') + '|' + f({0: 4, length: 9}) }",
        "return a[0] + ',' + a[1] + ',' + a.length;", "7,8,2|undefined,undefined,0|1,2,4|x,y,2|4,undefined,9");
    check("function run() { return f(0, 0, { list: [1, 2] }) + f(0, 0, { list: new Array(5) }) }", "return o.list && o.list.length;", "7");
}

#[test]
fn rings_and_sparse_storage() {
    // A queue: the first element moves through the storage.
    check(
        "function run() { var q = [], sum = 0; for (var n = 0; n < 1000; n++) { q.push(n); q.push(-n); if (n > 5) { q.shift(); q.shift(); }
           for (var i = 0; i < q.length; i++) sum += f(q, i) * (i + 1); } return sum + ':' + q.length }",
        "return a[i];",
        &{
            let (mut queue, mut sum) = (std::collections::VecDeque::new(), 0i64);
            for n in 0..1000i64 {
                queue.push_back(n);
                queue.push_back(-n);
                if n > 5 {
                    queue.drain(..2);
                }
                sum += queue.iter().zip(1..).map(|(value, at)| value * at).sum::<i64>();
            }
            format!("{sum}:{}", queue.len())
        },
    );
    check("function run() { var l = [1, 2, 3, 4]; delete l[1]; l[900] = 5; return [0, 1, 2, 3, 4, 900, l.length].map(i => f(l, i)).join() }",
        "return a[i];", "1,,3,4,,5,");
    // Elements that begin behind index zero.
    check("function run() { var l = []; l[3] = 'x'; l[4] = 'y'; return [0, 1, 2, 3, 4, 5].map(i => f(l, i)).join() }", "return a[i];", ",,,x,y,");
}

#[test]
fn inherited_and_special_elements() {
    check("function run() { Array.prototype[1] = 'p'; var r = f([1, , 3], 1) + f([1, 2], 1); delete Array.prototype[1]; return r }", "return a[i];", "p2");
    check("function run() { var l = [1, 2]; Object.defineProperty(l, 1, { get: function () { return 'g'; } }); return f(l, 1) + f(l, 0) }", "return a[i];", "g1");
    check("class L extends Array { get first() { return this[0]; } } function run() { var l = L.from([4, 5]); return f(l, 1) + l.first + f(l, 'length') }", "return a[i];", "11");
    check("function run() { return f(new Uint8Array([3, 4]), 1) + f(new Float64Array(3), 'length') + f('abc', 2) + f({ 1: 'o' }, 1) }", "return a[i];", "7co");
    check("function run() { return (function () { return f(arguments, 1) + arguments.length; })(5, 6) }", "return a[i];", "8");
}

#[test]
fn owners_are_counted() {
    // The only owner of the array is the operand stack.
    check("function make() { return [{ name: 'only' }, 'text']; } function run() { var s = ''; for (var n = 0; n < 500; n++) s = f(0, 0, 0); return s }",
        "if (!o) { var t = make()[0]; return t.name + make()[1] + make().length; } return 1;", "onlytext2");
    check("var refs = []; function run() { var l = [{ n: 1 }]; for (var n = 0; n < 3000; n++) refs[n % 7] = f(l, 0); l = null; var s = 0; for (var i = 0; i < 7; i++) s += refs[i].n; return s }",
        "return a[i];", "7");
}

#[test]
fn a_failed_access_continues_in_the_interpreter() {
    check("function run() { var hits = []; var key = { toString: function () { hits.push('k'); return '1'; } };
             hits.push(f([5, 6], key)); try { f(undefined, 0) } catch (e) { hits.push(e instanceof TypeError) } return hits.join() }",
        "var x = 2; return a[i] + 0 * x;", "k,6,true");
    check("function run() { try { return f({ get 3() { return 40; } }, 2) } catch (e) { return e } }", "var y = i + 1; return a[y] + y;", "43");
}
