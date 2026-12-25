//! Functions that machine code creates, and functions that name themselves.
use libjs::JsEngine;

fn steady(body: &str) -> String {
    let code = format!(
        "function round(turn) {{ {body} }} const seen = new Set(); for (let i = 0; i < 700; i++) seen.add(round.call({{ me: 'me' }}, 3)); [...seen].join(' / ')"
    );
    JsEngine::new().eval(&code).to_js_string()
}

#[test]
fn variables_are_shared_and_every_round_of_a_loop_has_its_own() {
    assert_eq!(steady(r#"
        let count = 0, list = [], old = [];
        const up = () => ++count, down = function () { return --count };
        for (let i = 0; i < turn; i++) { list.push(() => i++); const twice = i * 2; old.push(() => twice + count) }
        for (var j = 0; j < turn; j++) list.push(() => j);
        up(); up(); down(); count += 10;
        return [count, list.map((f) => f()), list.map((f) => f()), old.map((f) => f()), up() + down()].join();
    "#), "11,0,1,2,3,3,3,1,2,3,3,3,3,11,13,15,23");
}

#[test]
fn receivers_names_and_kinds() {
    assert_eq!(steady(r#"
        const arrow = () => this.me, own = function () { return this === undefined || this === globalThis };
        const deep = () => () => () => this.me + turn + arguments.length;
        const make = function* () { yield this.me }, later = async () => 1;
        const fact = function self(n) { return n < 2 ? 1 : n * self(n - 1) };
        const built = new (function Made(x) { this.x = x; this.again = () => new Made(this.x + 1) })(4);
        let early; try { (() => late)() } catch (e) { early = e.name } let late = 1;
        return [arrow(), own(), deep()()(), arrow.name, fact.name, fact(5), built.again().x, early,
            (() => late)(), Object.prototype.toString.call(later), [...make.call(this)], 'prototype' in arrow,
            (function (a, b) { }).length, built.constructor.name].join();
    "#), "me,true,me31,arrow,self,120,5,ReferenceError,1,[object AsyncFunction],me,false,2,Made");
}

#[test]
fn values_beside_a_new_function_stay() {
    assert_eq!(steady(r#"
        const text = 'a' + turn;
        const object = { text, f: () => text + 1, list: [text, () => text + 2, { g() { return text + 3 } }], n: turn * 1.5 };
        return [object.text, object.f(), object.list[0], object.list[1](), object.list[2].g(), object.n,
            [3, 1, 2].sort((a, b) => a - b), turn + (() => turn * 2)() + turn / 2].join();
    "#), "a3,a31,a3,a32,a33,4.5,1,2,3,10.5");
}
