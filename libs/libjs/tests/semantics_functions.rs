//! What functions tell about themselves.
#![cfg(feature = "host")]

/// Preact renders a component as a class if `'prototype' in type`.
#[test]
fn only_constructors_and_generators_have_a_prototype() {
    let mut engine = libjs::JsEngine::new();
    let found = engine.eval(r#"
        const all = { plain: function(){}, arrow: () => 1, bound: function(){}.bind(1), boundArrow: (() => 1).bind(1),
            klass: class {}, async: async function(){}, gen: function*(){}, native: parseInt, ctor: Array, boundClass: (class {}).bind() };
        Object.entries(all).filter(([, f]) => {
            const seen = ['prototype' in f, Object.hasOwn(f, 'prototype'), f.hasOwnProperty('prototype'), Reflect.has(f, 'prototype'),
                !!Object.getOwnPropertyDescriptor(f, 'prototype'), Object.getOwnPropertyNames(f).includes('prototype'), f.prototype !== undefined];
            if (new Set(seen).size > 1) throw new Error(seen.join());
            return seen[0];
        }).map(([name]) => name).join()
    "#);
    assert_eq!(found.to_js_string(), "plain,klass,gen,ctor");
}

#[test]
fn json_keeps_the_text_of_numbers() {
    let mut engine = libjs::JsEngine::new();
    let out = engine.eval(r#"
        const big = '{"a": 12345678901234567890, "b": [1.0, {"c": "x\\n"}, null], "a": 9007199254740993 }', seen = [];
        const value = JSON.parse(big, function (key, value, context) {
            seen.push(key + '=' + context.source + (this instanceof Object ? '' : '?'));
            return key === 'a' ? BigInt(context.source) : value;
        });
        const raw = JSON.rawJSON('9007199254740993'), bad = [];
        for (const text of ['', ' 1', '1\n', '{}', '[1]', 'x', undefined, '1 2'])
            try { JSON.rawJSON(text); bad.push(text) } catch (e) { bad.push(e.name === 'SyntaxError') }
        const changed = JSON.parse('[1,2]', function (k, v, c) { if (k === '0') this[1] = 3; return k ? v + ':' + c.source : v });
        [seen.join(), value.a, JSON.stringify({ raw, list: [raw, JSON.rawJSON('"s"')] }), JSON.isRawJSON(raw), JSON.isRawJSON({ rawJSON: '1' }),
            Object.isFrozen(raw), Object.getPrototypeOf(raw), Object.keys(raw), raw.rawJSON, bad.join(), changed.join(), JSON.rawJSON.length].join(' | ');
    "#).to_js_string();
    assert_eq!(out, r#"a=9007199254740993,0=1.0,c="x\n",1=undefined,2=null,b=undefined,=undefined | 9007199254740993 | {"raw":9007199254740993,"list":[9007199254740993,"s"]} | true | false | true |  | rawJSON | 9007199254740993 | true,true,true,true,true,true,true,true | 1:1,3:undefined | 1"#);
}

#[test]
fn class_names_can_not_be_overwritten() {
    let mut engine = libjs::JsEngine::new();
    let out = engine.eval(r#"
        const tag = Symbol.toStringTag, own = o => Object.getOwnPropertyDescriptor(o, tag), out = [];
        for (const proto of [ArrayBuffer.prototype, Object.getPrototypeOf([][Symbol.iterator]()), Intl.NumberFormat.prototype]) {
            const { value, writable, enumerable, configurable } = own(proto);
            out.push([value, writable, enumerable, configurable].join());
        }
        const home = Iterator.prototype, plain = Object.create(home);
        plain[tag] = 'Mine';
        let refused = '';
        try { own(home).set.call(home, 'x') } catch (e) { refused = e.name }
        out.push(home[tag], plain[tag], Object.keys(home).length, refused, String(Object.create(home)));
        out.join(' | ');
    "#).to_js_string();
    assert_eq!(out, "ArrayBuffer,false,false,true | Array Iterator,false,false,true | Intl.NumberFormat,false,false,true | Iterator | Mine | 0 | TypeError | [object Iterator]");
}

#[test]
fn copies_of_frozen_objects_can_be_extended() {
    let mut engine = libjs::JsEngine::new();
    let out = engine.eval(r#"
        const out = [], make = [() => ({ a: 1 }), () => ({ __proto__: null, a: 1 }), () => Object.assign(() => 1, { a: 1 }), () => [1]];
        for (const source of make) for (const close of [Object.freeze, Object.seal, Object.preventExtensions]) {
            const from = close(source()), copy = {};
            for (const name of Object.getOwnPropertyNames(from))
                Object.defineProperty(copy, name, { get: () => from[name], enumerable: true });
            Object.defineProperty(copy, '__esModule', { value: true });
            const second = Object.defineProperties({}, Object.getOwnPropertyDescriptors(from));
            second.more = 1;
            const third = {};
            for (const name of Reflect.ownKeys(from)) Object.defineProperty(third, name, Object.getOwnPropertyDescriptor(from, name));
            third.more = 1;
            out.push([copy, second, third].map(o => Object.isExtensible(o) && Object.getPrototypeOf(o) === Object.prototype).join(),
                Reflect.ownKeys(from).join('+'));
        }
        out.join(' ');
    "#).to_js_string();
    let one = |names: &str| [0; 3].map(|_| format!("true,true,true {names}")).join(" ");
    assert_eq!(out, [one("a"), one("a"), one("length+name+a"), one("0+length")].join(" "));
}
