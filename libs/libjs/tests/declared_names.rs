//! Which names a declaration accepts.

fn outcome(source: &str) -> String {
    let mut engine = libjs::JsEngine::new();
    let source = format!("try {{ String((0, eval)({source:?})) }} catch (e) {{ e.name }}");
    engine.eval(&source).to_js_string()
}

#[test]
fn a_declaration_needs_a_name() {
    for source in ["var = 1", "const = 2", "var 5", "var 'a' = 1", "let [1] = []", "(function (1) {})"] {
        assert_eq!(outcome(source), "SyntaxError", "{source}");
    }
}

#[test]
fn words_with_a_meaning_elsewhere_are_names() {
    for word in ["let", "static", "async", "of", "get", "set", "from", "as", "target", "type"] {
        assert_eq!(outcome(&format!("(function () {{ var {word} = 4; return {word} + 1 }})()")), "5", "{word}");
        assert_eq!(outcome(&format!("(function ({word}) {{ return {word} + 1 }})(4)")), "5", "{word}");
    }
    assert_eq!(outcome("(function (window, undefined) { var x; return x === undefined })(1)"), "true");
    assert_eq!(outcome("(function () { var undefined; return undefined })()"), "undefined");
}
