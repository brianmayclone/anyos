// SPDX-License-Identifier: MIT
//! Language semantics that obfuscated player and framework code relies on.
//! Expected values follow ECMA-262 and were cross-checked with another engine.
use libjs::JsEngine;

#[track_caller]
fn check(source: &str, expected: &str) {
    assert_eq!(JsEngine::new().eval(source).to_js_string(), expected, "{source}");
}

#[test]
fn numeric_operators_convert_objects() {
    check("const o={valueOf(){return 6}};[o-1,o*2,o/2,o%4,o**2,o<7,o>=6,o==6,[5]-1,new Date(5)-new Date(3)].join()",
        "5,12,3,2,36,true,true,true,4,2");
    check("const l=[];({valueOf(){l.push('a');return 1}})-({valueOf(){l.push('b');return 1}});l.join()", "a,b");
    check("try{({valueOf(){throw new RangeError('v')}})*1}catch(e){e.name}", "RangeError");
    check("[2n**10n,7n&3n,-5n|2n,1n<<65n,-5n>>1n,1n==1,2n>1].join()",
        "1024,3,-5,36893488147419103232,-3,true,true");
    check("try{1n/0n}catch(e){e.name}", "RangeError");
}

#[test]
fn date_strings_honour_offsets() {
    for (text, seconds) in [
        ("1969-12-31T15:00:02.000-09:00", 2),
        ("1970-01-01T11:45:05.000+11:45", 5),
        ("Dec 31 1969 19:00:12 EST", 12),
        ("Thu, 01 Jan 1970 00:00:05 GMT", 5),
        ("Jan 1, 1970 01:00 GMT+0100", 0),
        ("1/1/1970 12:01 AM", 60),
    ] {
        check(&format!("new Date('{text}')/1000"), &seconds.to_string());
    }
    check("[Date.parse('foo'),Date.parse('2020-13-01')].join()", "NaN,NaN");
    check("Object.keys(new Date(0)).length", "0");
    check("new Date(2020,12,31,25).toISOString()", "2021-02-01T01:00:00.000Z");
    check("JSON.stringify([new Date(NaN),new Date(0)])", "[null,\"1970-01-01T00:00:00.000Z\"]");
}

#[test]
fn strings_are_utf16() {
    check(r#"const s="a😀b";[s.length,s[1]+s[2]==="😀",s.slice(0,2).charCodeAt(1),s.indexOf("b"),s.search(/b/),s.match(/./g).length,s.match(/./gu).length,[...s].length].join()"#,
        "4,true,55357,3,3,4,3,3");
    check(r#"["\ud83d".charCodeAt(0),String.fromCharCode(0xd83d,0xde00)==="😀","\ud800".isWellFormed(),JSON.stringify("\ud800"),JSON.parse('"\\ud800x"').length].join()"#,
        "55357,true,false,\"\\ud800\",2");
}

#[test]
fn functions_report_their_source() {
    check("function a (x) { return x /*c*/ } String(a)", "function a (x) { return x /*c*/ }");
    check("String(class A { m ( ) {} })", "class A { m ( ) {} }");
    check("String(({ async f ( ) {} }).f)", "async f ( ) {}");
    check("String(async p=>p)", "async p=>p");
}

#[test]
fn argument_lists_and_spread() {
    check("String.fromCharCode.apply(null,new Uint8Array([72,105]))", "Hi");
    check("Math.max.apply(null,{length:2,0:4,get 1(){return 9}})", "9");
    check("Object.keys({b:1,a:2,...{z:1,y:2,1:3},c:3}).join()", "1,b,a,z,y,c");
    check("'x' in new Proxy({},{has(){return true}})", "true");
}

#[test]
fn collections_iterate_live_and_index_keys() {
    check("const m=new Map([[NaN,1],[-0,2]]);[m.get(NaN),m.get(0),Object.is([...m.keys()][1],0)].join()", "1,2,true");
    check("const s=new Set([1,2,3]),l=[];for(const v of s){l.push(v);if(v<3){s.delete(v);s.add(v+10)}}l.join()+'|'+[...s].join()",
        "1,2,3,11,12|3,11,12");
    check("const c={m:new Map([[1,{q:2}]])};c.self=c;const d=structuredClone(c);[d.self===d,d.m.get(1).q,d.m!==c.m].join()",
        "true,2,true");
    // Linear lookup needed minutes in a debug build.
    check("const m=new Map();for(let i=0;i<50000;i++)m.set('k'+i,i);let n=0;for(let i=0;i<50000;i++)n+=m.get('k'+i);n", "1249975000");
}

#[test]
fn eval_completion_of_a_branch_keeps_the_loop_iterator() {
    check("const g={};let n=0;for(const v of [1,9,2]){n+=v;if(v<3)g}n", "12");
    check("if(1){5}", "5");
}

#[test]
fn boolean_wrappers_convert_to_their_value() {
    check("const b=Object(true),f=new Boolean(false);[b==true,b==1,b+1,f==0,Object.keys(f).length].join()",
        "true,true,2,true,0");
}

#[test]
fn proxies_in_the_prototype_chain_take_over_lookups() {
    // Component wrappers construct with a Proxy of the element as prototype.
    check("class G{constructor(){this.a=1;this.b=this.m()}m(){return 'm'}}const el={tag:'t'};function X(){}\
        X.prototype=new Proxy(el,{get:(t,k)=>k in t?t[k]:G.prototype[k],set(t,k,v){t[k]=v;return true}});\
        const o=Reflect.construct(G,[],X);[el.a,el.b,Object.keys(o).length,o.tag].join()", "1,m,0,t");
    check("const l=[],p=new Proxy({},{get(t,k,r){l.push('g'+k+(r===o));return 5},set(t,k,v,r){l.push('s'+k+(r===o));return true},\
        has(t,k){l.push('h'+k);return true}});const o=Object.create(p);o.x+=1;o[2]=3;'q' in o;l.join()",
        "gxtrue,sxtrue,s2true,hq");
    check("const o=Object.create(new Proxy({get q(){return this.w},w:1},{}));o.w=3;o.q+Object.keys(o).join()", "3w");
    check("class B{constructor(){this.n=new.target.name}m(){return 1}}const P=new Proxy(B,{});class C extends P{}\
        const c=new C;[c.n,c.m(),c instanceof B].join()", "C,1,true");
    check("const l=[];const p=new Proxy({a:1},{deleteProperty(t,k){l.push(k);return delete t[k]}});delete p.a;l.join()+('a' in p)",
        "afalse");
}

#[test]
fn large_functions_resolve_shadowed_names_and_constants() {
    // More names than the compiler scans linearly, with shadowing on both
    // sides of the limit and after leaving a block.
    let vars: String = (0..60).map(|i| format!("let v{i}={i};")).collect();
    let code = format!(
        "(function(){{let x='outer';{vars}const r=[];{{let x='in',v3='s';r.push(x,v3,(()=>x+v59)())}}\
         r.push(x,v3,(()=>x+v3)());{{let v3=9;r.push(v3)}}r.push(v3,'v3',3,-0===0,1/-0);return r.join()}})()"
    );
    check(&code, "in,s,in59,outer,3,outer3,9,3,v3,3,true,-Infinity");
}

#[test]
fn redefining_an_accessor_keeps_unspecified_fields() {
    let mut engine = libjs::JsEngine::new();
    let value = engine.eval(
        r#"(function() {
            function K() {}
            function flags(o, k) {
                var d = Object.getOwnPropertyDescriptor(o, k);
                return [typeof d.get, typeof d.set, d.enumerable, d.configurable].join();
            }
            [K.prototype, K].forEach(function(o) {
                Object.defineProperties(o, {a: {configurable: true, enumerable: true, get: function() { return 7; }}});
                Object.defineProperties(o, {a: {set: function(v) {}}});
            });
            var out = [new K().a, flags(K.prototype, 'a'), K.a, flags(K, 'a')];
            Object.defineProperty(K, 'a', {get: undefined});
            out.push(K.a, flags(K, 'a'));
            return out.join('|');
        })()"#,
    );
    assert_eq!(
        value.to_js_string(),
        "7|function,function,true,true|7|function,function,true,true||undefined,function,true,true"
    );
}

#[test]
fn declarations_inside_with_bypass_the_object() {
    for (body, expected) in [
        ("const {a:_a}=V; const b=_a+1; return b+y", "7"),
        ("let q=1; q=q+1; q++; ++q; return [q, typeof q, y].join()", "4,number,5"),
        ("let y=1; return y", "1"),
        ("let s=0; for (let i=0;i<3;i++) s+=i+y; return s", "18"),
        ("let q=2; return (()=>q*y)()", "10"),
        ("return (function(){ var y=3; y++; return y })()+y", "9"),
        ("y=8; var z=2; y+=z; return o.y", "10"),
        ("let f=function(){return this===undefined||this===globalThis}; return f()", "true"),
        ("return m()===o && (()=>m())()===o", "true"),
        ("for (;;) { break } return y", "5"),
        ("let n=0; for (let i=0;i<3;i++) { with({y:i}) { if (i==1) continue; n+=y } } return n+y", "7"),
        ("a: { with({y:1}) { break a } } return y", "5"),
        ("a: { with({y:1}) { try { break a } finally { o.f=y } } } return o.f+y", "6"),
        ("try { with({y:1}) { throw y } } catch (e) { return e+y }", "6"),
    ] {
        let source = format!(
            "(function(V,o){{o.m=function(){{return this}};with(o){{{body}}}}})({{a:1}},{{y:5}})"
        );
        check(&source, expected);
    }
}

#[test]
fn conversion_reads_its_methods_through_getters() {
    check("var o={get toString(){return ()=>'text'}, valueOf:undefined}; `${o}`+o", "texttext");
    check("var o={get valueOf(){return ()=>4}}; o*2", "8");
    check("var o={get valueOf(){throw new RangeError('no')}}; try { o*2 } catch (e) { e.name }", "RangeError");
}

#[test]
fn a_nullish_base_ends_the_whole_optional_chain() {
    for (source, expected) in [
        ("e?.a?.b[0]", "undefined"),
        ("n?.b.c[hit()].d", "undefined"),
        ("n?.b(hit())[hit()].c(hit())", "undefined"),
        ("n?.[hit()].x[1]?.y.z", "undefined"),
        ("o.s?.c.map(x=>x+1)[0]", "8"),
        ("o?.s?.c[0]", "7"),
        ("o.m?.()[0].me()===o.list[0]", "true"),
        ("o.none?.(hit())[0].x", "undefined"),
        ("n?.m?.(hit())[0]", "undefined"),
        ("o?.['m']?.().length", "1"),
        ("o.m?.(...[1,2])[0].k", "3"),
        ("e?.(hit())[0]", "undefined"),
        ("delete n?.a.b[hit()]", "true"),
        ("delete o?.gone + ',' + ('gone' in o)", "true,false"),
        ("delete o.deep?.x.y + ',' + ('y' in o.deep.x)", "true,false"),
        ("(()=>{try{return (n?.a).b}catch(x){return x.name}})()", "TypeError"),
        ("(o?.m)()[0].k", "3"),
        ("new (class{#p=[4];r(q){return q?.#p[0]}})().r(null)", "undefined"),
        ("n?.a[0]===undefined ? 'ok' : 'no'", "ok"),
        ("`${n?.a[0]?.b ?? 'def'}`", "def"),
    ] {
        check(&format!("var hits=0, hit=()=>{{hits++;return 0}}, e, n=null, o={{s:{{c:[7]}},gone:1,deep:{{x:{{y:1}}}},list:[{{k:3,me(){{return this}}}}],m(){{return this.list}}}};\
            var r=String({source}); hits ? 'evaluated '+hits : r"), expected);
    }
}

#[test]
fn class_fields_define_own_properties() {
    for (source, expected) in [
        ("class A{static name='q'} A.name", "q"),
        ("class A{static length=5} A.length", "5"),
        ("class A{static name;} String(A.name)+Object.hasOwn(A,'name')", "undefinedtrue"),
        ("class A{} class B extends A{static name=f()} function f(){return 'late'} B.name", "late"),
        ("class A{static name(){return 1}} A.name()", "1"),
        ("class A{static ['na'+'me']='c'} A.name", "c"),
        ("class A{static #p=3; static q=A.#p+1} A.q", "4"),
        ("var hit=0; class A{set x(v){hit++}} class B extends A{x=1} var b=new B; hit+','+b.x+','+Object.hasOwn(b,'x')", "0,1,true"),
        ("class A{} Object.defineProperty(A.prototype,'x',{value:1}); class B extends A{x=2} var b=new B; b.x=3; b.x", "3"),
        ("class A{constructor(){Object.preventExtensions(this)}} class B extends A{x=1} try{new B}catch(e){e.name}", "TypeError"),
        ("class A{constructor(){Object.defineProperty(this,'x',{value:1})}} class B extends A{x=2} try{new B}catch(e){e.name}", "TypeError"),
        ("var log=''; class A{constructor(){return new Proxy(this,{defineProperty(t,k,d){log+=k;return Reflect.defineProperty(t,k,d)}})}} class B extends A{x=1} new B().x+log", "1x"),
        ("class A{1='one'; 'two words'=2; f=()=>this.g; g=7} var a=new A; a[1]+a['two words']+a.f()", "one27"),
        ("class A{x=1; y=this.x+1} Object.keys(new A).join()", "x,y"),
        ("class A{x=1; x=2} new A().x", "2"),
    ] {
        check(source, expected);
    }
}

#[test]
fn big_integer_arrays_hold_64_bit_elements() {
    for (source, expected) in [
        ("var a=new BigInt64Array(2); a[0]=-5n; a[1]=2n**63n; a.join()+typeof a[0]", "-5,-9223372036854775808bigint"),
        ("var a=new BigUint64Array([1n,-1n]); a[1]", "18446744073709551615"),
        ("new BigUint64Array(new BigInt64Array([-1n]))[0]", "18446744073709551615"),
        ("var b=new ArrayBuffer(16); new Uint8Array(b)[8]=7; new BigInt64Array(b,8)[0]", "7"),
        ("[BigInt64Array.BYTES_PER_ELEMENT,new BigUint64Array(3).byteLength,BigInt64Array.name].join()", "8,24,BigInt64Array"),
        ("Object.prototype.toString.call(new BigInt64Array)", "[object BigInt64Array]"),
        ("try{new BigInt64Array([1])}catch(e){e.name}", "TypeError"),
        ("try{new BigInt64Array(new Uint8Array(1))}catch(e){e.name}", "TypeError"),
        ("try{new Uint8Array(1).set(new BigInt64Array(1))}catch(e){e.name}", "TypeError"),
        ("new BigInt64Array([3n,-1n,2n]).sort().join()", "-1,2,3"),
        ("new BigInt64Array([3n,-1n,2n]).sort((a,b)=>a<b?1:-1).join()", "3,2,-1"),
        ("new BigInt64Array(3).fill(4n,1).join()", "0,4,4"),
        ("new BigInt64Array([1n,2n]).with(0,9n).join()", "9,2"),
        ("var a=new BigInt64Array([1n,2n,3n]); [a.indexOf(2n),a.indexOf(2),a.includes(3n),[...a.subarray(1)].join('')].join()", "1,-1,true,23"),
        ("var s=0n; new BigInt64Array([1n,2n]).forEach(v=>s+=v); s", "3"),
        ("BigInt64Array.from([1n,2n],v=>v*2n).map(v=>v+1n).filter(v=>v>3n).join()", "5"),
        ("var a=new Uint8Array(3); a.set([1,'2',{valueOf(){return 3}}]); a.fill(300,2).join()", "1,2,44"),
        ("new Float32Array(new Int16Array([-2])).join()", "-2"),
    ] {
        check(source, expected);
    }
}

#[test]
fn define_properties_takes_symbols_and_only_enumerable_keys() {
    check(
        "const s=Symbol('s'),h=Symbol('h'),d={a:{value:1},[s]:{get:()=>2}};\
         Object.defineProperty(d,h,{value:{value:3},enumerable:false});\
         Object.defineProperty(d,'n',{value:{value:4},enumerable:false});\
         const o=Object.defineProperties({},d),c=Object.create({},d);\
         [o.a,o[s],o[h],o.n,c[s],Object.getOwnPropertySymbols(o).length].join()",
        "1,2,,,2,1",
    );
    check("const o={};try{Object.defineProperties(o,{get a(){throw new RangeError('x')}})}catch(e){e.name}", "RangeError");
}

#[test]
fn continue_in_do_while_checks_the_condition() {
    check("let i={v:1},n=0;do{let e=i.v;n+=e;if(e){let k=e;if(k){i=undefined;continue}}i=i.next}while(i!==undefined);n", "1");
    check("(()=>{let i={s:{f:1}},n=0;do{let e=i.s,r=!1;r=(1&e.f)!=0;if(r){let n=e.f;if(void 0!==n){if(1===n){let e=i.s,r=e.f;if(!(60&r)){i=i.next;continue}}}}i=i.next}while(void 0!==i);return 'end'})()", "end");
}

#[test]
fn finally_sees_the_scope_of_its_try_statement() {
    check("(()=>{const i='out',l=[];(()=>{try{let i='in';l.push(i);return i}finally{l.push(i)}})();return l.join()})()", "in,out");
    check("(()=>{let i='out',l=[];const f=()=>{try{let n,i=null;if(null==i)return;l.push('no')}catch(e){l.push(e.name)}finally{l.push(i)}};f();return l.join()})()", "out");
    check("(()=>{let i='out',l=[];for(const a of [1,2]){try{let i='in';if(a==1)continue;break}finally{l.push(i)}}return l.join()})()", "out,out");
    check("(()=>{let i='out',l=[];const f=()=>{try{const i='in';{const i='deep';try{let i='x';return ()=>i}finally{l.push(i)}}}finally{l.push(i)}};l.push(f()());return l.join()})()", "deep,out,x");
    check("(()=>{let i='out',l=[];const f=()=>{try{let i='in';const g=()=>i;return g()}finally{l.push((()=>i)())}};l.push(f());return l.join()})()", "out,in");
}

#[test]
fn continue_by_label_goes_to_the_labelled_loop() {
    check("let n=0;a:for(let i=0;i<3;i++){let k=0;while(true){n++;if(k++)continue a}}n", "6");
    check("let n=0,i=0;a:do{for(;;){n++;continue a}}while(++i<3);n", "3");
    check("let n=0,i=0;a:while(i++<3){do{n++;continue a}while(true)}n", "3");
    check("let l=[];a:for(const x of [1,2]){for(const y of [1,2]){if(y==2)continue a;l.push(x+y)}}l.join()", "2,3");
}

#[test]
fn block_bindings_are_checked_before_their_declaration() {
    let name = |body: &str| format!("(()=>{{try{{{body};return 'none'}}catch(e){{return e.name}}}})()");
    for body in [
        "{x;let x}", "{x=1;let x}", "{x++;let x}", "{typeof x;let x}", "{(()=>x)();let x}", "{let x=x}",
        "switch(2){case 1:let x=1;break;case 2:x}", "for(let i=0;i<2;i++){if(i)x;let x=1;if(!i)continue;}",
    ] {
        check(&name(body), "ReferenceError");
    }
    for body in ["{const x=1;x=2}", "{const x=1;x++}", "for(const x of [1])x=2", "{const x=1;x+=1}"] {
        check(&name(body), "TypeError");
    }
    for body in [
        "{let x;x;x=1;x++}", "switch(1){case 1:let x=1;case 2:x=2;x++}", "{f();function f(){}}",
        "for(let i=0;i<3;i++){let x;x=i;x++}", "{class A{static b=A}new A}", "for(const [a,b] of [[1,2]]){a+b}",
        "try{throw 1}catch(e){e=2}", "{let {a,b=a}={a:1};a=b}",
    ] {
        check(&name(body), "none");
    }
}

#[test]
fn jumps_release_what_the_loops_they_leave_hold() {
    let log = "const l=[];const it=n=>({[Symbol.iterator](){let i=0;return{next:()=>({value:++i,done:i>3}),return(){l.push('r'+n);return{}}}}});";
    for (body, expected) in [
        ("for(const x of [1,2,3]){switch(x){case 2:continue}l.push(x)}", "1,3"),
        ("for(const x of [1,2]){for(const k in {a:1,b:2}){switch(k){case 'a':break;default:break}l.push(x+k)}}", "1a,1b,2a,2b"),
        ("a:for(const x of [1,2]){for(const y in {p:1,q:2}){switch(y){case 'q':continue a}l.push(x+y)}}", "1p,2p"),
        ("a:for(const x of it('a')){for(const y of it('b')){if(x==2)break a;l.push(x);continue a}}", "1,rb,rb,ra"),
        ("for(const o of [1,2]){a:for(const x of it(o)){for(const y of it('b')){break a}}l.push(o)}", "rb,r1,1,rb,r2,2"),
        ("for(const o of [1,2]){a:{for(const x of it(o)){break a}l.push('no')}l.push(o)}", "r1,1,r2,2"),
        ("a:b:for(const x of [1,2,3]){for(;;){if(x==1)continue a;break b}}l.push('end')", "end"),
        ("for(const x of [1,2]){try{for(const y of it('i')){try{continue}finally{l.push(y);break}}}finally{l.push('f')}}", "1,ri,f,1,ri,f"),
        ("for(const x of [1,2,3]){try{for(;;){try{throw 1}catch(e){break}}}finally{if(x==2)break;l.push(x)}}", "1"),
        ("for(const x of [1,2,3]){for(const y of [7]){try{l.push(x)}finally{}}}", "1,2,3"),
        ("a:for(const x of [1,2]){for(;;){try{continue a}finally{l.push(x)}}}", "1,2"),
        ("(()=>{for(const x of it('a')){for(const y of it('b')){try{return l.push('v')}finally{l.push('f')}}}})()", "v,f,rb,ra"),
        ("l.push((()=>{for(const x of it('a')){return x}})())", "ra,1"),
        ("(()=>{for(const o of [1,2]){for(const x of [1,2]){try{return 0}finally{l.push(o);break}}}})()", "1,2"),
        ("a:{l.push(1);break a;l.push(2)}l.push(3)", "1,3"),
        ("a:switch(1){case 1:for(;;)break a}l.push('s')", "s"),
        ("let n=0;do{for(const c of [1,2]){if(c==2)continue}n++}while(n<2);l.push(n)", "2"),
    ] {
        check(&format!("{log}{body}\nl.join()"), expected);
        check(&format!("(()=>{{{log}{body}\nreturn l.join()}})()"), expected);
    }
    check("a:for(const x of [1,2]){for(const y of [1]){x;continue a}}", "undefined");
    check("a:{5;break a}7", "7");
}

#[test]
fn regular_expressions_know_every_unicode_property() {
    check(r"const r=/([^\p{White_Space}\p{Pattern_Syntax}]*)/yu;r.lastIndex=1;r.exec('{appName}, x')[1]", "appName");
    check(r"[/\p{Pat_Syn}/u.test('a'),/\p{Pat_Syn}/u.test('{'),/\p{Pat_WS}/u.test('\u200e'),/\p{XIDS}/u.test('ä')].join()", "false,true,true,true");
    check(r"[/^\p{sc=Yiii}$/u.test('\ua000'),/^\p{scx=Cherokee}$/u.test('Ꭰ'),/^\p{Script=Zinh}$/u.test('\u0301')].join()", "true,true,true");
    check(r"[/^\p{ASCII}+$/u.test('abc'),/\p{Cased}/u.test('1'),/\p{Join_C}/u.test('\u200d')].join()", "true,false,true");
    check(r"try{/\p{Nonsense}/u.test('a');'none'}catch(e){e.name}", "SyntaxError");
    check(r"try{/\p{Script=Pattern_Syntax}/u;'none'}catch(e){e.name}", "SyntaxError");
    check(r"try{new RegExp('\\p{Nonsense}','u');'none'}catch(e){e.name}", "SyntaxError");
    check(r"/\p{x}/.test('p{x}')", "true");
}

#[test]
fn raw_text_of_templates() {
    let mut engine = libjs::JsEngine::new();
    for (code, expected) in [
        (r"String.raw`a\n${1}\u0041`", r"a\n1\u0041"),
        ("var L=String.raw;L`x${1}${'y'}`", "x1y"),
        ("String.raw({raw:['a','b','c']},1)", "a1bc"),
        ("String.raw({raw:'xyz'},0,1,2)", "x0y1z"),
        ("String.raw({raw:{length:2,0:'p',1:'q'}},{toString(){return '-'}})", "p-q"),
        ("try{String.raw`${{toString(){throw new RangeError('no')}}}`}catch(e){e.name}", "RangeError"),
        ("try{String.raw({})}catch(e){e.name}", "TypeError"),
    ] {
        assert_eq!(engine.eval(code).to_js_string(), expected, "{code}");
    }
}

#[test]
fn own_properties_are_told_from_inherited_ones() {
    let mut engine = libjs::JsEngine::new();
    let result = engine.eval(
        "var y=Symbol('y'), o=Object.create({up:1},{get:{get:function(){throw 1}},u:{value:undefined}}); o[y]=1; o[3]=1;\
         var has=Object.prototype.hasOwnProperty, r=[];\
         ['up','get','u','3','toString','no'].forEach(function(k){r.push(has.call(o,k))});\
         r.push(has.call(o,y), has.call(o,Symbol('y')), has.call(o,3), has.call(new String('ab'),'1'),\
         has.call(new String('ab'),'length'), has.call(new String('ab'),'2'), has.call(new Uint8Array(2),'1'), has.call(new Uint8Array(2),'2'));\
         delete o.u; delete o[3]; r.push(has.call(o,'u'), has.call(o,3)); r.join()",
    );
    assert_eq!(
        result.to_js_string(),
        "false,true,true,true,false,false,true,false,true,true,true,false,true,false,true,false"
    );
}

#[test]
fn objects_behind_a_proxy_without_traps_behave_like_themselves() {
    let setup = "const t={a:1},p=new Proxy(t,{});";
    for (code, expected) in [
        ("Object.defineProperty(p,'s',{get:()=>7,configurable:true});[p.s,t.s].join()", "7,7"),
        ("Object.defineProperty(p,'h',{value:3});[p.h,Object.keys(p),Object.getOwnPropertyDescriptor(t,'h').writable].join()", "3,a,false"),
        ("Object.defineProperties(p,{x:{value:1,enumerable:true}});Object.keys(t).join()", "a,x"),
        ("Reflect.defineProperty(p,'r',{value:5});String(t.r)", "5"),
        ("[p.hasOwnProperty('a'),Object.hasOwn(p,'a'),p.propertyIsEnumerable('a'),'a' in p].join()", "true,true,true,true"),
        ("Object.preventExtensions(p);[Object.isExtensible(p),Object.isExtensible(t)].join()", "false,false"),
        ("Object.freeze(p);try{t.a=2}catch(e){}[t.a,Object.isFrozen(p),Object.isFrozen(t)].join()", "1,true,true"),
        ("Object.seal(p);[Object.isSealed(p),Object.isSealed(t),delete t.a].join()", "true,true,false"),
        ("const seen=[];const q=new Proxy(t,{defineProperty(o,k,d){seen.push(k,d.value);return Reflect.defineProperty(o,k,d)}});Object.defineProperty(q,'z',{value:9});[seen,t.z].join()", "z,9,9"),
        ("const q=new Proxy(t,{defineProperty(){return false}});try{Object.defineProperty(q,'z',{value:9});'none'}catch(e){e.name}", "TypeError"),
    ] {
        check(&format!("{setup}{code}"), expected);
    }
}

#[test]
fn only_closed_objects_are_sealed_or_frozen() {
    check("[Object.isFrozen({}),Object.isSealed({}),Object.isFrozen(Object.freeze({get a(){return 1}})),Object.isFrozen(1)].join()", "false,false,true,true");
}

#[test]
fn object_rest_copies_like_object_spread() {
    let source = "const y=Symbol('y'),t={as:'button',id:null,x:1},log=[];\
        const p=new Proxy(t,{get(o,k){log.push('get '+k);return o[k]}});\
        const r=[];{let {...s}=p;r.push(s)}{let {id,...s}=p;r.push(s)}{let v,s;const k='as';({[k]:v,...s}=p);r.push(v,s)}\
        {let {[y]:v,...s}={[y]:4,b:1};r.push(v,s)}{let v;({['a'+1]:v=5}={});r.push(v)}\
        {let {...s}={[y]:7};r.push(s[y])}\
        try{let {...s}=null}catch(e){r.push(e.name)}try{let {...s}={get a(){throw 1}}}catch(e){r.push(e)}\
        JSON.stringify(r)";
    assert_eq!(
        libjs::JsEngine::new().eval(source).to_js_string(),
        "[{\"as\":\"button\",\"id\":null,\"x\":1},{\"as\":\"button\",\"x\":1},\"button\",{\"id\":null,\"x\":1},\
         4,{\"b\":1},5,7,\"TypeError\",1]"
    );
}

#[test]
fn class_fields_see_no_variables_of_the_constructor() {
    let setup = "var log=[],f={X:7},a='outer',arr=()=>a;";
    for (code, expected) in [
        ("class A{v=f.X;constructor(a){let {f=1}=a;this.w=f}}let o=new A({});[o.v,o.w].join()", "7,1"),
        ("class A{v=a;constructor(a){this.w=a;var f=2}}let o=new A('in');[o.v,o.w].join()", "outer,in"),
        ("class A{v=()=>a+f.X;constructor(a,f){this.w=()=>a+f}}let o=new A(1,2);[o.v(),o.w()].join()", "outer7,3"),
        ("class B{}class A extends B{v=[f.X,()=>()=>a];constructor(a){let f=a;super();this.w=f}}let o=new A(3);[o.v[0],o.v[1]()(),o.w].join()", "7,outer,3"),
        ("(function(){let f=5,g=6;class A{x=f+g;['k'+f]=()=>this.x+f;#p=g;constructor(f){let g=f;this.q=this.#p+f+g}}let o=new A(1);return[o.x,o.k5(),o.q].join()})()", "11,16,8"),
        ("class A{v=(a=>a+1)(4);w=this.v;constructor(v){this.z=[v,this.v]}}let o=new A(0);[o.v,o.w,o.z].join()", "5,5,0,5"),
        ("class A{v=class{u=a;constructor(a){this.t=a}};constructor(a){this.i=new this.v(a)}}let o=new A(9);[o.i.u,o.i.t].join()", "outer,9"),
        ("class A{v=function(){return a};constructor(a){for(let f of[1])this.w=()=>f+a}}let o=new A(2);[o.v(),o.w()].join()", "outer,3"),
    ] {
        check(&format!("{setup}{code}"), expected);
    }
}

#[test]
fn the_prototype_of_a_constructor_keeps_its_attributes() {
    let setup = "var D=o=>{const d=Object.getOwnPropertyDescriptor(o,'prototype');return d?''+[+d.writable,+d.enumerable,+d.configurable]:'-'};";
    for (code, expected) in [
        ("[Map,Error,Array,Promise,Intl.DateTimeFormat,Object].map(D).join(' ')", "0,0,0 0,0,0 0,0,0 0,0,0 0,0,0 0,0,0"),
        ("function f(){}f.prototype={a:1};D(f)+new f().a+Object.keys(f)", "1,0,01"),
        ("let f=()=>1;f.prototype=2;D(f)+Object.keys(f)", "1,1,1prototype"),
        ("var F=Intl.DateTimeFormat;function f(){}const d=Object.getOwnPropertyDescriptors(F);d.prototype.value=f.prototype={x:5};\
          Object.defineProperties(f,d);D(f)+' '+new f().x", "0,0,0 5"),
        ("try{Object.defineProperty(Map,'prototype',{value:{}});'nein'}catch(e){e.name}", "TypeError"),
        ("class A{static prototypes=1}Object.keys(A).join()", "prototypes"),
    ] {
        check(&format!("{setup}{code}"), expected);
    }
}

#[test]
fn in_inside_brackets_of_a_for_loop_is_an_operator() {
    let setup = "var o={a:1,b:2},r='',n,e;";
    for (code, expected) in [
        ("for((e=!('a'in o)||1===2,n=0);n<3;n++)r+=n;e+r", "false012"),
        ("for(e=['a'in o,{x:'c'in o}],n=0;n<2;n++)r+=n;e[0]+r+e[1].x", "true01false"),
        ("for(var i=('a'in o)?1:0;i<3;i++)r+=i;r", "12"),
        ("for(var i=1?'a'in o:0,k=0;k<2;k++)r+=k;i+r", "true01"),
        ("for(var f=function(){for(var k in o)r+=k;return 'b'in o},i=0;i<1;i++)e=f();r+e", "abtrue"),
        ("for(n in o)r+=n;for(var k in o)r+=k;for((n)in o)r+=n;for(o['z']in{q:1})r+=o.z;r", "abababq"),
        ("for(var x of['a','c'])r+=x in o;r", "truefalse"),
    ] {
        check(&format!("{setup}{code}"), expected);
    }
}

#[test]
fn a_class_in_a_block_of_a_script_belongs_to_the_block() {
    for (code, expected) in [
        ("var r;{class A{static s=1;m(){return A}}r=A.s+(new A().m()===A)}r+typeof A", "2undefined"),
        ("var r=[];for(var i=0;i<2;i++){class A{}r.push(A)}''+(r[0]!==r[1])", "true"),
        ("var r;if(1){class A{}r=typeof A}else{class A{}}r", "function"),
        ("class A{static v=1}{class A{static v=2}}A.v", "1"),
        ("var r;try{class A{static v=3}r=()=>A.v}finally{}r()", "3"),
    ] {
        check(code, expected);
    }
}

#[test]
fn classes_decide_themselves_what_their_instances_are() {
    let mut engine = JsEngine::new();
    engine.eval(r#"
        const test = Symbol[Symbol.hasInstance], call = Function.prototype.call.bind(Function.prototype.call);
        console.log(call(test, Array, []), call(test, Array, {}), call(test, 5, []), test === Function.prototype[Symbol.hasInstance]);
        class Even { static [Symbol.hasInstance](n) { return n % 2 === 0 ? 'yes' : ''; } }
        class Four extends Even {}
        class Plain {} class Below extends Plain {}
        const either = { [Symbol.hasInstance]: value => value === 1 };
        const check = () => [2 instanceof Even, 3 instanceof Even, 4 instanceof Four, new Below() instanceof Plain,
            new Plain() instanceof Below, 1 instanceof either, 2 instanceof either].join();
        let last; for (let i = 0; i < 400; i++) last = check();
        console.log(last);
        const caught = run => { try { return run(); } catch (error) { return error.message; } };
        console.log(caught(() => 1 instanceof {}));
        console.log(caught(() => 1 instanceof { get [Symbol.hasInstance]() { throw new Error('getter'); } }));
        console.log(caught(() => 1 instanceof { [Symbol.hasInstance]() { throw new Error('method'); } }));
    "#);
    assert_eq!(engine.console_output().join("|"), "true false false true|true,false,true,true,false,true,false\
|Right-hand side of instanceof is not callable|getter|method");
}

#[test]
fn the_bytes_of_a_buffer_can_move_to_another() {
    let mut engine = JsEngine::new();
    engine.eval(r#"
        const old = new Uint8Array([1, 2, 3, 4]).buffer, kept = old.detached;
        const next = old.transfer(6);
        console.log(kept, old.detached, old.byteLength, new Uint8Array(old).length, next.byteLength, new Uint8Array(next).join());
        console.log(next.transferToFixedLength(2).byteLength, next.resizable, Object.keys(ArrayBuffer.prototype).length);
        try { old.transfer(); } catch (error) { console.log(error.name); }
    "#);
    assert_eq!(engine.console_output().join("|"), "false true 0 0 6 1,2,3,4,0,0|2 false 0|TypeError");
}

#[test]
fn returning_out_of_switch_and_finally() {
    let source = r#"
        var log = [];
        function pick(v) { switch (v) { case 1: return "one"; case "a": switch (v + "b") { case "ab": return [v]; } default: return; } }
        function* list() { try { yield 1; yield 2; } finally { log.push("closed"); } }
        function first(o) { switch (o.kind) { case 0: for (var x of list()) { switch (x) { case 1: return x; } } } return "none"; }
        function K(v) { switch (v) { case 1: return; case 2: return { own: true }; } this.after = true; }
        function clean(how) {
            try { if (how == "throw") throw undefined; if (how == "return") return "r"; log.push("body"); }
            finally { log.push("f"); }
            return "end";
        }
        function over() { try { throw 1; } finally { return "over"; } }
        function nested() { try { try { throw 5; } finally { log.push("in"); } } catch (e) { return e; } finally { log.push("out"); } }
        var out;
        for (var i = 0; i < 400; i++) {
            log = []; out = [pick(1), pick("a")[0], pick(3), first({ kind: 0 }), first({}), "after" in new K(1), new K(2).own, new K(3).after,
                clean(), clean("return"), over(), nested()];
            try { clean("throw"); out.push("no"); } catch (e) { out.push("caught " + e); }
        }
        out.join() + "|" + log.join()
    "#;
    let expected = "one,a,,1,none,false,true,true,end,r,over,5,caught undefined|closed,body,f,f,in,out,f";
    assert_eq!(libjs::JsEngine::new().eval(source).to_js_string(), expected);
}

#[test]
fn equality_of_all_kinds() {
    let source = r#"
        var o = {}, a = [], f = function () {}, big = 5n;
        var kinds = [undefined, null, true, false, 0, -0, 1, NaN, "", "x", "1", "long text " + 1, "long text 1", o, {}, a, [], f, function () {}, big, 5n, 5];
        function strict(x, y) { return x === y; }
        function unlike(x, y) { if (x !== y) return 1; return 0; }
        function loose(x, y) { return x == y; }
        function held(p, q) { return p.v === q.v ? "s" : "d"; }
        function text(p) { return p.v === "x" || p.v === 1 || p.v == "1"; }
        function mixed(p, n) { var m = n * 2; return [p.v === m, m === p.v, p.v == m, m + 1].join(); }
        function cells(x) { return function (y) { return x === y; }; }
        var out;
        for (var n = 0; n < 200; n++) {
            out = [];
            for (var i = 0; i < kinds.length; i++) {
                for (var j = 0; j < kinds.length; j++) {
                    var x = kinds[i], y = kinds[j], want = Object.is(x, y) && x == x || x === 0 && y === 0 || typeof x == "bigint" && x === y;
                    if (strict(x, y) != want || unlike(x, y) == want || held({ v: x }, { v: y }) != (want ? "s" : "d") || cells(x)(y) != want) out.push(i + "/" + j);
                    if (loose(x, y) != loose(y, x)) out.push("loose " + i + "/" + j);
                }
                if (text({ v: x })) out.push("t" + i);
            }
            out.push(mixed({ v: 4 }, 2), mixed({ v: "4" }, 2), mixed({ v: {} }, 2));
        }
        out.join(" ")
    "#;
    let expected = "t2 t6 t9 t10 true,true,true,5 false,false,true,5 false,false,false,5";
    assert_eq!(libjs::JsEngine::new().eval(source).to_js_string(), expected);
}

#[test]
fn stores_at_remembered_places_respect_descriptors() {
    let source = r#"
        "use strict";
        function put(o, v) { try { o.a = v; return o.a; } catch (e) { return e.name; } }
        var log = [], seen;
        for (var i = 0; i < 400; i++) {
            var frozen = Object.freeze({ a: 1 }), sealed = Object.preventExtensions({ b: 1 });
            var setter = { set a(v) { seen = v; }, get a() { return "g"; } };
            var child = Object.create(setter), fixed = Object.create(frozen);
            var many = {}; for (var k = 0; k < 30; k++) many["k" + k] = k;
            var gone = { b: 1, a: 2 }; delete gone.b;
            log = [put({ a: 0 }, 1), put({ b: 0, a: 0 }, 2), put({}, 3), put(frozen, 4), put(sealed, 5), put(setter, 6), seen,
                put(child, 7), seen, put(fixed, 8), put(many, 9), Object.keys(many).length, put(gone, 10), Object.keys(gone).join()];
            for (k = 0; k < 28; k++) delete many["k" + k];
            log.push(many.k28, many.k3, many.a, many.toString === Object.prototype.toString);
        }
        log.join()
    "#;
    let expected = "1,2,3,TypeError,TypeError,g,6,g,7,TypeError,9,31,10,a,28,,9,true";
    assert_eq!(libjs::JsEngine::new().eval(source).to_js_string(), expected);
}

#[test]
fn letters_that_are_no_flags_of_regular_expressions_are_refused() {
    let source = "function t(f){try{return new RegExp('a',f).flags}catch(e){return e.name}}\
        ['','dgimsuy','v','yg','uv','gg','x','G','g i','l'].map(t).join()+';'+RegExp('b',undefined).flags+';'+/c/gi.flags";
    assert_eq!(libjs::JsEngine::new().eval(source).to_js_string(),
        ",dgimsuy,v,gy,SyntaxError,SyntaxError,SyntaxError,SyntaxError,SyntaxError,SyntaxError;;gi");
}

#[test]
fn a_line_must_not_end_before_an_arrow_or_after_throw() {
    let source = "function t(s){try{return typeof new Function(s)}catch(e){return e.name}}\
        ['throw\\n5','throw 5','throw (\\n5)','var f=()\\n=>3','var f=a\\n=>3','var f=async()\\n=>3',\
         'var f=()=>\\n3','var f=(a,\\nb)=>3','var f=a=>\\n{}'].map(t).join()";
    assert_eq!(libjs::JsEngine::new().eval(source).to_js_string(),
        "SyntaxError,function,function,SyntaxError,SyntaxError,SyntaxError,function,function,function");
}
