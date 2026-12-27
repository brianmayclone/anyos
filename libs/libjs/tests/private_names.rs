//! Private members of classes that build on each other.
use libjs::JsEngine;

fn eval(source: &str) -> String {
    JsEngine::new().eval(source).to_js_string().to_string()
}

#[test]
fn classes_do_not_share_private_members() {
    // As in LinkedIn's stores: both classes have a field `#e`.
    assert_eq!(eval("class A { #e = new Set; #m() { return 'A' } static #s = 1; subscribe(x) { this.#e.add(x); return this.#e.size + this.#m() + A.#s }
            static has(o) { return #e in o } }
        class B extends A { #e = 0; #m() { return 'B' } static #s = 2; count() { return ++this.#e + this.#m() + B.#s } static has(o) { return #e in o } }
        const b = new B; [b.subscribe(1), b.subscribe(2), b.count(), b.count(), A.has(b), B.has(b), B.has(new A)].join()"), "1A1,2A1,1B2,2B2,true,true,false");
}

#[test]
fn inner_classes_see_the_names_around_them() {
    assert_eq!(eval("class Outer { #a = 'outer'; #b = 'b';
        make() { const outer = this; return new class { #a = 'inner'; read() { return this.#a + outer.#b + (#a in {}) } both() { return this.#a + outer.#b } } }
        late() { return () => this.#z?.toUpperCase() } #z = 'z'; get #g() { return this.#a } set #g(v) { this.#a = v } swap() { this.#g = this.#g + '!'; return this.#a } }
        const o = new Outer; [o.make().both(), o.late()(), o.swap()].join()"), "innerb,Z,outer!");
}

#[test]
fn functions_compiled_later_know_the_class() {
    let filler = "let a = 1, b = 2, c = 3, d = 4, e = 5, f = 6, g = 7; a = a + b + c + d + e + f + g;";
    assert_eq!(eval(&format!("class A {{ #v = 'a'; get() {{ {filler} return (() => {{ {filler} return this.#v }})() }} }}
        class B extends A {{ #v = 'b'; mine() {{ {filler} return (() => {{ {filler} return this.#v }})() }} }}
        const x = new B; x.get() + x.mine()")), "ab");
}

#[test]
fn messages_and_names_show_what_was_written() {
    assert_eq!(eval("class A { #v = 1; #m() {} static read(o) { return o.#v } name() { return this.#m.name } call() { this.#v() } set() { this.#m = 1 } }
        const say = f => { try { return f() } catch (e) { return e.message } };
        [say(() => A.read({})), say(() => new A().name()), say(() => new A().call()), say(() => new A().set())].join('|')"),
        "Cannot read private member #v from an object whose class did not declare it|#m|object.#v() is not a function|Private method '#m' is not writable");
}

#[test]
fn templates_know_the_private_members_around_them() {
    // Lit writes its event handlers like this.
    assert_eq!(eval("const tag = (parts, ...values) => values.map(v => typeof v == 'function' ? v.call(c) : v).join();
        class C { #p() { return 'p' } #n = 4; static #s = 's'; get #g() { return 'g' }
            render() { return tag`<input @change=\"${this.#p}\" x=${this.#n} ${C.#s} ${this.#g} ${`${this.#n + 1}`} ${() => this.#n + 2}>` }
            has(o) { return `${#n in o}` } write() { return `${this.#n = 9}${this.#n}` } }
        const c = new C; [c.render(), c.has(c), c.has({}), c.write()].join('|')"), "p,4,s,g,5,6|true|false|99");
}

#[test]
fn templates_reach_the_parent() {
    assert_eq!(eval("const base = { name: 'b' }; const o = { __proto__: base, name: 'o', m() { return `<${super.name}>` } };
        class A { m() { return 'A' } } class B extends A { m() { return `${`${super.m()}`}B` } static s = `${super.name}`; } class D extends B { constructor() { `${super()}`; this.d = 1 } }
        [o.m(), new B().m(), B.s, new D().d].join('|')"), "<b>|AB|A|1");
}

/// The fields come with every `super()`, wherever the constructor calls it.
#[test]
fn fields_follow_each_super_call() {
    assert_eq!(eval("class P{constructor(x){this.p=x}}
        class A extends P{#r=5;f=this.p+1;constructor(t){if(t>1){super(t),this.#r=this.#r+t}else{let e=1;super(t);this.#r+=e}}g(){return this.#r+'/'+this.f}}
        class B extends P{#r=5;constructor(){const go=()=>super(3);try{go()}finally{}}g(){return this.#r+this.p}}
        class C extends P{#r=5;constructor(t){t?super(1):super(2)}g(){return this.#r+this.p}}
        class D extends P{x=1;constructor(){return super(1)}}
        class E extends P{x=y;constructor(y){let z=super(y);this.same=z===this}}
        var y='outer';
        [new A(1).g(),new A(2).g(),new B().g(),new C(1).g(),new C(0).g(),new D().x,new E('in').x,new E(1).same].join()"),
        "6/2,7/3,8,6,7,1,outer,true");
}

#[test]
fn arrays_and_expressions_have_private_fields() {
    assert_eq!(eval("class A extends Array{#r;constructor(t){super(t);this.#r=t}g(){return this.#r}h(){return Object.keys(this).length+JSON.stringify(this)}}
        class R extends RegExp{#r;constructor(t,r){t?super(t,r):super('x');this.#r=t}get source(){return this.#r}}
        [new A('q').g(),new A('q').h(),new R('a','g').source].join()
        "),
        "q,1[\"q\"],a");
}

#[test]
fn matches_say_where_their_groups_stand() {
    assert_eq!(eval("var m=/b(?<n>c)(x)?/dg.exec('abcd');
        [JSON.stringify(m.indices),m.indices.groups.n,/a/d.hasIndices,/a/g.hasIndices,new RegExp('a','gd').flags,'indices' in /a/.exec('a')].join('|')"),
        "[[1,3],[2,3],null]|2,3|true|false|dg|false");
}

#[test]
fn private_fields_are_in_no_list_of_names() {
    assert_eq!(eval("class A{#r=1;b=2} class B extends Array{#r=1;b=2}
        [new A,new B].map(o=>Object.getOwnPropertyNames(o)+'/'+Object.keys(o)+'/'+JSON.stringify(Object.assign({},o))+'/'+Reflect.ownKeys(o)).join('|')"),
        "b/b/{\"b\":2}/b|b,length/b/{\"b\":2}/b,length");
    assert_eq!(eval("class A{#r=1;static #s=1;static t=2;up(){return ++this.#r}static up(){return ++A.#s}}
        var a=new A,k=[];for(var n in a)k.push(n);
        [k.length,JSON.stringify(a),JSON.stringify({...a}),Object.isFrozen(Object.freeze(a)),a.up(),Object.keys(A),Object.getOwnPropertyNames(A),A.up(),Object.freeze(A).up()].join('|')"),
        "0|{}|{}|true|2|t|length,name,prototype,up,t|2|3");
}
