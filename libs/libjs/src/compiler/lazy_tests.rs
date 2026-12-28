//! Functions compiled on their first call must equal those compiled at once.
use super::*;

fn compile(source: &str, eager: bool) -> Rc<Chunk> {
    let mut parser = crate::parser::Parser::from_source(source);
    let program = parser.parse_program();
    let mut compiler = Compiler::new();
    compiler.eager = eager;
    Rc::new(compiler.compile(&program))
}

fn functions(chunk: &Chunk) -> Vec<Rc<Chunk>> {
    let functions = chunk.constants.iter().filter_map(|constant| match constant {
        Constant::Function(function) => Some(function.clone()),
        _ => None,
    });
    functions.collect()
}

/// Compare two functions and all inside them. Returns how many waited.
fn compare(now: &Chunk, later: &Rc<Chunk>, path: &str) -> usize {
    let ready = later.ready(&mut Default::default());
    let text: std::string::String = now.source.text().unwrap_or("").chars().take(160).collect();
    let at = format!("{path}/{:?}: {text}", now.name);
    for name in &now.upvalue_names {
        assert!(ready.upvalue_names.contains(name), "{name} is lost in {at}");
    }
    assert_eq!(later.upvalue_names, ready.upvalue_names, "{at}");
    let kinds = |chunk: &Chunk| chunk.code.iter().filter(|op| !matches!(op, Op::ResetLocal(_)))
        .map(core::mem::discriminant).collect::<Vec<_>>();
    assert!(kinds(now) == kinds(&ready), "different code in {at}");
    assert_eq!((now.strict, now.param_count, now.local_count), (ready.strict, ready.param_count, ready.local_count), "{at}");
    let (inner_now, inner_later) = (functions(now), functions(&ready));
    assert_eq!(inner_now.len(), inner_later.len(), "{at}");
    let inner = inner_now.iter().zip(&inner_later).map(|(a, b)| compare(a, b, path));
    inner.sum::<usize>() + later.pending.is_some() as usize
}

#[test]
fn waiting_functions_equal_those_compiled_at_once() {
    let source = r#"
        "use strict";
        let top = 1; const outer = (a, {b, c: [d = top]}, ...rest) => {
            let late = 1; { let late = 2; var hoisted = () => { return late + top + a + b + d + rest.length + typeof missing; }; }
            class Base { get x() { return late + 1 + 2 + 3 + 4 + 5 + 6 + 7 + 8 + 9 + 10 + 11 + 12 + 13 + 14 + 15; } }
            class More extends Base {
                get x() { return super.x + late + 1 + 2 + 3 + 4 + 5 + 6 + 7 + 8 + 9 + 10 + 11 + 12 + 13 + 14; }
                static make(v = late) { return () => { return [super.name, new More(v), a, b, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10]; }; }
                set y(v) { this.z = [v, `${late + v} ${(() => a + v)()}`, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13]; }
            }
            async function* gen(n) { for (const i of rest) { yield await (n + i + late); } try { late++; } catch (late) { a(late); } }
            const o = { late, async m() { ({ a, b: rest[0] } = o); return [a, late, hoisted, gen, 1, 2, 3, 4, 5, 6, 7]; } };
            return function self(n) { "use strict"; return n ? self(n - 1) : arguments.length + late + [o, More, gen].length; };
        };
        function sloppy(p) { { function inner() { return p + top; } } return [inner, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11]; }
    "#;
    for source in [source.into(), source.replace("\"use strict\";", "")] {
        assert!(compare(&compile(&source, true), &compile(&source, false), "") > 6);
    }
}

/// LIBJS_SCRIPTS=<files, separated by ':'>
#[test]
#[ignore]
fn waiting_functions_of_real_scripts() {
    for path in std::env::var("LIBJS_SCRIPTS").unwrap_or_default().split(':').filter(|path| !path.is_empty()) {
        let Ok(source) = std::fs::read_to_string(path) else { continue };
        let waited = compare(&compile(&source, true), &compile(&source, false), path);
        std::println!("{path}: {waited} functions equal");
    }
}
