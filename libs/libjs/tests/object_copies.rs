//! Copies of objects by spread, rest and `Object.assign`.
use libjs::JsEngine;

fn run(code: &str) -> String {
    JsEngine::new().eval(code).to_js_string()
}

#[test]
fn copies_keep_order_values_and_flags() {
    assert_eq!(run(r#"
        const show = o => Object.keys(o).map(k => k + '=' + o[k]).join('&');
        const base = { b: 1, a: 2 }; base.c = 3; delete base.b; base.b = 4;
        const { a, ...rest } = base;
        [show({ ...base }), show({ a: 9, ...base, c: 0 }), show(rest), show({ ...base, ...{ b: 5, z: 6 } }),
         show({ ...{ x: 1, 2: 'two', 1: 'one' } }), show({ ...'hi' }), show({ ...[7, 8] }), show({ ...null })].join(' ')
    "#), "a=2&c=3&b=4 a=2&c=0&b=4 c=3&b=4 a=2&c=3&b=5&z=6 1=one&2=two&x=1 0=h&1=i 0=7&1=8 ");
}

#[test]
fn accessors_symbols_and_hidden_properties() {
    assert_eq!(run(r#"
        const sign = Symbol('s'); let reads = 0;
        const source = { get a() { reads++; return this.b + 1 }, b: 1, [sign]: 'symbol' };
        Object.defineProperty(source, 'hidden', { value: 1, enumerable: false });
        const plain = { p: 1 }; Object.defineProperty(plain, 'hidden', { value: 1, enumerable: false });
        Object.defineProperty(plain, 'fixed', { value: 2, enumerable: true, writable: false });
        const copy = { ...source }, second = { ...plain }; second.fixed = 3;
        const target = { fixed: 0, ...plain }; target.fixed = 4;
        const named = { ['__proto__']: 5 }, own = Object.getOwnPropertyDescriptor(copy, 'a');
        [copy.a, copy[sign], 'hidden' in copy, reads, own.value, Object.keys(second), second.fixed, target.fixed,
         Object.getPrototypeOf({ ...named }) === Object.prototype].join()
    "#), "2,symbol,false,1,2,p,fixed,3,4,true");
}

#[test]
fn assign_calls_setters_and_sees_their_changes() {
    assert_eq!(run(r#"
        const log = [], source = { a: 1, b: 2, c: 3 };
        const target = { set b(v) { log.push('b' + v); source.c = 30 } };
        const same = { k: 1 }, frozen = Object.freeze({ a: 0 });
        Object.assign(target, source, { d: 4 }, null, { a: 5 });
        Object.assign(same, same);
        let failed = ''; try { Object.assign(frozen, source) } catch (e) { failed = e.name }
        const inherits = Object.create({ set q(v) { log.push('q' + v) } });
        Object.assign(inherits, { p: 1, q: 2, r: 3 });
        [log, target.a, target.c, target.d, Object.keys(target), same.k, failed, frozen.a, Object.keys(inherits)].join()
    "#), "b2,q2,5,30,4,b,a,c,d,1,TypeError,0,p,r");
}
