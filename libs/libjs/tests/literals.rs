//! Object and array literals, interpreted and as machine code.

use libjs::JsEngine;

fn check(script: &str, expected: &str) {
    // A function called often enough becomes machine code.
    let mut engine = JsEngine::new();
    let source = format!(
        "function run() {{ {script} }} var first = String(run()), last; \
         for (var i = 0; i < 2000; i++) {{ last = String(run()); if (last !== first) break; }} first + '/' + last"
    );
    assert_eq!(engine.eval(&source).to_js_string(), format!("{expected}/{expected}"), "{script}");
}

#[test]
fn values_and_order() {
    check("var o = {b: 1, a: 'x', 2: 3, 1: 4, c: [1, 2]}; return JSON.stringify(o)", r#"{"1":4,"2":3,"b":1,"a":"x","c":[1,2]}"#);
    check("var o = {'2': 3, '1': 4, z: 0}; return JSON.stringify(o)", r#"{"1":4,"2":3,"z":0}"#);
    check("var o = {a: 1, b: 2, a: 3}; return JSON.stringify(o)", r#"{"a":3,"b":2}"#);
    check("var log = []; function f(v) { log.push(v); return v } ({a: f(1), b: f(2), [f('k')]: f(3), c: f(4)}); return log", "1,2,k,3,4");
    check("var r = {x: 1, y: 2}; return JSON.stringify({a: 0, ...r, x: 5, get g() { return 7 }})", r#"{"a":0,"x":5,"y":2,"g":7}"#);
    check("return [1.5, 'a', null, undefined, [], {}].length + [,1,,2].length + JSON.stringify([1.5, 'a', null, , [2], {q: 1}])", r#"10[1.5,"a",null,null,[2],{"q":1}]"#);
    check("var a = [1, , 3]; return (1 in a) + ',' + a.length + ',' + (2 in a)", "false,3,true");
    check("var o = {m() { return this.v }, v: 4, f: function() {}, g: () => 1}; return o.m() + o.m.name + o.f.name + o.g.name", "4mfg");
}

#[test]
fn many_properties() {
    let names: Vec<String> = (0..150).map(|n| format!("n{n}")).collect();
    let literal: Vec<String> = names.iter().enumerate().map(|(n, name)| format!("{name}: {n}")).collect();
    let sum: Vec<String> = names.iter().map(|name| format!("o.{name}")).collect();
    check(
        &format!("var o = {{{}}}; return Object.keys(o).length + ',' + ({}) + ',' + o.n64 + ',' + o.n9", literal.join(","), sum.join("+")),
        "150,11175,64,9",
    );
}

#[test]
fn names_with_a_meaning() {
    check("var p = {q: 5}; var o = {a: 1, __proto__: p, b: 2}; return o.q + ',' + Object.keys(o)", "5,a,b");
    check("var o = {'#x': 1, '...': 2, __y: 3}; return Object.keys(o).length + ',' + o['#x'] + o.__y", "3,13");
}

#[test]
fn prototypes_do_not_see_new_properties() {
    let mut engine = JsEngine::new();
    let script = "var log = 0; \
        Object.defineProperty(Object.prototype, 'late', { set: function() { log++ }, configurable: true }); \
        Object.defineProperty(Object.prototype, 'fixed', { value: 1, writable: false, configurable: true }); \
        function make() { return { late: 1, fixed: 2 } } \
        for (var i = 0; i < 1000; i++) var o = make(); \
        var d = Object.getOwnPropertyDescriptor(o, 'fixed'); \
        [log, o.late, o.fixed, d.writable, d.enumerable, d.configurable].join()";
    assert_eq!(engine.eval(script).to_js_string(), "0,1,2,true,true,true");
}

#[test]
fn interrupted_literals() {
    check(
        "function* g() { return {a: 1, b: yield 2, c: [3, yield 4]} } \
         var i = g(); i.next(); i.next('x'); return JSON.stringify(i.next('y').value)",
        r#"{"a":1,"b":"x","c":[3,"y"]}"#,
    );
    check(
        "var n = 0; function bad() { n++; throw 1 } try { return {a: [1, 2], b: {c: bad()}} } catch (e) { return n + ',' + e }",
        "1,1",
    );
    check("function f(d) { return d ? {l: f(d - 1), r: [f(d - 1)]} : {v: 1} } return JSON.stringify(f(2)).length", "67");
}

#[test]
fn values_live_exactly_as_long_as_needed() {
    check(
        "var t = 0; for (var i = 0; i < 50; i++) { var s = 'k' + i, o = {s: s, a: [s, {s}]}; o.a[1].s += '!'; t += (o.a[1].s + o.s + o.a[0]).length } return t",
        "470",
    );
}

/// Pages put whole tables into one script.
#[test]
fn a_script_may_hold_more_than_65536_constants() {
    let mut texts = String::from("var list = [");
    let mut objects = String::from("var rows = [");
    for i in 0..70_000 {
        texts.push_str(&format!("'t{i}',"));
        objects.push_str(&format!("{{n{i}: {i}.5}},"));
    }
    let source = format!(
        "{texts}]; {objects}]; var last = {{ name: 'end', get size() {{ return 7 }} }}; \
         function late() {{ return last.name + last.size + /x+/.exec('axx')[0] }} \
         [list.length, list[69999], list[0], rows.length, rows[69999].n69999, rows[1].n1, late(), typeof missing].join()"
    );
    let mut engine = libjs::JsEngine::new();
    assert_eq!(engine.eval(&source).to_js_string(), "70000,t69999,t0,70000,69999.5,1.5,end7xx,undefined");
    let nested = format!("var made = (function () {{ {source}; return list.length + rows[69999].n69999 + late() }})()");
    engine.eval(&nested);
    assert_eq!(engine.eval("made").to_js_string(), "139999.5end7xx");
}
