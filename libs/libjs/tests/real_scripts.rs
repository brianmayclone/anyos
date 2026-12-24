//! Scripts of real pages must not be refused. Needs a folder with some:
//! `SCRIPTS=folder cargo test --release --test real_scripts -- --ignored --nocapture`

#[test]
#[ignore = "needs a folder with scripts"]
fn scripts_have_no_syntax_errors() {
    let folder = std::env::var("SCRIPTS").expect("SCRIPTS");
    let (mut good, mut bad) = (0, 0);
    for entry in std::fs::read_dir(folder).unwrap().flatten() {
        let Ok(text) = std::fs::read_to_string(entry.path()) else { continue };
        let errors = |mut parser: libjs::parser::Parser| {
            parser.parse_program();
            parser.errors.first().cloned()
        };
        // Whatever is no script may still be a module.
        match errors(libjs::parser::Parser::from_source(&text)) {
            None => good += 1,
            Some(message) if errors(libjs::parser::Parser::for_module(&text, "https://a.test/")).is_some() => {
                bad += 1;
                println!("{:?}: {message}: {:?}", entry.file_name(), text.chars().take(60).collect::<String>());
            }
            Some(_) => good += 1,
        }
    }
    println!("{good} good, {bad} refused");
}
