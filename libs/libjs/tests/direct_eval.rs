//! `eval` called by its name sees the variables around the call.
#![cfg(feature = "host")]
use libjs::JsEngine;

fn check(source: &str, expected: &str) {
    let mut engine = JsEngine::new();
    let code = format!("var out=[];function t(f){{try{{out.push(f())}}catch(e){{out.push(e.name)}}}}{source};out.join('|')");
    assert_eq!(engine.eval(&code).to_js_string(), expected, "{source}");
}

#[test]
fn reads_and_writes_variables_of_functions() {
    check("t(()=>{const a=5;return eval('a+1')})", "6");
    check("t(()=>((x)=>eval('x*2'))(4))", "8");
    check("t(()=>{const o=7;return (()=>{return (()=>eval('`${o}`'))()})()})", "7");
    check("t(()=>{let a=1;eval('a=9');return a})", "9");
    check("t(()=>{const h=1;const k=2;function f(c){const g=3;return eval('c+g+h+k')}return f(4)})", "10");
    check("t(()=>{const h=1;{const h=2;return eval('h')}})", "2");
    check("t(()=>{const h=1;return eval('(()=>h+1)')()})", "2");
    check("t(()=>{var n=0;for(let i=0;i<4;i++)eval('n+=i');return n})", "6");
    check("t(()=>{const a=1;eval('a=2')})", "TypeError");
    check("t(()=>{const r=eval('b');const b=1})", "ReferenceError");
    check("t(()=>{const x=3;return eval('eval(\"x+1\")')})", "4");
    check("t(()=>{const x=3;return eval('(()=>{const y=2;return eval(\"x+y\")})()')})", "5");
}

#[test]
fn keeps_this_and_arguments() {
    check("t(function(){return (function(){return eval('this.z')}).call({z:8})})", "8");
    check("t(function(){return (function(){return eval('arguments.length')})(1,2,3)})", "3");
    check("t(()=>{const h=(s,...v)=>s.join('_')+v;const c='C';return eval('h`<${c}>`')})", "<_>C");
}

#[test]
fn declarations_go_where_they_belong() {
    check("t(()=>{var q=1;eval('var q=3');return q})", "3");
    check("t(()=>{eval('var fresh=3');return fresh})", "3");
    check("t(()=>{let a=1;eval('let a=2;a++');return a})", "1");
    check("t(()=>{const a=1;eval('class a{};const b=2');return typeof a+typeof b})", "numberundefined");
    check("t(()=>{'use strict';var q=1;eval('var q=3');return q})", "1");
    check("t(()=>{var f=1;eval('function f(){return 5}');return f()})", "5");
}

#[test]
fn other_ways_to_call_it_stay_global() {
    check("t(()=>{const h=1;return (0,eval)('typeof h')})", "undefined");
    check("t(()=>{const h=1;const e=eval;return e('typeof h')})", "undefined");
    check("t(()=>{const eval=x=>x+'!';return eval('h')})", "h!");
    check("t(()=>{const h=1;return eval?.('typeof h')})", "undefined");
    check("t(()=>eval(5));t(()=>typeof eval());t(()=>eval('if(1){7}'));t(()=>eval('('))", "5|undefined|7|SyntaxError");
    check("var g=4;t(()=>eval('g'));out.push(eval('g+1'))", "4|5");
}

#[test]
fn works_while_functions_wait_for_their_first_call() {
    let rows: String = (0..3000).map(|i| format!("function f{i}(p){{const v={i};return eval('p+v')}}")).collect();
    check(&format!("{rows};t(()=>f2(3)+f2999(1))"), "3005");
}
