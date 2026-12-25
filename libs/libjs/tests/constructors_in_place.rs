//! `new` in machine code, with the arguments left on the operand stack.
use libjs::JsEngine;

fn run(code: &str) -> String {
    JsEngine::new().eval(code).to_js_string()
}

fn steady(before: &str, body: &str) -> String {
    run(&format!(
        "{before}; function round() {{ {body} }} const seen = new Set(); for (let i = 0; i < 700; i++) seen.add(round()); [...seen].join(' / ')"
    ))
}

#[test]
fn objects_arguments_and_results() {
    assert_eq!(steady(r#"
        function Point(x, y) { this.x = x; this.y = y } Point.prototype.sum = function () { return this.x + this.y };
        class Box { #w = 2; n = 1; constructor(w) { if (w) this.#w = w } get w() { return this.#w } }
        class Deep extends Box { constructor(...all) { super(all.length); this.all = all } }
        class Plain extends Deep { }
        function Other() { this.lost = 1; return list } const list = { kept: 1 };
        function Number5() { this.v = 1; return 5 }
        function Target() { this.t = new.target === Target; this.n = arguments.length }
        const Bound = Point.bind(null, 7), key = {};
    "#, r#"
        const p = new Point(1, 2), q = new Point(3), d = new Deep('a', 'b', 'c'), e = new Plain(1);
        const t = new Target(1, 2, 3), nested = new Point(new Point(1, 2).sum(), new Box(new Box(4).w).w);
        return [p.sum(), q.y, p instanceof Point, p.constructor === Point, new Box().w, new Box(9).w, new Box().n, d.w, d.all.join(''),
            e.w, e instanceof Deep, new Other(1).kept, new Number5().v, t.t, t.n, new Bound(1).sum(), nested.sum(),
            new Date(5).getTime(), new Map([[key, 1]]).get(key), new Array(3).length, new Point(1, 2, 3, 4).y].join();
    "#), "3,,true,true,2,9,1,3,abc,1,true,1,1,true,3,8,7,5,1,3,2");
}

#[test]
fn errors_reach_the_right_handler() {
    assert_eq!(steady(r#"
        function Fails(m) { this.a = 1; throw new Error(m) }
        const arrow = () => 1, o = { m() { } };
        function name(f) { try { return f() } catch (e) { return e.name + e.message.length } }
    "#, r#"
        let r = [];
        try { r.push(1, new Fails('inner')) } catch (e) { r.push(e.message) } finally { r.push('f') }
        r.push(name(() => new arrow()).slice(0, 9), name(() => new missing()).slice(0, 14),
            name(() => new (class { constructor() { new Fails('xyz') } })()), name(() => new 5()).slice(0, 9));
        return r.join();
    "#), "inner,f,TypeError,ReferenceError,Error3,TypeError");
}

#[test]
fn changed_prototypes_and_replaced_functions_count() {
    assert_eq!(run(r#"
        function A() { this.own = 1 }
        A.prototype.kind = 'first';
        const seen = [];
        for (let i = 0; i < 1000; i++) {
            if (i === 500) A.prototype = { kind: 'second' };
            if (i === 700) A.prototype = 5;
            if (i === 900) A = function () { this.kind = 'third' };
            seen.push(new A().kind + '');
        }
        [...new Set(seen)].join()
    "#), "first,second,undefined,third");
}

#[test]
fn deep_construction_ends_with_an_error() {
    assert_eq!(run(r#"
        function Down() { this.next = new Down() }
        const names = new Set();
        for (let i = 0; i < 5; i++) try { new Down() } catch (e) { names.add(e.name) }
        [...names].join()
    "#), "RangeError");
}
