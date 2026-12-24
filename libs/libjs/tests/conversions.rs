//! Built-in functions convert objects through `valueOf` and `toString`.

use libjs::JsEngine;

fn eval(script: &str) -> String {
    let helpers = "var N = n => ({ valueOf: () => n }), T = t => ({ toString: () => t }); var name = f => { try { return f() } catch (e) { return e.name } };";
    JsEngine::new().eval(&format!("{helpers}{script}")).to_js_string()
}

#[test]
fn numbers() {
    assert_eq!(eval("[isNaN(new Date(0)), isFinite(N(1)), parseInt(T('12px')), parseInt('11', N(2)), parseFloat(T('1.5x'))].join()"), "false,true,12,3,1.5");
    assert_eq!(eval("['ab'.repeat(N(2)), [1, 2, 1].lastIndexOf(1, N(1)), [1, 2, 1].indexOf(1, N(1)), [1, 2].with(N(1), 5), [1, 2, 3].toSpliced(N(1), N(1))].join('|')"), "abab|0|2|1,5|1,3");
    assert_eq!(eval("[Array.from({ length: N(2) }).length, Array.from({ length: 12000 }).length, name(() => [1].with(4, 0))].join()"), "2,12000,RangeError");
}

#[test]
fn texts() {
    assert_eq!(eval("[encodeURIComponent(T('a b')), decodeURI(T('a%20b')), JSON.parse(T('[7]'))[0], 'abc'.search(T('c')), 'abc'.match(T('b'))[0], Object.hasOwn({ a: 1 }, T('a')), Symbol.for(T('k')).description].join('|')"), "a%20b|a b|7|2|b|true|k");
    assert_eq!(eval("['abc'.replace(/b/, T('x')), 'abc'.replace(/b/, () => T('y')), 'abc'.search(), JSON.stringify([1], null, new String('-')), name(() => parseInt({ toString() { throw new TypeError } }))].join('|')"), "axc|ayc|0|[\n-1\n]|TypeError");
}

#[test]
fn bytes() {
    assert_eq!(eval("var u = new Uint8Array([1, 2, 3, 4]); [u.slice(N(1), N(3)), u.subarray(N(2)), u.subarray(1, undefined), u.slice(1, undefined), u.indexOf(3, -3), u.buffer.slice(N(1)).byteLength].join('|')"), "2,3|3,4|2,3,4|2,3,4|2|3");
    assert_eq!(eval("var u = new Uint8Array(4); u.set([1], N(2)); var d = new DataView(u.buffer, N(1)); d.setInt8(N(0), N(9)); [u, d.getInt8(N(1)), new Uint8Array(u.buffer, N(2), N(1)).length].join('|')"), "0,9,1,0|1|1");
}

#[test]
fn addresses() {
    assert_eq!(eval("['%', 'a%', '%zz', '%E4', '%80', '%C3%28', '%ED%A0%80'].map(t => name(() => decodeURIComponent(t))).join()"), ["URIError"; 7].join(","));
    assert_eq!(eval("[decodeURIComponent('a%20%C3%A4%F0%9F%98%80z'), decodeURI('%2F%C3%A4%41'), decodeURIComponent('ä')].join('|')"), "a ä😀z|%2FäA|ä");
}

#[test]
fn angles() {
    // Correctly rounded values.
    assert_eq!(eval("[[Math.atan(1), 0.7853981633974483], [Math.atan(0.9), 0.7328151017865066], [Math.atan2(3, -4), 2.498091544796509], [Math.asin(0.7), 0.775397496610753], \
        [Math.sin(1e6), -0.3499935021712929], [Math.cos(1e6), 0.9367521275331447], [Math.sin(0.5), 0.479425538604203], [Math.cos(3), -0.9899924966004454], [Math.cos(-2), -0.4161468365471424], [Math.sin(-2), -0.9092974268256817]] \
        .filter(([a, b]) => Math.abs(a - b) > 4e-16).join('|')"), "");
    assert_eq!(eval("[Math.sin(0), 1 / Math.sin(-0), Math.cos(0), Math.sin(Math.PI) < 1e-15, Math.cos(Math.PI), Math.sin(Infinity)].join()"), "0,-Infinity,1,true,-1,NaN");
}
