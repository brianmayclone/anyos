//! Loops that assign to a variable declared elsewhere.
use libjs::JsEngine;

#[test]
fn variables_of_the_surrounding_function() {
    let code = r#"
        const out = [];
        (() => {
            let of, key; var old;
            (() => { for (of of [1, 2]); for (key in { a: 1, b: 2 }); for (old of 'xy'); })();
            out.push(of, key, old, typeof globalThis.of, typeof globalThis.key);
            const fixed = 1;
            try { (() => { for (fixed of [2]); })() } catch (e) { out.push(e.name) }
            try { for (fixed in { a: 1 }); } catch (e) { out.push(e.name) }
            try { for (late of [1]); let late } catch (e) { out.push(e.name) }
            for (old of [5, 6]) { if (old == 5) continue; break }
            out.push(old, fixed);
        })();
        for (loose of [7]);
        out.push(loose, globalThis.loose);
        const scope = { inner: 0 };
        Function('scope', 'with (scope) { for (inner of [8]); }')(scope);
        out.push(scope.inner, typeof inner, eval('let seen; (() => { for (seen of [1, 9]) seen })(); seen'));
        out.join()"#;
    assert_eq!(JsEngine::new().eval(code).to_js_string(),
        "2,b,y,undefined,undefined,TypeError,TypeError,ReferenceError,6,1,7,7,8,undefined,9");
}
