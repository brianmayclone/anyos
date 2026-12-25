//! Callbacks that machine code runs without a frame.
use libjs::JsEngine;

fn run(code: &str) -> String {
    JsEngine::new().eval(code).to_js_string()
}

#[test]
fn results_and_receivers() {
    let expected = "2,4,6|3|1,2,3|6|true|3,2,1|undefined,undefined,undefined|7,7,7|0:1,1:2,2:3|x1,x2,x3|b,a";
    assert_eq!(run(r#"
        const a = [1, 2, 3], self = { k: 7 };
        const pair = (v, i) => i + ':' + v, list = [{ n: 2, s: 'a' }, { n: 1, s: 'b' }];
        let out;
        for (let i = 0; i < 500; i++) out = [
            a.map(x => x * 2), a.filter(x => x > 2), a.map(x => x), a.reduce((s, x) => s + x, 0), a.some(x => x === 3),
            a.slice().sort((x, y) => y - x), a.map(x => { }).map(String), a.map(function () { return this.k }, self),
            a.map(pair), a.map(x => 'x' + x), list.slice().sort((x, y) => x.n - y.n).map(o => o.s)].join('|');
        out
    "#), expected);
}

#[test]
fn errors_getters_and_nested_calls_continue_with_a_frame() {
    let expected = "TypeError 0,1,2,oops,10,12,3,5 ReferenceError done";
    assert_eq!(run(r#"
        const log = [];
        const source = [{ v: 0 }, { get v() { return deep(1) } }, { v: 2 }];
        function deep(n) { return n ? [n].map(x => x)[0] : fail() }
        const read = o => o.v, calls = x => [x].map(y => y + 1)[0], broken = o => o.v.w.z;
        let first, name, last;
        for (let i = 0; i < 500; i++) {
            const r = source.map(read);
            try { [1, null].map(broken) } catch (e) { first = e.name }
            try { [1].forEach(function thrower() { throw 'oops' }) } catch (e) { r.push(e) }
            r.push(...[9, 11].map(calls), ...[2, 4].map(x => calls(x)));
            try { [1].map(() => tdz) } catch (e) { name = e.name }
            last = r.join();
            let tdz = 1;
        }
        [first, last, name, 'done'].join(' ')
    "#), expected);
}

#[test]
fn many_callbacks_still_reach_the_step_limit() {
    let mut engine = JsEngine::new();
    engine.vm().step_limit = 200_000;
    let result = engine.eval("let n = 0; const list = [1, 2, 3]; for (;;) { list.map(x => x); n++ }");
    assert!(matches!(result, libjs::JsValue::Undefined));
}
