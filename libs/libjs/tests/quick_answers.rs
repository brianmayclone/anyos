//! Built-in functions that machine code asks without a frame, and `call`.
use libjs::JsEngine;

fn run(code: &str) -> String {
    JsEngine::new().eval(code).to_js_string()
}

/// The code runs often enough to be translated. Every round gives the same.
fn steady(body: &str) -> String {
    run(&format!(
        "function round() {{ {body} }} const seen = new Set(); for (let i = 0; i < 700; i++) seen.add(round()); [...seen].join(' / ')"
    ))
}

#[test]
fn answers_are_those_of_the_functions() {
    assert_eq!(steady(r#"
        const { is } = Object, own = { a: 1, get b() { return 2 } }, child = Object.create(own);
        return [is(NaN, NaN), is(0, -0), is('ab', 'a' + 'b'), is(own, own), is(own, {}), is(1), is(),
            Object.is(undefined, undefined),
            Array.isArray([]), Array.isArray({}), Array.isArray(), Array.isArray('x'), Array.isArray(new Proxy([], {})),
            own.hasOwnProperty('a'), own.hasOwnProperty('b'), child.hasOwnProperty('a'), [1].hasOwnProperty(0),
            [1].hasOwnProperty('length'), 'xy'.hasOwnProperty(1), own.hasOwnProperty(), new Proxy(own, {}).hasOwnProperty('a'),
            Math.max(), Math.max(1, 3, 2), Math.max(1, '7'), Math.max(NaN, 1), Math.max(1, NaN), 1 / Math.max(-0, 0),
            Math.min(), Math.min(4, 2, 3), Math.min(null, 5), 1 / Math.min(0, -0),
            Math.floor(-1.5), Math.floor('2.5'), Math.abs(-3), 1 / Math.abs(-0), Math.abs('-4'),
            isNaN(NaN), isNaN('x'), isNaN(1), isFinite(1 / 0), isFinite('5'),
            'aé'.charCodeAt(1), 'a'.charCodeAt(5), 'a'.charCodeAt()].join();
    "#),
        "true,false,true,true,false,false,true,true,true,false,false,false,true,true,true,false,true,true,true,false,true,\
         -Infinity,3,7,NaN,NaN,Infinity,Infinity,2,0,-Infinity,-2,2,3,Infinity,4,true,true,false,false,true,233,NaN,97");
}

#[test]
fn call_passes_receiver_and_arguments() {
    assert_eq!(steady(r#"
        'use strict';
        const has = Object.prototype.hasOwnProperty, o = { x: 5, hasOwnProperty: null };
        function strict(a, b) { return [this === undefined ? 'none' : this.x ?? this, a, b, arguments.length].join(':') }
        const loose = Function('return this === globalThis'), arrow = (a) => a, bound = strict.bind({ x: 9 }, 'first');
        class K { constructor() { } static s() { return this.x } }
        let refused = '';
        for (const wrong of [() => K.call({}), () => strict.call.call(5), () => ({}).call()])
            try { wrong() } catch (e) { refused += e.name + ' ' }
        return [has.call(o, 'x'), has.call(o, 'y'), has.call([1], 'length'), strict.call(), strict.call(o), strict.call(o, 1),
            strict.call(o, 1, 2, 3), strict.call(7, null), loose.call(), loose.call(null), loose.call(o), arrow.call(o, 4),
            bound.call(o, 'second'), K.s.call(o), strict.call.call(strict, o, 6), [...(function* () { yield this.x }).call(o)],
            Array.prototype.slice.call('abc', 1).join(''), refused].join();
    "#),
        "true,false,true,none:::0,5:::0,5:1::1,5:1:2:3,7:::1,true,true,false,4,9:first:second:2,5,5:6::1,5,bc,\
         TypeError TypeError TypeError ");
}

#[test]
fn values_of_the_caller_stay_in_place() {
    assert_eq!(steady(r#"
        const text = 'k' + 1, list = [text, { text }];
        const join = function (...rest) { return this + rest.join('') };
        return list.concat([text + Array.isArray([text]) + Object.is({ a: [text] }, text)]).length
            + text + join.call(text + '!', { toString: () => text }, [Math.max(1, 2)]) + [Object.is(list, list)];
    "#), "3k1k1!k12true");
}

#[test]
fn replaced_functions_are_called() {
    assert_eq!(run(r#"
        const seen = [];
        for (let i = 0; i < 900; i++) {
            if (i === 600) Array.isArray = () => 'mine';
            if (i === 800) Function.prototype.call = function () { return 'own ' + this.name };
            seen.push(Array.isArray([]) + ' ' + (function f() { return 'plain' }).call(1));
        }
        [...new Set(seen)].join()
    "#), "true plain,mine plain,mine own f");
}

#[test]
fn deep_calls_through_call_end_with_an_error() {
    assert_eq!(run(r#"
        function down(n) { return down.call(this, n + 1) }
        const names = new Set();
        for (let i = 0; i < 5; i++) try { down.call({}, 0) } catch (e) { names.add(e.name) }
        [...names].join()
    "#), "RangeError");
}

#[test]
fn appending_slicing_and_letter_case() {
    assert_eq!(steady(r#"
        const list = [], out = [], text = 'Ab' + 'Cd', self = {};
        out.push(list.push(), list.push(1), list.push('x', self), list.length, list[2] === self, list.push(list), list[3] === list);
        const frozen = Object.freeze([1]), odd = Object.assign([1], { extra: 1 });
        try { frozen.push(2) } catch (e) { out.push(e.name) }
        out.push(frozen.length, odd.push(5), odd.join('-'), Array.prototype.push.call({ length: 2 }, 'a'));
        class Mine extends Array { push(...all) { return 'mine' + super.push(...all) } }
        out.push(new Mine().push(1, 2));
        out.push(text.slice(), text.slice(1), text.slice(-2), text.slice(1, -1), text.slice(3, 1) === '', text.slice(NaN, 2),
            text.slice('1'), text.slice(undefined, 1), text.slice(0, undefined), text.slice(1, null) === '', text.slice(1.9, 1e20),
            'aéb€c'.slice(1, 4), 'x😀y'.slice(1, 3), String.prototype.slice.call(1234, 1, 3));
        out.push(text.toLowerCase(), text.toUpperCase(), 'abc'.toLowerCase(), 'ABC1'.toUpperCase(), 'ÄßI'.toLowerCase(),
            'äßi'.toUpperCase(), ''.toLowerCase() === '', String.prototype.toUpperCase.call(true));
        for (const wrong of [() => ''.slice.call(null), () => ''.toLowerCase.call(undefined), () => [].push.call(null, 1),
            () => ''.slice.call(Symbol()), () => ''.toLowerCase.call(Symbol('A')), () => ''.toUpperCase.call(Symbol('a'))])
            try { wrong() } catch (e) { out.push(e.name) }
        return out.join();
    "#),
        "0,1,3,3,true,4,true,TypeError,1,2,1-5,3,mine2,AbCd,bCd,Cd,bC,true,Ab,bCd,A,AbCd,true,bCd,éb€,😀,23,\
         abcd,ABCD,abc,ABC1,äßi,ÄSSI,true,TRUE,TypeError,TypeError,TypeError,TypeError,TypeError,TypeError");
}

#[test]
fn changed_prototypes_still_count_when_appending() {
    assert_eq!(run(r#"
        const add = (list, value) => list.push(value);
        for (let i = 0; i < 700; i++) add([], i);
        let seen = [];
        Object.defineProperty(Array.prototype, '1', { set(v) { seen.push('set' + v) }, configurable: true });
        const list = [5]; add(list, 6);
        delete Array.prototype[1];
        const later = [5]; add(later, 7);
        Array.prototype.push = function (v) { return 'own' + v };
        [seen.join(), list.length, 1 in list, later.join('+'), add([], 3)].join()
    "#), "set6,2,false,5+7,own3");
}
