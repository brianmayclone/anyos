//! Everyday functions in cases that were wrong once.
use libjs::JsEngine;

#[track_caller]
fn check(code: &str, expected: &str) {
    assert_eq!(JsEngine::new().eval(code).to_js_string(), expected, "{code}");
}

#[test]
fn numbers_in_other_bases() {
    check("[(0.5).toString(2), (0.5).toString(3), (-255.5).toString(16), (0.1).toString(2), (1e21).toString(16), (2 ** 53).toString(36), (0).toString(2), (0.000001).toString(36)].join()",
        "0.1,0.1111111111111111111111111111111112,-ff.8,0.0001100110011001100110011001100110011001100110011001101,3635c9adc5dea00000,2gosa7pa2gw,0,0.0001ogs5wo29m8");
    check("const ids = new Set; for (let i = 0; i < 200; i++) ids.add(Math.random().toString(36).slice(2)); ids.size", "200");
    check("[Number('0b11'), +'0o17', +'0X1f', +'0b', +'0b12', +'-0x1', +'0x'].join()", "3,15,31,NaN,NaN,NaN,NaN");
}

#[test]
fn lists() {
    check("[[3, 1, 2].sort(undefined).join(), (() => { try { [1].sort(null) } catch (e) { return e.name } })()].join('|')", "1,2,3|TypeError");
    check("const a = [1, 2, 3]; let n = 0; a.find(() => { n++; a.pop() }); [n, [, 1].findIndex(x => x === undefined), 'ab'.repeat(-0.5)].join('|')", "3|0|");
}

#[test]
fn json_leaves_symbols_out() {
    check("[JSON.stringify({ a: Symbol('x'), b: [Symbol('y')], c: '__s' }), typeof JSON.stringify(Symbol())].join('|')", r#"{"b":[null],"c":"__s"}|undefined"#);
}

#[test]
fn deleted_names_are_not_visited() {
    check("const o = { a: 1, b: 2, c: 3 }, r = []; for (const k in o) { r.push(k); delete o.b } r.join()", "a,c");
    check("const p = { x: 1 }, o = { __proto__: p, a: 1, b: 2 }, r = []; for (const k in o) { r.push(k); delete o[k] } r.join()", "a,b,x");
}

#[test]
fn assigned_functions_have_names() {
    check("let f, g, h, i, j = 1; f = () => 1; g ??= function () {}; h ||= class {}; j &&= () => 2; i = function own() {}; [f.name, g.name, h.name, i.name, j.name].join()", "f,g,h,own,j");
}

#[test]
fn weak_collections_check_their_keys() {
    check("const s = Symbol('s'), m = new WeakMap([[s, 1]]), w = new WeakSet; w.add(s);
        const bad = f => { try { f(); return 'no' } catch (e) { return e.name } };
        [m.get(s), m.has(s), w.has(s), m.delete(s), m.has(s), bad(() => m.set(1, 2)), bad(() => w.add('x')), bad(() => new WeakSet([1]))].join()",
        "1,true,true,true,false,TypeError,TypeError,TypeError");
}

#[test]
fn values_are_property_names_too() {
    check("const n = { true: 1, false: 2, null: 3, if: 4 }, { true: t, null: z } = n, k = [true, false, null];
        class C { static true() { return 5 } null() { return 6 } get false() { return 7 } }
        [JSON.stringify(n), k.map(x => n[x]), n.true, n?.false, t, z, true in n, C.true(), new C().null(), new C().false, { false() { return 8 } }.false()].join('|')",
        r#"{"true":1,"false":2,"null":3,"if":4}|1,2,3|1|2|1|3|true|5|6|7|8"#);
    check("let r; try { eval('var true = 1'); r = 'no' } catch (e) { r = e.name } r", "SyntaxError");
}

#[test]
fn private_names_tell_whether_a_class_made_an_object() {
    check("class A { #x; #m() {} get #g() { return 1 } static #s = 1;
            static has(o) { return [#x in o, #m in o, #g in o].join() } static own(o) { return #s in o } static not(o) { return !(#x in o) && 'no' } }
        class B extends A {}
        const seen = [], proxy = new Proxy(new A, { has(t, k) { seen.push(k); return true } });
        let error; try { A.has(1) } catch (e) { error = e.name }
        [A.has(new A), A.has(new B), A.has({}), A.own(A), A.own({}), A.not({}), A.has(proxy), seen.length, error].join('|')",
        "true,true,true|true,true,true|false,false,false|true|false|no|false,false,false|0|TypeError");
}

#[test]
fn nothing_inherits_from_itself() {
    for make in ["function () {}", "() => 1", "Function.prototype.toString", "[]", "{}"] {
        for (change, expected) in [
            ("Object.setPrototypeOf(v, Object.create(v))", "TypeError"),
            ("v.__proto__ = Object.create(v)", "TypeError"),
            ("Object.setPrototypeOf(v, v)", "TypeError"),
            ("Object.setPrototypeOf(v, Object.setPrototypeOf([], v))", "TypeError"),
            ("Object.setPrototypeOf(v, Object.setPrototypeOf(() => 2, v))", "TypeError"),
            ("Reflect.setPrototypeOf(v, Object.create(v))", "false"),
            ("Reflect.setPrototypeOf(v, { q: 1 }) && v.q === 1", "true"),
        ] {
            check(&format!("(() => {{ const v = {make}; let r; try {{ r = {change} }} catch (e) {{ r = e.name }} return r + ' ' + (v.missing === undefined) }})()"),
                &format!("{expected} true"));
        }
    }
}

#[test]
fn words_with_a_meaning_are_divided_as_names() {
    // From the random order of the GSAP animation library.
    check("(() => { const from = 9, wrap = 2, ratios = 0; return ratios ? 1 : from / wrap | 0 })() + '/'", "4/");
    check("(() => { let n = 0; for (const of of /a(b)/.exec('ab')) n += of.length; return n })()", "3");
}

#[test]
fn a_circle_made_by_an_own_property_does_not_hang() {
    // `defineProperty` goes past the check, and so can data of a page.
    for (make, link) in [("[]", "[]"), ("{}", "{}"), ("{}", "[]"), ("[]", "() => 1")] {
        check(&format!("(() => {{ const v = {make}, w = Object.setPrototypeOf({link}, v);
            Object.defineProperty(v, '__proto__', {{ value: w, configurable: true }});
            return [Reflect.setPrototypeOf({{}}, w), Reflect.setPrototypeOf([], v)].join() }})()"), "false,false");
    }
}
