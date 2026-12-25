//! Copies of arrays with and without a constructor of their own.

use libjs::JsEngine;

fn eval(script: &str) -> String {
    JsEngine::new().eval(script).to_js_string()
}

#[test]
fn concat_of_plain_values() {
    assert_eq!(eval("JSON.stringify([1, 2].concat([3, [4]], 5, null, undefined, 'x', [], true))"), "[1,2,3,[4],5,null,null,\"x\",true]");
    assert_eq!(eval("var a = [1, , 3].concat([4, , 6]); [a.length, 1 in a, 4 in a, a.join('-')]"), "6,false,false,1--3-4--6");
    assert_eq!(eval("var a = [1], b = a.concat(a, a); b.push(2); a.push(9); [a, '|', b]"), "1,9,|,1,1,1,2");
    assert_eq!(eval("var like = { length: 2, 0: 'a', 1: 'b', [Symbol.isConcatSpreadable]: true }; [0].concat(like, { length: 1 }).length"), "4");
    assert_eq!(eval("var flat = [7, 8]; flat[Symbol.isConcatSpreadable] = false; [1].concat(flat).length + ',' + flat.concat([1]).length"), "2,2");
    assert_eq!(eval("Array.prototype[Symbol.isConcatSpreadable] = false; var n = [1].concat([2, 3]).length; delete Array.prototype[Symbol.isConcatSpreadable]; n + ',' + [1].concat([2, 3]).length"), "2,3");
    assert_eq!(eval("Array.prototype.concat.call(1, [2]).length"), "2");
}

#[test]
fn species_of_copies() {
    assert_eq!(eval("class L extends Array {} var l = L.from([1, 2]); [l.concat([3]) instanceof L, l.map(x => x) instanceof L, l.concat([3]).length]"), "true,true,3");
    assert_eq!(eval("var a = [1, 2]; a.constructor = { [Symbol.species]: function(n) { this.made = true } }; [a.concat([3]).made, a.slice(0).made, a.filter(x => x).made]"), "true,true,true");
    assert_eq!(eval("class B extends Array { static get [Symbol.species]() { return Array } } var b = B.from([1]); [b.concat(2) instanceof B, b.length]"), "false,1");
    assert_eq!(eval("function F(n) { this.f = 1 } Object.defineProperty(Array, Symbol.species, { value: F, configurable: true }); [[1].concat([2]).f, [1, 2].map(x => x).f]"), "1,1");
    assert_eq!(eval("function F(n) { this.f = 1 } Object.defineProperty(Array, Symbol.species, { get: () => F, configurable: true }); [[1].concat([2]).f, [1, 2].slice(1).f]"), "1,1");
    assert_eq!(eval("function F(n) { this.f = 2 } F[Symbol.species] = F; Array.prototype.constructor = F; [[1].concat([2]).f, [1, 2].slice(1).f]"), "2,2");
    assert_eq!(eval("Array.prototype.constructor = undefined; [1].concat([2]).length"), "2");
}

#[test]
fn searching_for_the_start_of_a_pattern() {
    assert_eq!(eval("var t = '<div class=\"a\">'.repeat(200); [/<script|<style|<link/i.test(t), /<script|<style|<link/i.test(t + '<LINK'), /x*/.test(t), /$/.exec(t).index]"), "false,true,true,3000");
    assert_eq!(eval("var r = /b/y, o = []; r.lastIndex = 1; o.push(r.test('ab'), r.lastIndex, r.test('ab'), r.lastIndex); o"), "true,2,false,0");
    assert_eq!(eval("[/^b/.test('ab'), /^b/m.test('a\\nb'), /\\u{1F600}/u.exec('ab\\u{1F600}').index, /[^a]/.exec('aa\\u00e4').index, /b/.exec('') ]"), "false,true,2,2,");
}

#[test]
fn taking_values_from_both_ends() {
    let mut engine = libjs::JsEngine::new();
    let result = engine.eval(r#"
        const a = [1, 2, 3, 4, 5], out = [];
        out.push(a.shift(), a.pop(), a.length, a[0], a[2], a[3]);
        a.push(6); a.unshift(0); out.push(a.join('-'));
        while (a.length) out.push(a.shift());
        out.push(a.pop(), a.shift(), a.length);
        const holes = [1, , 3]; out.push(holes.pop(), holes.length, holes.shift(), holes.length, 0 in holes);
        const fixed = Object.freeze([1]); try { fixed.pop() } catch (e) { out.push(e.name, fixed.length) }
        class K { static get size() { return 7 } static plain() { return 8 } }
        out.push(K.size, K.plain(), Array[Symbol.species] === Array, Array.isArray([]));
        out.join()
    "#);
    assert_eq!(result.to_js_string(), "1,5,3,2,4,,0-2-3-4-6,0,2,3,4,6,,,0,3,2,1,1,false,TypeError,1,7,8,true,true");
}
