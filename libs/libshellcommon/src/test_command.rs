//! `test EXPRESSION` and `[ EXPRESSION ]`.
use anyos_std::{condition, fs, String, Vec};

/// 0 true, 1 false, 2 for a wrong expression. None if it is another command.
pub fn run(command: &str, cwd: &str, error: &mut dyn FnMut(&str)) -> Option<u32> {
    let bracket = command.starts_with("[ ");
    if !bracket && command != "test" && !command.starts_with("test ") {
        return None;
    }
    let words = condition::split(command, &anyos_std::shell::expand_vars);
    let mut words: Vec<&str> = words[1..].iter().map(String::as_str).collect();
    if bracket && words.pop() != Some("]") {
        error("[: missing ]");
        return Some(2);
    }
    let stat = |path: &str| {
        let mut info = [0u32; 7];
        let path = crate::resolve_script_path(path, cwd);
        (fs::stat(&path, &mut info) == 0).then_some(info)
    };
    match condition::holds(&words, &stat) {
        Some(result) => Some(!result as u32),
        None => {
            error("test: wrong expression");
            Some(2)
        }
    }
}
