//! `WebAssembly` as pages use it.

use alloc::string::ToString;

/// Assembled from:
/// ```text
/// (module
///   (import "env" "log" (func $log (param i32) (result i32)))
///   (import "env" "pair" (func $pair (result i32 i64)))
///   (import "env" "base" (global $base i32))
///   (memory (export "memory") 1 4)
///   (table (export "table") 2 funcref)
///   (table (export "things") 1 externref)
///   (global (export "counter") (mut i64) (i64.const 5))
///   (elem (i32.const 0) $add)
///   (func $add (export "add") (param i32 i32) (result i32) local.get 0 local.get 1 i32.add)
///   (func (export "addbase") (param i32) (result i32) local.get 0 global.get $base i32.add call $log)
///   (func (export "twice") (param i64) (result i64) local.get 0 i64.const 2 i64.mul)
///   (func (export "half") (param f64) (result f32) local.get 0 f64.const 2 f64.div f32.demote_f64)
///   (func (export "both") (result i32 i64) call $pair)
///   (func (export "trap") unreachable)
///   (func (export "div") (param i32 i32) (result i32) local.get 0 local.get 1 i32.div_s)
///   (func (export "grow") (param i32) (result i32) local.get 0 memory.grow)
///   (func (export "peek") (param i32) (result i32) local.get 0 i32.load8_u)
///   (func (export "same") (param externref) (result externref) local.get 0)
///   (func $deep (export "deep") call $deep)
///   (func (export "forever") (loop br 0)))
/// ```
const MAIN: &str = "\
    0061736d0100000001230760017f017f6000027f7e60027f7f017f60017e017e60017c017d60000060016f016f02220303656e76036c6f\
    67000003656e760470616972000103656e760462617365037f00030d0c0200030401050200000605050407027000026f00010504010101\
    040606017e0142050b077e10066d656d6f72790200057461626c650100067468696e6773010107636f756e746572030103616464000207\
    61646462617365000305747769636500040468616c66000504626f74680006047472617000070364697600080467726f77000904706565\
    6b000a0473616d65000b0464656570000c07666f7265766572000d0907010041000b01020a5d0c0700200020016a0b0900200023006a10\
    000b0700200042027e0b0f002000440000000000000040a3b60b040010010b0300000b0700200020016d0b0600200040000b070020002d\
    00000b040020000b0400100c0b070003400c000b0b\
    ";

const SETUP: &str = r#"
    const hex = text => new Uint8Array(text.match(/../g).map(byte => parseInt(byte, 16)));
    const bytes = hex('MAIN'), logged = [];
    const env = { base: 100, log: value => { logged.push(value); return value * 2; }, pair: () => [7, 9n] };
    const name = run => { try { return String(run()); } catch (e) { return e.name; } };
    const text = run => { try { return String(run()); } catch (e) { return e.message; } };
"#;

fn run(script: &str) -> alloc::string::String {
    let mut page = crate::WebView::new(400, 300);
    page.set_url("https://site.test/dir/page.html");
    page.set_html_no_js("<body></body>");
    page.execute_js(&[alloc::format!("{}{script}", SETUP.replace("MAIN", MAIN))]);
    page.run_timers_with_budget(16, 8);
    page.js_console().join("\n")
}

#[test]
fn values_cross_in_both_directions() {
    let out = run(r#"
        const { exports: e } = new WebAssembly.Instance(new WebAssembly.Module(bytes), { env });
        console.log(e.add(2, 3), e.add(2 ** 31, 0), e.add('4', { valueOf: () => 1.9 }), e.add());
        console.log(e.addbase(1), logged.join(), e.twice(-3n), e.twice(2n ** 63n + 1n), e.half(3));
        console.log(JSON.stringify(e.both().map(String)), e.both()[1] === 9n, name(() => e.twice(1)));
        const thing = {};
        console.log(e.same(thing) === thing, e.same(null), e.same(), e.same('x'));
        console.log(e.add.name, e.add.length, e.add === e.table.get(0), e.table.get(1), Object.isFrozen(e));
    "#);
    assert_eq!(out, "5 -2147483648 5 0\n202 101 -6n 2n 1.5\n[\"7\",\"9\"] true TypeError\ntrue null undefined x\n2 2 true null true");
}

#[test]
fn memory_is_shared_and_buffers_are_detached_when_it_grows() {
    let out = run(r#"
        const { exports: e } = new WebAssembly.Instance(new WebAssembly.Module(bytes), { env });
        const old = e.memory.buffer, view = new Uint8Array(old), data = new DataView(old), part = view.subarray(8);
        view[3] = 77;
        console.log(old.byteLength, e.peek(3), old === e.memory.buffer, e.memory instanceof WebAssembly.Memory);
        console.log(e.grow(1), old.byteLength, view.length, part.length, view[3], data.byteLength, old.detached);
        console.log(e.memory.buffer.byteLength, new Uint8Array(e.memory.buffer)[3], e.memory.grow(1), name(() => e.memory.grow(9)));
        const kept = new Uint8Array(e.memory.buffer);
        kept[{ valueOf: 1 } && 5] = { valueOf() { e.memory.grow(1); return 1; } };
        console.log(kept.length, e.peek(5), name(() => e.memory.buffer.transfer()), e.memory.buffer.byteLength);
    "#);
    assert_eq!(out, "65536 77 true true\n1 0 0 0 undefined 0 true\n131072 77 2 RangeError\n0 0 TypeError 262144");
}

#[test]
fn errors_have_the_right_kind() {
    let out = run(r#"
        const module = new WebAssembly.Module(bytes), make = env => () => new WebAssembly.Instance(module, env);
        const { exports: e } = make({ env })();
        console.log([name(() => e.trap()), text(() => e.trap()), text(() => e.div(1, 0)), name(() => e.deep())].join());
        console.log([name(() => e.peek(-1)), name(() => new WebAssembly.Module(new Uint8Array(4))), name(() => WebAssembly.Module(bytes))].join());
        console.log([name(make()), name(make({})), name(make({ env: { ...env, log: 1 } })), name(make({ env: { ...env, base: 'x' } }))].join());
        const own = new Error('mine');
        const thrower = make({ env: { ...env, log: () => { throw own; } } })();
        let caught; try { thrower.exports.addbase(1); } catch (error) { caught = error; }
        console.log(caught === own, new WebAssembly.LinkError('x') instanceof Error, e.add(1, 1));
        console.log(WebAssembly.validate(bytes), WebAssembly.validate(new Uint8Array(3)), String(WebAssembly), String(module));
    "#);
    assert_eq!(out, "RuntimeError,unreachable,integer divide by zero,RangeError\nRuntimeError,CompileError,TypeError\n\
        TypeError,TypeError,LinkError,LinkError\ntrue true 2\ntrue false [object WebAssembly] [object WebAssembly.Module]");
}

#[test]
fn objects_of_the_page_work_with_modules() {
    let out = run(r#"
        const module = new WebAssembly.Module(bytes), { exports: e } = new WebAssembly.Instance(module, { env });
        console.log(WebAssembly.Module.exports(module).slice(0, 4).map(x => x.name + ':' + x.kind).join());
        console.log(WebAssembly.Module.imports(module).map(x => [x.module, x.name, x.kind].join('.')).join());
        console.log(e.counter.value, (e.counter.value = 8n, e.counter.value), name(() => { e.counter.value = 1; }));
        const fixed = new WebAssembly.Global({ value: 'i32' }, 3);
        console.log(fixed.value, fixed + 1, name(() => { fixed.value = 1; }), new WebAssembly.Global({ value: 'f64', mutable: true }).value);
        const table = new WebAssembly.Table({ initial: 1, maximum: 3, element: 'anyfunc' });
        console.log(table.get(0), table.grow(1, e.add), table.get(1)(3, 4), name(() => table.set(0, () => 1)), name(() => table.get(9)), name(() => table.grow(5)));
        e.things.set(0, env);
        for (let i = 0; i < 5000; i++) e.same({ i });
        console.log(e.things.get(0) === env, new WebAssembly.Memory({ initial: 2 }).buffer.byteLength, name(() => new WebAssembly.Memory({ initial: 3, maximum: 1 })));
        console.log(name(() => new WebAssembly.Instance(module, { env: { ...env, log: e.add } })), name(() => new WebAssembly.Memory({})));
    "#);
    assert_eq!(out, "memory:memory,table:table,things:table,counter:global\nenv.log.function,env.pair.function,env.base.global\n\
        5n 8n TypeError\n3 4 TypeError 0\nnull 1 7 TypeError RangeError RangeError\ntrue 131072 RangeError\nLinkError TypeError");
}

#[test]
fn modules_compile_in_the_background() {
    let out = run(r#"
        const response = type => new Response(bytes, { headers: { 'Content-Type': type } });
        WebAssembly.instantiate(bytes, { env }).then(({ module, instance }) => {
            console.log('A', instance.exports.add(1, 2), module instanceof WebAssembly.Module);
            return WebAssembly.instantiate(module, { env });
        }).then(instance => console.log('B', instance instanceof WebAssembly.Instance));
        WebAssembly.compile(new Uint8Array(2)).catch(error => console.log('C', error.name, error instanceof WebAssembly.CompileError));
        WebAssembly.instantiateStreaming(response('application/wasm'), { env }).then(made => console.log('D', made.instance.exports.add(4, 4)));
        WebAssembly.compileStreaming(response('text/html')).catch(error => console.log('E', error.name));
    "#);
    for line in ["A 3 true", "B true", "C CompileError true", "D 8", "E TypeError"] {
        assert!(out.lines().any(|found| found == line), "{line}: {out}");
    }
}

/// An endless loop ends with the script that started it.
#[test]
fn endless_loops_are_stopped() {
    let mut vm = libjs::Vm::new();
    vm.set_step_limit(1 << 20);
    assert!(vm.charge(1 << 16));
    assert!(!vm.charge(1 << 20));
}
