//! `super` in object literals, in classes without a parent and in writes.
use libjs::JsEngine;

#[track_caller]
fn check(code: &str, expected: &str) {
    assert_eq!(JsEngine::new().eval(code).to_js_string(), expected);
}

#[test]
fn methods_of_literals() {
    check(r#"
        const base = { hi() { return 'base ' + this.name }, get kind() { return this.name + '!' } };
        const a = { __proto__: base, name: 'a', plain: 1,
            hi() { return 'a:' + super.hi() }, get kind() { return super.kind + '?' },
            late() { return () => super.hi() }, ['com' + 'puted']() { return super.hi() },
            other: { __proto__: { hi() { return 'inner' } }, hi() { return super.hi() } } };
        const b = { name: 'b', hi() { return typeof super.hi + typeof super.toString } };
        const all = [];
        for (const n of [1, 2]) all.push({ __proto__: { v() { return n } }, v() { return super.v() * 10 } });
        [a.hi(), a.kind, a.late()(), a.computed(), a.other.hi(), b.hi(), all.map(o => o.v()), Object.keys(a)].join('|')
    "#, "a:base a|a!?|base a|base a|inner|undefinedfunction|10,20|name,plain,hi,kind,late,computed,other");
    // The home object stays the same after the method moves elsewhere.
    check("const p = { __proto__: { f() { return 1 } }, f() { return super.f() } };
           const q = { __proto__: { f() { return 2 } }, f: p.f }; q.f()", "1");
    check("class A { x() { return 'A' } } class B extends A { x() { const s = { x: () => super.x(), y() { return super.x } }; return s.x() + s.y() } } new B().x()", "Aundefined");
}

#[test]
fn classes_without_a_parent() {
    check("class A { toString() { return super.toString() + '/' + super.missing } static f() { return typeof super.toString } } String(new A) + A.f()",
        "[object Object]/undefinedfunction");
}

#[test]
fn writes() {
    check(r#"
        const seen = [];
        class P { set s(v) { seen.push(this.id + v) } get n() { return 5 } }
        class C extends P {
            id = 'c';
            go() {
                super.s = 1; super.x = 2; super['y'] = 3; super.n; super.z ??= 4; super.w ||= 5;
                const r = [super.n + 1, super.q &&= 9, super.c = 1, super.c++, ++super.k];
                [super.a1, super['a2']] = [7, 8];
                return [this.x, this.y, this.z, this.w, this.a1, this.a2, this.c, this.k, ...r, Object.hasOwn(P.prototype, 'x')].join();
            }
        }
        new C().go() + '|' + seen
    "#, "2,3,4,5,7,8,NaN,NaN,6,,1,NaN,NaN,false|c1");
    check("'use strict'; const o = { go() { super.x = 8; Object.freeze(o); try { super.y = 9 } catch (e) { return e.name + o.x } } }; o.go()", "TypeError8");
    check("class A { static x = 1; static f() { super.y = 2; return this.y } } A.f()", "2");
}

#[test]
fn lists_with_impossible_lengths() {
    check("const r = []; for (const n of [2 ** 32, Infinity]) try { [].splice.call({ length: n }, 0) } catch (e) { r.push(e.name) }
        try { [].splice.call({ length: 2 ** 53 - 1 }, 0, 0, null) } catch (e) { r.push(e.name) } r.join()", "RangeError,RangeError,TypeError");
    check("const o = { length: 5, 0: 'a', 1: 'b', 4: 'e' }; [].reverse.call(o); JSON.stringify(o)", r#"{"0":"e","3":"b","4":"a","length":5}"#);
}

#[test]
fn sorting_moves_undefined_and_holes_to_the_end() {
    check("const a = ['z', undefined, , 'b', 10, 9]; a.sort(); [a.join(), a.length, 4 in a, 5 in a].join('|')", "10,9,b,z,,|6|true|false");
    check("const a = [3, undefined, , 1]; a.sort((x, y) => x - y); [a.join(), 2 in a, 3 in a].join('|')", "1,3,,|true|false");
}

#[test]
fn a_class_can_extend_null() {
    check(r#"
        const N = class E extends null {
            static make() { return Object.create(E.prototype) } hi() { return 'hi' }
            constructor(v) { const o = Object.create(new.target.prototype); o.v = v; return o }
        };
        const o = new N(3), bare = class extends null {};
        let failed; try { new bare() } catch (e) { failed = e instanceof TypeError }
        [Object.getPrototypeOf(N.prototype), Object.getPrototypeOf(N) === Function.prototype, o.v, o.hi(), N.make().hi(),
            o instanceof N, 'toString' in o, failed].join()
    "#, ",true,3,hi,hi,true,false,true");
}

#[test]
fn an_object_can_lose_its_prototype() {
    check(r#"
        const a = {}, b = { x: 1 }; a.__proto__ = null; Object.setPrototypeOf(b, null);
        const before = [a, b, { __proto__: null, y: 2 }].map(o => [Object.getPrototypeOf(o), 'toString' in o, Object.keys(o)].join('/')).join(' ');
        Reflect.setPrototypeOf(a, { z: 3 }); Object.setPrototypeOf(b, Object.prototype);
        before + ' ' + a.z + typeof b.toString + (Object.getPrototypeOf(b) === Object.prototype)
    "#, "/false/ /false/x /false/y 3functiontrue");
}
