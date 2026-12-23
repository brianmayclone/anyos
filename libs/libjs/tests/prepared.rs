//! Scripts compiled ahead, on another thread, and again from what was kept.
use libjs::{prepared::Prepared, vm::builtins::run_prepared_script, JsEngine};

fn prepare(text: &str, stack: usize) -> Prepared {
    let text = text.to_string();
    std::thread::Builder::new().stack_size(stack).spawn(move || Prepared::new(&text)).unwrap().join().unwrap()
}

#[test]
fn every_page_gets_its_own_copy() {
    let mut text = String::from(r#"
        var log = []; let count = 0; const big = 12345678901234567890n;
        class Shape { static made = 0; #size; constructor(size) { this.#size = size; Shape.made++ } get size() { return this.#size } }
        function outer(name) { let calls = 0; return function inner() { calls++; count++; return `${name}:${calls}:${count}` } }
        (function () { var f = outer('ä😀'); f(); log.push(f(), String(big), new Shape(7).size, Shape.made); })();
        log.push(outer.toString().length, /a(b+)/.exec('xabb')[1]);
    "#);
    text.push_str(&"/* padding */\n".repeat(8000));
    for _ in 0..3 {
        let mut engine = JsEngine::new();
        run_prepared_script(engine.vm(), prepare(&text, 1 << 21)).unwrap();
        assert_eq!(engine.eval("log.join()").to_js_string(), "ä😀:2:2,12345678901234567890,7,1,120,bb");
    }
}

#[test]
fn large_scripts_run_by_the_engine_are_kept_too() {
    let text = format!("var n = (globalThis.n || 0) + 1; n * 2; {}", "/* padding */\n".repeat(8000));
    let mut engine = JsEngine::new();
    for round in 1..4 {
        assert_eq!(engine.eval(&text).to_number(), f64::from(round * 2));
        run_prepared_script(engine.vm(), Prepared::new(&text)).unwrap();
        run_prepared_script(engine.vm(), Prepared::new("n--")).unwrap();
    }
    engine.eval(&format!("{text} b c"));
    assert!(engine.vm().last_exception.is_some());
}

#[test]
fn errors_and_template_objects() {
    let mut engine = JsEngine::new();
    assert!(run_prepared_script(engine.vm(), prepare("var a = 1; b c", 1 << 21)).is_err());
    let text = format!("function same(s) {{ return s }} function t() {{ return same`a${{1}}b` }} var same_site = t() === t(), first = t(); {}", " ".repeat(70000));
    let mut seen = Vec::new();
    for _ in 0..2 {
        run_prepared_script(engine.vm(), prepare(&text, 1 << 21)).unwrap();
        assert!(engine.eval("same_site").to_boolean());
        seen.push(engine.eval("first"));
    }
    assert!(!seen[0].strict_eq(&seen[1]));
}

#[test]
fn deep_nesting_fits_the_stack_of_a_worker() {
    for (open, close) in [("(", ")"), ("[", "]"), ("{", "}"), ("a(", ")"), ("a?1:", ""), ("()=>", ""),
        ("(function(){return ", "})()"), ("function f(){", "}"), ("if(1){", "}"), ("({a:", "})"), ("!", ""), ("`${", "}`"),
        ("class A{b(){", "}}"), ("switch(1){case 1:", "}"), ("async()=>{await ", "}"), ("1+(", ")"), ("new a(", ")")] {
        for levels in [300, 1000, 5000] {
            let text = format!("{}1{}", open.repeat(levels), close.repeat(levels));
            let result = run_prepared_script(JsEngine::new().vm(), prepare(&text, 1 << 23));
            if levels == 5000 && open == "a(" {
                assert!(result.is_err());
            }
        }
    }
}

/// LIBJS_SCRIPTS=<files, separated by ':'>
#[test]
#[ignore]
fn cost() {
    for path in std::env::var("LIBJS_SCRIPTS").unwrap_or_default().split(':').filter(|path| !path.is_empty()) {
        let text = std::fs::read_to_string(path).unwrap();
        for round in 0..4 {
            let start = std::time::Instant::now();
            let prepared = Prepared::new(&text);
            let made = start.elapsed();
            drop(prepared);
            println!("{} bytes, round {round}: {:.1} ms, drop {:.1} ms", text.len(), made.as_secs_f64() * 1e3, (start.elapsed() - made).as_secs_f64() * 1e3);
        }
    }
}
