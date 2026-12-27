//! Private members of classes that build on each other.
use libjs::JsEngine;

fn eval(source: &str) -> String {
    JsEngine::new().eval(source).to_js_string().to_string()
}

#[test]
fn classes_do_not_share_private_members() {
    // As in LinkedIn's stores: both classes have a field `#e`.
    assert_eq!(eval("class A { #e = new Set; #m() { return 'A' } static #s = 1; subscribe(x) { this.#e.add(x); return this.#e.size + this.#m() + A.#s }
            static has(o) { return #e in o } }
        class B extends A { #e = 0; #m() { return 'B' } static #s = 2; count() { return ++this.#e + this.#m() + B.#s } static has(o) { return #e in o } }
        const b = new B; [b.subscribe(1), b.subscribe(2), b.count(), b.count(), A.has(b), B.has(b), B.has(new A)].join()"), "1A1,2A1,1B2,2B2,true,true,false");
}

#[test]
fn inner_classes_see_the_names_around_them() {
    assert_eq!(eval("class Outer { #a = 'outer'; #b = 'b';
        make() { const outer = this; return new class { #a = 'inner'; read() { return this.#a + outer.#b + (#a in {}) } both() { return this.#a + outer.#b } } }
        late() { return () => this.#z?.toUpperCase() } #z = 'z'; get #g() { return this.#a } set #g(v) { this.#a = v } swap() { this.#g = this.#g + '!'; return this.#a } }
        const o = new Outer; [o.make().both(), o.late()(), o.swap()].join()"), "innerb,Z,outer!");
}

#[test]
fn functions_compiled_later_know_the_class() {
    let filler = "let a = 1, b = 2, c = 3, d = 4, e = 5, f = 6, g = 7; a = a + b + c + d + e + f + g;";
    assert_eq!(eval(&format!("class A {{ #v = 'a'; get() {{ {filler} return (() => {{ {filler} return this.#v }})() }} }}
        class B extends A {{ #v = 'b'; mine() {{ {filler} return (() => {{ {filler} return this.#v }})() }} }}
        const x = new B; x.get() + x.mine()")), "ab");
}

#[test]
fn messages_and_names_show_what_was_written() {
    assert_eq!(eval("class A { #v = 1; #m() {} static read(o) { return o.#v } name() { return this.#m.name } call() { this.#v() } set() { this.#m = 1 } }
        const say = f => { try { return f() } catch (e) { return e.message } };
        [say(() => A.read({})), say(() => new A().name()), say(() => new A().call()), say(() => new A().set())].join('|')"),
        "Cannot read private member #v from an object whose class did not declare it|#m|object.#v() is not a function|Private method '#m' is not writable");
}

#[test]
fn templates_know_the_private_members_around_them() {
    // Lit writes its event handlers like this.
    assert_eq!(eval("const tag = (parts, ...values) => values.map(v => typeof v == 'function' ? v.call(c) : v).join();
        class C { #p() { return 'p' } #n = 4; static #s = 's'; get #g() { return 'g' }
            render() { return tag`<input @change=\"${this.#p}\" x=${this.#n} ${C.#s} ${this.#g} ${`${this.#n + 1}`} ${() => this.#n + 2}>` }
            has(o) { return `${#n in o}` } write() { return `${this.#n = 9}${this.#n}` } }
        const c = new C; [c.render(), c.has(c), c.has({}), c.write()].join('|')"), "p,4,s,g,5,6|true|false|99");
}

#[test]
fn templates_reach_the_parent() {
    assert_eq!(eval("const base = { name: 'b' }; const o = { __proto__: base, name: 'o', m() { return `<${super.name}>` } };
        class A { m() { return 'A' } } class B extends A { m() { return `${`${super.m()}`}B` } static s = `${super.name}`; } class D extends B { constructor() { `${super()}`; this.d = 1 } }
        [o.m(), new B().m(), B.s, new D().d].join('|')"), "<b>|AB|A|1");
}
