//! Run JavaScript files in one libjs realm and report uncaught errors.
//! js-run [--steps N] FILE...   exit 0 = completed, 1 = uncaught exception
//! js-run --compile FILE...     only compile, print the best of five times
fn main() {
    let mut files = Vec::new();
    let mut steps = 0u64;
    let mut compile = false;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--steps" => steps = args.next().and_then(|v| v.parse().ok()).unwrap_or(0),
            "--compile" => compile = true,
            _ => files.push(arg),
        }
    }
    // Match the 8 MiB stack of Surf's script worker.
    let worker = std::thread::Builder::new().stack_size(8 << 20).spawn(move || if compile { time_compile(&files) } else { run(&files, steps) });
    std::process::exit(worker.unwrap().join().unwrap_or(3));
}

fn time_compile(files: &[String]) -> i32 {
    let engine = libjs::JsEngine::new();
    for file in files {
        let source = std::fs::read_to_string(file).expect("read script");
        let best = (0..5).map(|_| {
            let start = std::time::Instant::now();
            let chunk = engine.compile(&source);
            let time = start.elapsed();
            drop(chunk);
            (time, start.elapsed())
        }).min().unwrap();
        let start = std::time::Instant::now();
        let tokens = libjs::lexer::Lexer::tokenize(&source);
        let lexed = start.elapsed();
        let count = tokens.len();
        drop(tokens);
        let start = std::time::Instant::now();
        let mut parser = libjs::parser::Parser::from_source(&source);
        let ready = start.elapsed();
        let program = parser.parse_program();
        println!("{file}: {count} tokens, lex {} ms, parser setup {} ms, parsed after {} ms",
            lexed.as_millis(), ready.as_millis(), start.elapsed().as_millis());
        drop(program);
        fn largest(chunk: &libjs::bytecode::Chunk) -> usize {
            chunk.constants.iter().map(|c| match c {
                libjs::bytecode::Constant::Function(inner) => largest(inner),
                _ => 0,
            }).max().unwrap_or(0).max(chunk.constants.len())
        }
        println!("{file}: largest constant pool {}", largest(&engine.compile(&source)));
        println!("{file}: compile {} ms, with release {} ms, {} bytes",
            best.0.as_millis(), best.1.as_millis(), source.len());
    }
    0
}

fn run(files: &[String], steps: u64) -> i32 {
    let mut engine = libjs::JsEngine::new();
    if steps != 0 {
        engine.set_step_limit(steps);
    }
    let mut code = 0;
    for file in files {
        let source = std::fs::read_to_string(file).expect("read script");
        engine.run_named(&source, Some(file));
        if let Some(error) = engine.last_exception() {
            let name = error.get_property("name").to_js_string();
            let message = error.get_property("message").to_js_string();
            println!("uncaught {name}: {message} [{file}]");
            code = 1;
            break;
        }
    }
    engine.vm().drain_microtasks();
    for line in engine.console_output() {
        println!("{line}");
    }
    code
}
