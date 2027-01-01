//! Scripts as people write them. Commands only say that they would run.
use crate::script::*;
use anyos_std::{format, shell, String, Vec};

#[derive(Default)]
struct Log(Vec<String>);

impl ScriptExecutor for Log {
    fn run_command(&mut self, command: &str) -> ScriptExecResult {
        self.0.push(shell::expand_vars(command));
        ScriptExecResult { status: 0, control: ScriptControl::None }
    }
    fn set_var(&mut self, name: &str, value: &str) {
        anyos_std::env::set(name, value);
    }
    fn expand_words(&mut self, words: &str) -> Vec<String> {
        shell::expand_args(words, "/")
    }
    fn error(&mut self, message: &str) {
        self.0.push(format!("error: {}", message));
    }
}

/// Scripts share the variables of the program, tests run at the same time.
static ONE_AT_A_TIME: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn run(script: &str) -> Vec<String> {
    let _alone = ONE_AT_A_TIME.lock().unwrap_or_else(|failed| failed.into_inner());
    let mut log = Log::default();
    let program = parse_shell_program(&parse_shell_script(script)).unwrap_or_else(|error| panic!("{}", error.message()));
    run_shell_program(&program, &mut log);
    log.0
}

#[test]
fn functions_fit_on_one_line() {
    for script in [
        "f() { say inside; }\nf\nsay after",
        "f() { say inside; }; f; say after",
        "f(){ say inside; }\nf\nsay after",
        "function f { say inside; }\nf\nsay after",
        "f() {\n say inside\n}\nf\nsay after",
        "f()\n{\n say inside\n}\nf\nsay after",
        "f() { if true; then say inside; fi; }\nf\nsay after",
        "{ say inside; }\nsay after",
    ] {
        let said = run(script);
        let said: Vec<&str> = said.iter().map(String::as_str).filter(|line| *line != "true").collect();
        assert_eq!(said, ["say inside", "say after"], "{script}");
    }
    assert_eq!(run("echo '{ a; }' \"f() { b\""), ["echo '{ a; }' \"f() { b\""]);
}

#[test]
fn quotes_in_patterns_stand_for_themselves() {
    for (pattern, text, fits) in [
        ("'a b'*", "a b c", true), ("\"a b\"*", "a b c", true), ("a' 'b*", "a b c", true), ("*\"b c\"", "a b c", true),
        ("'a b'*", "a c", false), ("'*'", "abc", false), ("'*'", "*", true), ("a'?'c", "abc", false), ("a'?'c", "a?c", true),
        ("\"[a]\"*", "a", false), ("\"[a]\"*", "[a]x", true), ("'a'*'c'", "a b c", true), ("\\*", "*", true), ("\\*", "\\", false),
        ("*.txt", "a.txt", true), ("[a-c]?", "bx", true), ("\"it's\"*", "it's fine", true), ("\"a\\\"b\"", "a\"b", true),
    ] {
        assert_eq!(shell_pattern_match(text, pattern), fits, "{pattern} {text}");
    }
    let script = |word: &str| run(&format!("case \"{word}\" in\n 'a b'*) say one ;;\n x|\"y z\") say two ;;\n *) say rest ;;\nesac"));
    assert_eq!((script("a b c"), script("y z"), script("a")), (vec!["say one".into()], vec!["say two".into()], vec!["say rest".into()]));
}

#[test]
fn case_fits_on_one_line() {
    for (word, said) in [("my file 1", "say one"), ("b in c", "say two"), ("x", "say rest")] {
        let line = format!("case \"{word}\" in 'my file'*) say one;; \"b in c\") say two ;; *) say rest;; esac; say after");
        assert_eq!(run(&line), [said, "say after"], "{line}");
        assert_eq!(run(&format!("if true; then {line}; fi"))[1..], [said, "say after"], "{line}");
    }
    assert_eq!(run("case x in\n(x) say x;;\nesac"), ["say x"]);
    assert_eq!(run("f() { case $1 in a) say a;; *) say other;; esac; }\nf a\nf b"), ["say a", "say other"]);
}

#[test]
fn quotes_keep_the_result_a_variable() {
    let words = |line| shell::expand_args(line, "/").join("|");
    assert_eq!(words(r#""code $?" $? '$?' "\$?""#), "code 0|0|$?|$?");
    assert_eq!(words(r#""why?" "a*" "$x?""#), "why?|a*|?");
}

#[test]
fn the_end_of_a_line_says_whether_it_runs_in_the_background() {
    assert_eq!(shell::split_background("sleep 5 &"), ("sleep 5", true));
    assert_eq!(shell::split_background("sleep 5&"), ("sleep 5", true));
    assert_eq!(shell::split_background("echo a \\&"), ("echo a \\&", false));
    assert_eq!(shell::split_background("&"), ("&", false));
}

#[test]
fn a_pipeline_expands_its_words_later() {
    assert_eq!(shell::expand_line("echo '$HOME' \"a b\"", "/"), ["echo", "$HOME", "a b"]);
    assert_eq!(shell::expand_line("echo $(date) | cat", "/").join(" "), "echo $(date) | cat");
}

#[test]
fn line_ends_are_completed_once() {
    let all = b"one\ntwo\r\n\n\x0b\x0c\rthree \xc3\xa4\n";
    let complete = b"one\r\ntwo\r\n\r\n\x0b\x0c\rthree \xc3\xa4\r\n";
    for at in 0..=all.len() {
        let mut last = 0;
        let mut out = crate::complete_line_ends(&all[..at], &mut last);
        out.extend(crate::complete_line_ends(&all[at..], &mut last));
        assert_eq!(out, complete, "{at}");
    }
}

#[test]
fn a_part_of_a_variable_can_be_removed() {
    let _alone = ONE_AT_A_TIME.lock().unwrap_or_else(|failed| failed.into_inner());
    anyos_std::env::set("cut_path", "/a b/file.tar.gz");
    anyos_std::env::set("cut_end", ".gz");
    for (words, result) in [
        ("\"${cut_path%.*}\"", "/a b/file.tar"), ("\"${cut_path%%.*}\"", "/a b/file"),
        ("\"${cut_path#*/}\"", "a b/file.tar.gz"), ("\"${cut_path##*/}\"", "file.tar.gz"),
        ("${cut_path##*/}", "file.tar.gz"), ("\"${cut_path%$cut_end}\"", "/a b/file.tar"),
        ("\"${cut_path%.zip}\"", "/a b/file.tar.gz"), ("${cut_path##*/}.new", "file.tar.gz.new"),
        ("${cut_none%x}-", "-"), ("${cut_none:-a%b}", "a%b"), ("${#cut_end}", "3"),
    ] {
        assert_eq!(shell::expand_args(words, "/"), [result], "{words}");
    }
}

#[test]
fn typed_blocks_go_to_sh_as_one_command() {
    let typed = |line: &str| -> Vec<String> {
        crate::keep_blocks_whole(shell::split_logical_operators(line).unwrap()).into_iter().map(|part| part.1).collect()
    };
    assert_eq!(typed("for f in a b; do echo $f; done"), ["sh -c 'for f in a b;do echo $f;done'"]);
    assert_eq!(typed("cd /tmp && if true; then echo 'a b'; fi"),
               ["cd /tmp", "sh -c 'if true;then echo '\"'\"'a b'\"'\"';fi'"]);
    assert_eq!(typed("if true; then job & echo done; fi"), ["sh -c 'if true;then job & echo done;fi'"]);
    assert_eq!(typed("echo for; echo if"), ["echo for", "echo if"]);
    // The words that sh gets are the line again, and it runs.
    for (line, output) in [
        ("for f in a b; do echo $f && echo -; done; echo end", &["echo a&&echo -", "echo b&&echo -", "echo end"][..]),
        ("case x in x) echo 'one two';; *) echo no;; esac", &["echo 'one two'"][..]),
    ] {
        let words = shell::expand_args(&typed(line)[0], "/");
        assert_eq!(words[..2], ["sh", "-c"]);
        assert_eq!(run(&words[2]), output, "{line}");
    }
}

#[test]
fn background_separators_keep_the_job_marker_on_the_left() {
    use shell::LogicalOp::{And, None as First, Or, Semicolon};
    let split = |line| shell::split_logical_operators(line).unwrap_or_default();
    assert_eq!(split("a & b"), [(First, "a &".into()), (Semicolon, "b".into())]);
    assert_eq!(split("a&b&"), [(First, "a&".into()), (Semicolon, "b&".into())]);
    assert_eq!(split("echo ${missing:-a&b} & c"), [(First, "echo ${missing:-a&b} &".into()), (Semicolon, "c".into())]);
    assert_eq!(split("a>out& b &"), [(First, "a>out&".into()), (Semicolon, "b &".into())]);
    assert_eq!(split("a 2>&1 & b &>log"), [(First, "a 2>&1 &".into()), (Semicolon, "b &>log".into())]);
    assert_eq!(split("a && b & c || d; e & f"), [
        (First, "a".into()), (And, "b &".into()), (Semicolon, "c".into()),
        (Or, "d".into()), (Semicolon, "e &".into()), (Semicolon, "f".into()),
    ]);
    for line in ["job &  ", "job&", "a 2>&1", "a >&2", "a &>log", "a &>>log",
                 r#"a '&' "x&y" \& $(x & y) `x & y`"#] {
        assert!(split(line).is_empty(), "{line}");
    }
    assert_eq!(shell::split_background(r"job \\&"), (r"job \\", true));
    assert_eq!(shell::split_background("echo 'a&"), ("echo 'a&", false));
    assert_eq!(shell::split_background("a &&"), ("a &&", false));
}
