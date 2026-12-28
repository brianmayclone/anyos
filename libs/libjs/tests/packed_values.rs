//! Values written to bytes and read again.

use libjs::vm::packed::{pack, unpack, Host};
use libjs::{JsEngine, JsValue};

const HOST: Host = Host { pack: |_| None, unpack: |_, _| None };

/// Packs `value` in one engine, and shows it with `show(value)` in another.
fn through(value: &str, show: &str) -> String {
    let mut first = JsEngine::new();
    let made = first.eval(value);
    let bytes = pack(first.vm(), &made, HOST).expect("the value can be packed");
    let mut second = JsEngine::new();
    let read = unpack(second.vm(), &bytes, HOST).expect("the bytes can be read");
    for end in 0..bytes.len() {
        assert!(unpack(second.vm(), &bytes[..end], HOST).is_none(), "{value}: {end} of {} bytes", bytes.len());
    }
    second.set_global("value", read);
    let shown = second.eval(&format!("(value => String({show}))(value)"));
    shown.to_js_string()
}

#[test]
fn simple_values_and_containers_stay_the_same() {
    let list = "[1, -1, 0.5, 16383, 16384, NaN, 1e300, 'ä€😀', '', true, false, null, 123456789012345678901234567890n, -5n]";
    assert_eq!(through(list, "value.map(v => typeof v + ':' + v).join()"),
        "number:1,number:-1,number:0.5,number:16383,number:16384,number:NaN,number:1e+300,string:ä€😀,string:,\
         boolean:true,boolean:false,object:null,bigint:123456789012345678901234567890,bigint:-5");
    assert_eq!(through("[-0]", "Object.is(value[0], -0)"), "true");
    assert_eq!(through("[1,,3,,]", "value.length + ' ' + Object.keys(value)"), "4 0,2");
    assert_eq!(through("({ b: 1, a: { c: [undefined] }, __proto: 2, 5: 0 })", "JSON.stringify(value) + ('c' in value.a)"),
        r#"{"5":0,"b":1,"a":{"c":[null]},"__proto":2}true"#);
}

#[test]
fn objects_of_the_language_keep_their_class() {
    assert_eq!(through("new Date(86400000)", "value.toISOString() + (value instanceof Date)"), "1970-01-02T00:00:00.000Ztrue");
    assert_eq!(through("/a(.)\\//giu", "value + value.exec('xA9/')[1] + (value instanceof RegExp)"), "/a(.)\\//giu9true");
    assert_eq!(through("new Map([['k', new Set([1, 'z'])]])", "value.get('k').has('z') + ' ' + value.size + (value instanceof Map)"), "true 1true");
    assert_eq!(through("new RangeError('far')", "value.name + value.message + (value instanceof RangeError)"), "RangeErrorfartrue");
    assert_eq!(through("[Object('s'), Object(4), Object(true)]", "value.map(v => typeof v + v).join()"), "objects,object4,objecttrue");
}

#[test]
fn references_and_buffers_stay_shared() {
    assert_eq!(through("var a = { x: [] }; a.self = a; a.x.push(a.x, a); a",
        "[value.self === value, value.x[0] === value.x, value.x[1] === value]"), "true,true,true");
    let views = "var b = new Uint8Array([1, 2, 3, 4, 5, 6, 7, 8]).buffer; \
        [new Uint16Array(b, 2, 2), new DataView(b, 4), b, new BigInt64Array(b), new Float32Array(0)]";
    assert_eq!(through(views, "(value[0][1] = 257, [value[1].getUint8(0), value[1].byteLength, value[2].byteLength, \
        value[0].length, value[0].buffer === value[2], value[3].length, value[4].length])"), "1,4,8,2,true,1,0");
}

#[test]
fn what_cannot_be_copied_is_refused_as_a_whole() {
    let mut engine = JsEngine::new();
    let deep = "var d = []; for (var i = 0; i < 5000; i++) d = [d]; d";
    for value in ["[() => 1]", "({ s: Symbol() })", "new WeakMap()", "Promise.resolve()", "({ get a() { return 1; } })", deep] {
        let made = engine.eval(value);
        assert!(pack(engine.vm(), &made, HOST).is_none(), "{value}");
    }
}

#[test]
fn damaged_bytes_give_nothing_or_a_value() {
    let mut engine = JsEngine::new();
    let made = engine.eval("[{ a: new Uint8Array(3), m: new Map([[1, /x/g]]) }, 'text', 12345678n, new Date(5)]");
    let bytes = pack(engine.vm(), &made, HOST).unwrap();
    for at in 0..bytes.len() {
        for flip in 0..8 {
            let mut damaged = bytes.clone();
            damaged[at] ^= 1 << flip;
            let _ = unpack(engine.vm(), &damaged, HOST);
        }
    }
    assert!(matches!(unpack(engine.vm(), &[], HOST), None::<JsValue>));
}
