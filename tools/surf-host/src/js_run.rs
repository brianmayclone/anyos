//! Run JavaScript files in one libjs realm and report uncaught errors.
//! js-run [--steps N] FILE...   exit 0 = completed, 1 = uncaught exception
fn main() {
    let mut files = Vec::new();
    let mut steps = 0u64;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--steps" => steps = args.next().and_then(|v| v.parse().ok()).unwrap_or(0),
            _ => files.push(arg),
        }
    }
    // Match the 8 MiB stack of Surf's script worker.
    let worker = std::thread::Builder::new().stack_size(8 << 20).spawn(move || run(&files, steps));
    std::process::exit(worker.unwrap().join().unwrap_or(3));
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
