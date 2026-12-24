// SPDX-License-Identifier: MIT
//! Isolated VM probes. No browser, application bundle or network required.
use libjs::JsEngine;

const ROWS: &str = r#"
    function view(row, index) {
        return {key:row.key, props: {text:row.title, active:row.active, offset:index*32}, old:row};
    }
    function changed(a,b) {
        return a.key !== b.key || a.props.text !== b.props.text ||
            a.props.active !== b.props.active || a.props.offset !== b.props.offset;
    }
    function render() {
        let rows = [];
        for (let i=0; i<128; ++i) rows.push({key:i, title:'message', active:false});
        let previous = rows.map(view), dirty=0;
        for (let pass=0;pass<150;pass++) {
            const row = rows[pass%128];
            row.active = !row.active;
            const next = rows.map(view);
            for (let i=0; i<next.length; ++i)
                if (changed(previous[i], next[i])) ++dirty;
            previous = next;
        }
        return dirty;
    }
    render()
"#;

const ACCESS: &str = r#"
    function subtotal(rows) {
        let total=0;
        for (let i=0;i<rows.length;i++) {
            let item=rows[i];
            if (item.ok) total += item.price * item.count;
        }
        return total;
    }
    function check() {
        let rows=[];
        for (let i=0;i<200;i++) rows.push({ok:i%2==0, price:4, count:2});
        let total=0;
        for (let i=0;i<800;i++) total+=subtotal(rows);
        return total;
    }
    check()
"#;

const EVENTS: &str = r#"
    function makeHandler(state, key) {
        return function(event) {
            if (event.type === 'input' && !event.target.disabled) {
                state[key] = event.target.value;
                state.changes++;
            }
        };
    }
    function run() {
        const state = {changes:0}, handler=makeHandler(state, 'name');
        const input = {type:'input',target:{disabled:false, value: 'sample'}};
        for(let i=0; i<60000; i++) handler(input);
        return state.changes;
    }
    run()
"#;

// Inspect properties on many different receivers with a shared prototype.
// Mix ordinary, computed and absent property reads in one redraw.
const INHERITED: &str = r#"
    function redraw() {
        const base = {padding: 3};
        const defaults = Object.create(base);
        defaults.scale = 2;
        const rows = [];
        for (let i=0; i<128; ++i) {
            const row = Object.create(defaults);
            row.width = i;
            rows.push(row);
        }
        let total=0;
        for (let pass=0; pass<256; ++pass) {
            const key = pass % 2 ? 'padding' : 'scale';
            for (let i=0; i<rows.length; ++i) {
                const row = rows[i];
                if (!row.hidden) total += row.width * row.scale + row.padding + row[key];
            }
        }
        return total;
    }
    redraw()
"#;

#[test]
#[ignore = "manual timing, run in release mode"]
fn dispatch_patterns() {
    for &(label, source, expected) in &[
        ("inherited", INHERITED, 4341760.),
        ("rows", ROWS, 150.),
        ("access", ACCESS, 640000.),
        ("events", EVENTS, 60000.),
    ] {
        let mut engine = JsEngine::new();
        engine.set_step_limit(100_000_000);
        #[cfg(feature = "dispatch-profile")]
        {
            engine.vm().profile = Some(Default::default());
        }
        let start = std::time::Instant::now();
        let value = engine.eval(source);
        let elapsed = start.elapsed().as_micros();
        assert_eq!(value.to_number(), expected, "{label}");
        eprintln!("BENCH {label} {elapsed} steps={}", engine.vm().steps);
        #[cfg(feature = "dispatch-profile")]
        {
            let p = engine.vm().profile.take().unwrap();
            let pairs = p.pairs();
            assert_eq!(pairs.iter().map(|t| t.2).sum::<u64>() + 1, p.dispatches);
            eprintln!("{label} dispatches={}", p.dispatches);
            for (a, b, count) in pairs.iter().take(17) {
                eprintln!("{a} {b} {count}");
            }
        }
    }
}

fn check(source: &str, expected: &str) {
    let mut engine = JsEngine::new();
    let value = engine.eval(source);
    assert!(engine.last_exception().is_none(), "{source}");
    assert_eq!(value.to_js_string(), expected);
}

#[test]
fn member_chains_preserve_accessors_proxies_and_captured_bindings() {
    check(
        r#"
        function read(o) { return o.target.value; }
        let count = 0;
        const item = {target: {value: 1}};
        let out = String(read(item));
        Object.defineProperty(item.target,'value',{get(){ count++; return this.data; }});
        item.target.data = 2;
        out += read(item);
        item.target = new Proxy({value:3},{get(t,key){ count++; return t[key]; }});
        out += read(item);
        const outer = {get target(){ count++; return {value:4}; }};
        out += read(outer);
        function closure() {
            let ref = {value:5};
            const cb = () => ref.value;
            const before=cb();
            ref = {value:6};
            return '' + before + cb();
        }
        out + closure() + ':' + count
    "#,
        "123456:3",
    );
}

#[test]
fn discarded_assignment_preserves_descriptors_and_reentrancy() {
    check(
        r#"
        function update(o, v) { 'use strict'; o.text = v; }
        let out = '';
        const o = {};
        update(o, 'first');
        update(o, 'second');
        out += o.text;
        const proto = {set text(v){out += ':' + this.id + v;}};
        const child = Object.create(proto);
        child.id = 7;
        update(child, 'ok');
        Object.preventExtensions(o);
        update(o, 'valid');
        out += ':' + o.text;
        Object.defineProperty(o, 'text', {writable:false});
        try { update(o,'bad'); } catch(e) { out += ':locked'; }
        try { update(Object.preventExtensions({}),'bad'); } catch(e) { out += ':sealed'; }
        const proxy = new Proxy({}, {set(t,k,v){out += ':' + v; return true;}});
        update(proxy, 'proxy');
        out
    "#,
        "second:7ok:valid:locked:sealed:proxy",
    );
}

#[test]
fn branch_guards_preserve_nans_signed_zero_and_dynamic_array_bounds() {
    check(
        r#"
        function test(a,b) {
            let s = '';
            if (a < b) s += 'l';
            if (a >= b) s += 'g';
            if (a === b) s += 'e';
            if (a !== b) s += 'n';
            return s;
        }
        function loop(list) {
            let sum=0;
            for (let i=0;i<list.length;i++) {
                if (i===0) list.push(3);
                sum += list[i];
            }
            return sum;
        }
        const values=[1,2];
        Object.defineProperty(values, '1', {get(){return 5;}});
        test(NaN, 5) + test(-0,0) + test(1,2) + loop([1,2]) + loop(values)
    "#,
        "ngeln69",
    );
}

#[test]
fn fused_reads_preserve_tdz_and_exceptions() {
    check(
        r#"
        function read() {
            try { return value.data; } catch (e) { return e.name; }
            let value = {data: 'wrong'};
        }
        function thrower(node) {
            try { return node.target.bad; } catch (e) { return e; }
        }
        read() + ':' + thrower({target: {get bad(){throw 'bad';}}})
    "#,
        "ReferenceError:bad",
    );
}

#[test]
fn poll_at_every_position_within_a_fused_sequence() {
    use libjs::bytecode::{Chunk, Constant, Op::*};
    use libjs::Vm;
    // The limit is polled every 1024 steps. A fused sequence crossing the
    // poll would incorrectly reach Return instead of aborting at step 1024.
    let cases: &[(&[_], &[_])] = &[
        (
            &[LoadUndefined, InitLocal(0), Pop],
            &[LoadNull, LoadLocal(0), Eq, Dup, JumpIfFalse(1), Pop],
        ),
        (&[LoadNull, LoadUndefined], &[Eq, Dup, JumpIfFalse(1), Pop]),
        (&[LoadNull, LoadUndefined], &[StrictEq, Dup, JumpIfTrue(1), Pop]),
        (&[LoadNull, LoadNull], &[StrictNe, JumpIfTrue(0)]),
        (&[LoadFalse, LoadTrue], &[Ne, JumpIfFalse(0)]),
        (&[LoadTrue], &[Dup, JumpIfFalse(1), Pop]),
        (&[LoadFalse], &[Dup, JumpIfTrue(1), Pop]),
        (&[LoadTrue], &[Dup, JumpIfTrue(0)]),
        (
            &[
                NewObject,
                Dup,
                LoadTrue,
                SetPropNamed(0),
                Pop,
                InitLocal(0),
                Pop,
            ],
            &[LoadLocal(0), GetPropNamed(0)],
        ),
        (
            &[
                NewObject,
                Dup,
                NewObject,
                Dup,
                LoadTrue,
                SetPropNamed(0),
                Pop,
                SetPropNamed(0),
                Pop,
                InitLocal(0),
                Pop,
            ],
            &[LoadLocal(0), GetPropNamed(0), GetPropNamed(0)],
        ),
        (&[NewObject, LoadConst(1)], &[SetPropNamed(0), Pop]),
        (
            &[LoadConst(1), InitLocal(0), Pop],
            &[LoadLocal(0), LoadConst(1), Lt, JumpIfFalse(0)],
        ),
        (
            &[
                LoadConst(1),
                InitLocal(0),
                Pop,
                NewArray(0),
                InitLocal(1),
                Pop,
            ],
            &[
                LoadLocal(0),
                LoadLocal(1),
                GetPropNamed(2),
                Ge,
                JumpIfTrue(0),
            ],
        ),
        (
            &[
                NewArray(0),
                InitLocal(0),
                Pop,
                LoadConst(1),
                InitLocal(1),
                Pop,
            ],
            &[LoadLocal(0), LoadLocal(1), GetProp],
        ),
    ];
    for &(prefix, ops) in cases {
        for offset in 1..ops.len() {
            let mut chunk = Chunk::new();
            chunk.local_count = 2;
            chunk.add_const(Constant::String("field".into()));
            chunk.add_const(Constant::Number(0.));
            chunk.add_const(Constant::String("length".into()));
            for &op in prefix {
                chunk.emit(op);
            }
            while chunk.offset() + offset < 1023 {
                chunk.emit(Nop);
            }
            for &op in ops {
                chunk.emit(op);
            }
            chunk.emit(LoadTrue);
            chunk.emit(Return);
            let mut vm = Vm::new();
            vm.step_limit = 1023;
            let value = vm.execute(chunk);
            assert!(value.is_undefined(), "{ops:?} at {offset}");
            assert_eq!(vm.steps, 1024);
        }
    }
}

#[cfg(feature = "dispatch-profile")]
#[test]
fn profile_counts_dispatches_separately_from_logical_steps() {
    use libjs::bytecode::{Chunk, Constant, Op::*};
    use libjs::Vm;
    let mut chunk = Chunk::new();
    chunk.local_count = 1;
    chunk.add_const(Constant::String("x".into()));
    for op in [
        NewObject,
        InitLocal(0),
        Pop,
        LoadLocal(0),
        LoadTrue,
        SetPropNamed(0),
        Pop,
        LoadLocal(0),
        GetPropNamed(0),
        Return,
    ] {
        chunk.emit(op);
    }
    let mut vm = Vm::new();
    vm.profile = Some(Default::default());
    assert!(vm.execute(chunk).to_boolean());
    let p = vm.profile.take().unwrap();
    assert_eq!(vm.steps, 10);
    assert_eq!(p.dispatches, 7);
    assert_eq!(p.pairs().iter().map(|(_, _, n)| n).sum::<u64>(), 6);
}

#[test]
fn prototype_reads_observe_edits_shadowing_and_getter_receivers() {
    check(
        r#"
        const defaults = {size: 3};
        const middle = Object.create(defaults);
        const row = Object.create(middle);
        row.base = 4;
        function read(o, key) { return String(o.size) + '/' + String(o[key]); }
        let output = [read(row, 'size')];
        middle.size = 5;
        output.push(read(row, 'size'));
        delete middle.size;
        delete defaults.size;
        output.push(read(row, 'size'));
        let calls = 0;
        Object.defineProperty(middle, 'size', {
            get() { calls++; return this.base + 2; }, configurable: true
        });
        output.push(read(row, 'size'));
        Object.setPrototypeOf(row, {size: 7});
        output.push(read(row, 'size'));
        output.join(',') + ':' + calls
    "#,
        "3/3,5/5,undefined/undefined,6/6,7/7:2",
    );
}

#[test]
fn quoted_selector_keys_are_public_properties() {
    check(
        r##"
        const rules = { "#header": [42], "#content .section": 9 };
        const { "#header": header } = rules;
        rules["#content .section"]++;
        header[0] + rules["#content .section"]
        "##,
        "52",
    );
    check(
        r##"
        class Card {
            #title = 11;
            read() { return this.#title; }
        }
        const card = new Card();
        card["#title"] = 20;
        card.read() + card["#title"]
        "##,
        "31",
    );
}

#[test]
fn equality_branches_keep_only_the_selected_operand() {
    check(
        r#"
        let calls = 0;
        function rhs() { calls++; return "right"; }
        function pick(a, b) {
            let result = [a == b && rhs(), a !== b || rhs(),
                          a === b && rhs(), a != b || rhs()];
            if (a == b) result.push("equal");
            return result.join(",");
        }
        [pick(null, undefined), pick(2, 2), pick(2, 3), calls].join("|")
        "#,
        "right,true,false,right,equal|right,right,right,right,equal|false,true,false,true|6",
    );
}

#[test]
fn null_comparison_fast_path_preserves_temporal_dead_zone_and_strictness() {
    check(
        r#"
        function compare(x) {
            return [null == x, null === x, null != x, null !== x].join(",");
        }
        let error = "";
        try { null == later; let later; } catch (e) { error = e.name; }
        [compare(null), compare(undefined), compare({}), error].join("|")
        "#,
        "true,true,false,false|true,false,false,true|false,false,true,true|ReferenceError",
    );
}

#[test]
fn literal_accessors_keep_creation_order_and_their_other_half() {
    check(
        r#"
        const key = 'b';
        let value = 0;
        const obj = {
            z: 1,
            get a() { return value; },
            set [key](n) { value = n; },
            middle: 2,
            set a(n) { value = 2 * n; },
            get [key]() { return value + 1; },
            end: 3
        };
        obj.a = 4;
        const first = obj.b;
        obj.b = 5;
        [Object.keys(obj).join(','), first, obj.a].join(':');
    "#,
        "z,a,b,middle,end:9:5",
    );
}

#[test]
fn pending_generator_throw_precedes_resumed_code() {
    check(
        r#"
        let resumed = false;
        function* values() {
            yield 1;
            resumed = true;
        }
        const marker = {};
        const iter = values();
        let same = false;
        const first = iter.next().value;
        try { iter.throw(marker); } catch (e) { same = e === marker; }
        [first, resumed, same, 2 + 3].join(':');
    "#,
        "1:false:true:5",
    );
}

#[test]
fn cancellation_is_confined_to_one_vm_and_preserves_ordinary_budgets() {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;
    const WORK: &str = "(function(){ let i = 0; while (i < 10000) ++i; return i; })()";
    let stale = Arc::new(AtomicBool::new(false));
    let mut previous = JsEngine::new();
    previous.vm().set_cancellation(Some(stale.clone()));
    assert_eq!(previous.eval(WORK).to_number(), 10000.);
    stale.store(true, Ordering::Relaxed);
    assert!(matches!(previous.eval(WORK), libjs::JsValue::Undefined));
    // Machine code finishes the block it is in.
    assert!((1024..1040).contains(&previous.vm().steps), "{}", previous.vm().steps);

    let mut next = JsEngine::new();
    assert_eq!(next.eval(WORK).to_number(), 10000.);
    next.set_step_limit(2048);
    assert!(matches!(next.eval(WORK), libjs::JsValue::Undefined));
    // The first check beyond the limit ends it.
    assert!((2049..=3072).contains(&next.vm().steps), "{}", next.vm().steps);
}
