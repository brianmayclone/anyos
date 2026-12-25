//! Rest parameters, spread arguments and property reads through proxies.
use libjs::JsEngine;

fn check(source: &str, expected: &str) {
    let mut engine = JsEngine::new();
    assert_eq!(engine.eval(source).to_js_string(), expected, "{source}");
}

#[test]
fn rest_parameters_and_arguments() {
    check("function f(a, ...r) { return a + ':' + r.join() + ':' + r.length } f(1, 2, 3) + f() + f(1)", "1:2,3:2undefined::01::0");
    check("function f(...r) { return arguments.length + ':' + arguments[1] + r[1] } f(1, 2, 3)", "3:22");
    check("function f(...r) { return (() => arguments.length + r.length)() } f(1, 2)", "4");
    check("function f(a) { arguments[0] = 9; return [...arguments].join() } f(1, 2)", "9,2");
    check("function f() { return arguments } var a = f(1, 2), b = f(3); a.length + b.length + ':' + a[0] + b[0]", "3:13");
    check("function f(a, b = a + 1, ...r) { return [a, b, r.length].join() } f(1) + ';' + f(1, 5, 6, 7)", "1,2,0;1,5,2");
    check("var g = (...a) => a.length, h = (...a) => g(...a, 1); h(1, 2)", "3");
    check("function* f(...r) { yield* r } [...f(1, 2, 3)].join()", "1,2,3");
    check("function f() { return [].slice.call(arguments, 1).join() } f.apply(null, [1, 2, 3])", "2,3");
}

#[test]
fn arrow_functions_see_the_arguments_around_them() {
    check("function f() { return (() => arguments.length)() } f(1, 2, 3)", "3");
    check("function f() { return (x => () => arguments[x])(1)() } f(1, 7)", "7");
    check("var o = { m() { return [1, 2].map(i => arguments[i]).join() } }; o.m(4, 5, 6)", "5,6");
    check("function f() { return (async () => arguments)().constructor === Promise } String(f(1))", "true");
    check("var r = 'none'; try { (() => arguments)() } catch (e) { r = e.name } r", "ReferenceError");
    check("function f() { arguments[0] = 8; return (() => { arguments[0]++; return arguments[0] })() + arguments[0] } f(1)", "18");
    check("class A { constructor() { this.n = (() => arguments.length)() } } new A(1, 2).n", "2");
    check("(arguments => arguments + 1)(4)", "5");
}

#[test]
fn rest_parameters_can_be_patterns() {
    check("function f(...[a, b = 5, ...c]) { return a + ':' + b + ':' + c } f(1) + f(1, 2, 3, 4)", "1:5:1:2:3,4");
    check("function f(x, ...[a, { n, ...o }]) { return x + a + n + JSON.stringify(o) } f(1, 2, { n: 3, m: 4 })", "6{\"m\":4}");
    check("var f = (...{ length, 0: first }) => length + first; f(7, 8)", "9");
    check("var f = (...[a]) => () => a; f(4)() + f.length", "4");
    check("function f(...[e, t]) { return [1].map(x => x + t).join() + arguments.length } f(0, 2)", "32");
    check("class A { constructor(...[a]) { this.a = a } m(...[a, b]) { return this.a + b } } new A(3).m(0, 4)", "7");
    check("function f(...[a, b]) { return a + b } var s = 0; for (var i = 0; i < 2000; i++) s += f(i, 1); s", "2001000");
}

#[test]
fn spread_calls() {
    check("var a = [1, 2]; function f(...r) { r.push(3); return r.length } f(...a) + ':' + a.length", "3:2");
    check("var o = { n: 5, f(...r) { return this.n + r.length } }; o.f(...[1, 2], 3)", "8");
    check("Math.max(...[1, 7, 3])", "7");
    check("var a = [, 1]; (function () { return arguments.length + ':' + arguments[0] })(...a)", "2:undefined");
    check("var r = ''; try { (void 0)(...[1]) } catch (e) { r = e instanceof TypeError } String(r)", "true");
    check("function f(a, b) { return a + b } f(...'xy')", "xy");
    check("function f(x) { return x ? f(...[x - 1]) + 1 : 0 } f(20)", "20");
}

#[test]
fn proxy_reads() {
    check("var p = new Proxy({ a: 1 }, { get(t, k, r) { return k + (r === p) + t.a } }); p.a + p['b']", "atrue1btrue1");
    check("class H { get(t, k, r) { return Reflect.get(t, k, r) } } var p = new Proxy({ get v() { return this === p } }, new H); String(p.v)", "true");
    check("var h = { s: 4, get(t, k) { return this.s } }; new Proxy({}, h).x + 1", "5");
    check("var p = new Proxy({}, { get(t, k) { throw k } }), r; try { p.boom } catch (e) { r = e } r", "boom");
    check("function f() { try { return new Proxy({}, { get() { throw 1 } }).x } finally { n = 2 } } var n = 0, r = 0; try { f() } catch (e) { r = e } r + n", "3");
    check("var p = new Proxy([1, 2, 3], { get(t, k, r) { return Reflect.get(t, k, r) } }); p[1] + p.length + p.map(x => x * 2).join()", "52,4,6");
    check("var q = new Proxy({}, { get: (t, k) => k }), p = new Proxy({}, { get: (t, k) => q[k] + '!' }); p.a", "a!");
    check("var o = Object.create(new Proxy({}, { get: (t, k, r) => r === o })); String(o.zzz)", "true");
    check("var p = new Proxy({ f() { return this === p } }, { get: (t, k) => t[k] }); String(p.f())", "true");
    check("var v = Proxy.revocable({ a: 1 }, {}); String(v.proxy.a)", "1");
    check("var s = 0, p = new Proxy({ a: 2 }, { get(t, k) { return t[k] } }); for (var i = 0; i < 2000; i++) s += p.a; s", "4000");
}

#[test]
fn proxies_of_functions_are_functions() {
    let mut engine = libjs::JsEngine::new();
    engine.eval(r#"
        const plain = new Proxy(function (a, b) { return 'fn' + a + b + this; }, {});
        const trap = new Proxy(() => 1, { apply(target, self, list) { return 'trap ' + self + list; } });
        const failing = new Proxy(() => 'reached', { apply() { throw new RangeError('trap'); } });
        class Base {} const Wrapped = new Proxy(Base, {});
        const caught = run => { try { return run(); } catch (error) { return error.name; } };
        console.log(typeof plain, typeof trap, typeof new Proxy({}, {}), typeof new Proxy(plain, {}));
        console.log(plain.call('T', 1, 2), trap.apply('T', [3]), Function.prototype.call.call(trap, 'T', 3));
        console.log(trap.bind('T', 3)(4), plain.bind('T', 1)(2), [1, 2].map(new Proxy(x => x * 2, {})).join());
        console.log(Reflect.apply(function () { return arguments.length; }, null, { length: 2, 0: 1 }), caught(() => Reflect.apply(plain, null)));
        console.log(caught(() => failing()), new Base() instanceof Wrapped, new Wrapped() instanceof Base);
        console.log([3, 1, 2].sort(new Proxy((a, b) => a - b, {})).join(), 'ab'.replace('b', new Proxy(m => m + m, {})));
        const { proxy, revoke } = Proxy.revocable(() => 1, {}); proxy(); revoke(); console.log(caught(() => proxy()));
        let depth = 0; const down = new Proxy(n => n ? down.call(null, n - 1) + 1 : 0, {}); console.log(down(300));
    "#);
    assert_eq!(engine.console_output().join("|"), "function function object function|fn12T trap T3 trap T3|trap T3,4 fn12T 2,4\
|2 TypeError|RangeError true true|1,2,3 abb|TypeError|300");
}
