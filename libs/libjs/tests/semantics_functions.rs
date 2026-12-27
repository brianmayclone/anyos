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
