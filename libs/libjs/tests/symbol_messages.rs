//! Messages name a symbol by its description, never by its inner form.
use libjs::JsEngine;

#[test]
fn messages_show_the_description_of_a_symbol() {
    let mut engine = JsEngine::new();
    let shown = engine.eval(r#"'use strict';
        const note = Symbol('note'), log = [];
        const attempt = work => { try { work(); log.push('ok') } catch (error) { log.push(error.message) } };
        const fixed = Object.freeze({ [note]: 1, plain: 2 });
        attempt(() => { fixed[note] = 2 });
        attempt(() => { fixed.plain = 3 });
        attempt(() => { delete fixed[note] });
        attempt(() => Object.defineProperty(fixed, note, { value: 5 }));
        attempt(() => undefined[note]);
        attempt(() => { null[note] = 1 });
        log.join('\n')"#).to_js_string();
    assert!(!shown.contains("__symbol"), "{shown}");
    assert!(shown.matches("Symbol(note)").count() == 5, "{shown}");
    assert!(shown.contains("read only property 'plain'"), "{shown}");
}

#[test]
fn every_property_of_nothing_throws() {
    let shown = JsEngine::new().eval(r#"[() => null.toString, () => undefined.valueOf, () => null.addEventListener,
        () => undefined['addListener'], () => null[Symbol.iterator], () => { const [a] = null }, () => { const { a } = undefined },
        () => { for (const a of null); }, () => [...undefined], () => { const { [Symbol.iterator]: a } = null }]
        .map(work => { try { work(); return 'ok' } catch (error) { return error.name } }).join()"#).to_js_string();
    assert_eq!(shown, ["TypeError"; 10].join(","));
    assert_eq!(JsEngine::new().eval("[null?.toString, undefined?.[Symbol.iterator], null ?? 3].join()").to_js_string(), ",,3");
}

#[test]
fn only_iterables_spread() {
    let shown = JsEngine::new().eval(r#"[() => Math.max(...undefined), () => Math.max(...null), () => [...5], () => [...{}],
        () => new Date(...null), () => [1, ...undefined], () => Array.from(null), () => Array.from(undefined), () => [...Symbol()]]
        .map(work => { try { return work() } catch (error) { return error.name } }).join()"#).to_js_string();
    assert_eq!(shown, ["TypeError"; 9].join(","));
    assert_eq!(JsEngine::new().eval(r#"const read = [];
        function* count() { try { yield 1; yield 2 } finally { read.push('end') } }
        const broken = { [Symbol.iterator]() { return { next() { throw new RangeError('no') } } } };
        let caught = ''; try { [0, ...count(), ...broken] } catch (error) { caught = error.message }
        const many = new Set; for (let i = 0; i < 150000; i++) many.add(i);
        function given() { return [...arguments, ...'ab', ...new Map([[1, 2]])].join('|') }
        [caught, read, [...many].length, Array.from(many).length, Array.from({ length: 2 }).length, Math.min(...[4, 2]), given(7, 8)].join()"#)
        .to_js_string(), "no,end,150000,150000,2,2,7|8|a|b|1,2");
}
