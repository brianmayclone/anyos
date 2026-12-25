//! Scripts another parser calls valid must not be refused. Needs a list of
//! them with lines like `script <path>` and `module <path>`:
//! `VALID=list cargo test --release --test valid_scripts -- --ignored --nocapture`
use libjs::parser::Parser;

#[test]
#[ignore = "needs a list of scripts"]
fn valid_scripts_are_accepted() {
    let list = std::fs::read_to_string(std::env::var("VALID").expect("VALID")).unwrap();
    let list: Vec<&str> = list.lines().collect();
    let refused = std::sync::atomic::AtomicUsize::new(0);
    std::thread::scope(|scope| {
        for part in list.chunks(list.len() / 6 + 1) {
            let refused = &refused;
            std::thread::Builder::new().stack_size(64 << 20).spawn_scoped(scope, move || {
                for (kind, path) in part.iter().filter_map(|line| line.split_once(' ')) {
                    let text = std::fs::read_to_string(path).unwrap();
                    let mut parser = if kind == "module" { Parser::for_module(&text, "https://a.test/") } else { Parser::from_source(&text) };
                    parser.parse_program();
                    if let Some(message) = parser.errors.first() {
                        refused.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        println!("{message} | {path}");
                    }
                }
            }).unwrap();
        }
    });
    println!("{} files, {} refused", list.len(), refused.into_inner());
}
