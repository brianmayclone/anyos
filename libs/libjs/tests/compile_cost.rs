//! Cost of getting a script ready, by phase. LIBJS_SCRIPTS=<files, separated
//! by ':'> cargo +stable test --release --test compile_cost -- --ignored --nocapture
use std::time::Instant;

#[test]
#[ignore]
fn compile_cost() {
    for path in std::env::var("LIBJS_SCRIPTS").unwrap_or_default().split(':').filter(|p| !p.is_empty()) {
        let Ok(source) = std::fs::read_to_string(path) else { continue };
        let mut best = [f64::MAX; 4];
        for _ in 0..5 {
            let start = Instant::now();
            let tokens = libjs::lexer::Lexer::tokenize(&source);
            let lexed = start.elapsed();
            let count = tokens.len();
            drop(tokens);
            let start = Instant::now();
            let mut parser = libjs::parser::Parser::from_source(&source);
            let program = parser.parse_program();
            let parsed = start.elapsed();
            let start = Instant::now();
            let chunk = libjs::compiler::Compiler::new().compile(&program);
            let compiled = start.elapsed();
            let start = Instant::now();
            drop((parser, program, chunk));
            let dropped = start.elapsed();
            for (best, now) in best.iter_mut().zip([lexed, parsed - lexed.min(parsed), compiled, dropped]) {
                *best = best.min(now.as_secs_f64() * 1000.0);
            }
            std::hint::black_box(count);
        }
        let [lex, parse, compile, drop] = best;
        println!("{:>9} bytes: lex {lex:.0} parse {parse:.0} compile {compile:.0} drop {drop:.0} ms", source.len());
    }
}
