//! The values of variables behind the lines that name them, while a program
//! is stopped.
use alloc::string::String;
use alloc::vec::Vec;

/// Characters of one value and of all values of a line.
const VALUE: usize = 40;
const LINE: usize = 120;

/// Lines that enclose others but begin no function.
const CONTROL: [&str; 20] = [
    "if", "else", "elif", "for", "foreach", "while", "do", "switch", "match", "case", "default", "try", "catch", "except",
    "finally", "with", "loop", "using", "lock", "synchronized",
];

/// Notes for the lines from the start of the function up to `line`, where the
/// program is stopped. Lines count from 0. `comment` starts a comment.
pub fn notes(text: &str, line: usize, values: &[(&str, &str)], comment: Option<&str>) -> Vec<(u32, String)> {
    let lines: Vec<&str> = text.split('\n').collect();
    if line >= lines.len() || values.is_empty() {
        return Vec::new();
    }
    let mut seen: Vec<&str> = Vec::new();
    let mut notes = Vec::new();
    for (row, source) in lines.iter().enumerate().take(line + 1).skip(start(&lines, line)) {
        let mut note = String::new();
        let mut named: Vec<&str> = Vec::new();
        for name in names(source, comment) {
            let Some((name, value)) = values.iter().find(|v| v.0 == name) else { continue };
            // Declared here, it has no value until the line has run.
            let fresh = row == line && !seen.contains(name);
            if fresh || named.contains(name) {
                continue;
            }
            named.push(*name);
            let Some(value) = short(value) else { continue };
            let more = alloc::format!("{}{name} = {value}", if note.is_empty() { "" } else { "   " });
            if note.chars().count() + more.chars().count() > LINE {
                break;
            }
            note.push_str(&more);
        }
        seen.extend(named);
        if !note.is_empty() {
            notes.push((row as u32, note));
        }
    }
    notes
}

/// The line that begins the function around `line`.
fn start(lines: &[&str], line: usize) -> usize {
    let indent = |l: &str| l.len() - l.trim_start().len();
    let mut least = usize::MAX;
    for row in (0..=line).rev() {
        let text = lines[row].trim();
        if text.is_empty() || text.starts_with(['#', '@']) && row != line {
            continue;
        }
        let here = indent(lines[row]);
        // A bracket alone belongs to the line above it.
        let alone = text == "{" || text.starts_with('}') || text.starts_with(')');
        if here >= least || row == line && !text.ends_with(['{', ':']) {
            least = least.min(here);
            continue;
        }
        least = if alone { here + 1 } else { here };
        let word = text.trim_start_matches(['}', ' ']);
        let word = word.split(|c: char| !is_name(c)).next().unwrap_or("");
        if !alone && text.contains('(') && !CONTROL.contains(&word) && !text.ends_with(';') {
            return row;
        }
        if here == 0 && !alone {
            // No function. The line before belongs to something else.
            return line;
        }
    }
    line
}

fn is_name(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || c == '$'
}

/// The names in a line, without parts of others, texts and comments.
fn names<'a>(line: &'a str, comment: Option<&str>) -> Vec<&'a str> {
    let mut found = Vec::new();
    let mut quote = None;
    let mut escaped = false;
    let mut begin = None;
    for (at, c) in line.char_indices().chain([(line.len(), ' ')]) {
        if let Some(q) = quote {
            match c {
                _ if escaped => escaped = false,
                '\\' => escaped = true,
                _ if c == q => quote = None,
                _ => {}
            }
            continue;
        }
        if is_name(c) {
            begin = begin.or(Some(at));
            continue;
        }
        if let Some(from) = begin.take() {
            let head = &line[..from];
            let part = head.ends_with("->") || head.ends_with("::") || head.ends_with('.') && !head.ends_with("..");
            // "f(" is a call, not a variable.
            if !part && c != '(' {
                found.push(&line[from..at]);
            }
        }
        if comment.is_some_and(|mark| line[at..].starts_with(mark)) {
            break;
        }
        // A lifetime of Rust is no text.
        let lifetime = c == '\'' && line[..at].ends_with(['&', '<']);
        if matches!(c, '"' | '`' | '\'') && !lifetime {
            quote = Some(c);
        }
    }
    found
}

/// A value on one line. None if it says nothing.
fn short(value: &str) -> Option<String> {
    let mut words = String::new();
    for word in value.split_whitespace() {
        if !words.is_empty() {
            words.push(' ');
        }
        words.push_str(word);
        if words.chars().count() > VALUE {
            let cut: String = words.chars().take(VALUE).collect();
            return Some(alloc::format!("{}…", cut.trim_end()));
        }
    }
    (!matches!(words.as_str(), "" | "{...}" | "{…}" | "<optimized out>")).then_some(words)
}

#[cfg(test)]
mod tests {
    use super::*;

    const C: &str = "int other(int sum) {\n    return sum;\n}\n\nint main(int argc, char **argv)\n{\n    int sum = 0;\n    for (int i = 0; i < 3; i++) {\n        sum += i; // argc\n        printf(\"sum %d\", sum);\n    }\n    int late = sum;\n}\n";

    #[test]
    fn values_stand_behind_their_names() {
        let values = [("sum", "3"), ("i", "2"), ("argc", "1"), ("late", "32767")];
        let found = notes(C, 9, &values, Some("//"));
        let expected = [(4, "argc = 1"), (6, "sum = 3"), (7, "i = 2"), (8, "sum = 3   i = 2"), (9, "sum = 3")];
        assert_eq!(found, expected.map(|(row, text)| (row, String::from(text))));
        // Not before the line has run.
        assert_eq!(notes(C, 11, &values, Some("//")).last().unwrap(), &(11, String::from("sum = 3")));
    }

    #[test]
    fn a_function_begins_at_its_head() {
        let python = "import os\n\ndef first(a):\n    return a\n\nclass X:\n    def second(self, a):\n        if a:\n            b = a\n            return b\n";
        let lines: Vec<&str> = python.split('\n').collect();
        assert_eq!(start(&lines, 9), 6);
        assert_eq!(start(&lines, 3), 2);
        assert_eq!(start(&lines, 0), 0);
        let java = "class Main {\n    static int add(int a, int b) {\n        return a + b;\n    }\n\n    void run() {\n        int x = 1;\n        x++;\n    }\n}";
        let lines: Vec<&str> = java.split('\n').collect();
        assert_eq!(start(&lines, 7), 5);
        assert_eq!(start(&lines, 2), 1);
        let c: Vec<&str> = C.split('\n').collect();
        assert_eq!(start(&c, 9), 4);
        assert_eq!(start(&c, 1), 0);
    }

    #[test]
    fn only_names_count() {
        assert_eq!(names("a.b = c->d + f(e) + \"g\" + X::h; // i", Some("//")), ["a", "c", "e", "X"]);
        assert_eq!(names("fn f<'a>(x: &'a str) for i in 0..n", None), ["fn", "f", "a", "x", "a", "str", "for", "i", "in", "0", "n"]);
        assert_eq!(names("für = größe", None), ["für", "größe"]);
    }

    #[test]
    fn long_values_are_cut() {
        assert_eq!(short("{...}"), None);
        assert_eq!(short("a\n  b").unwrap(), "a b");
        assert_eq!(short(&"ü".repeat(50)).unwrap().chars().count(), VALUE + 1);
        assert!(notes("f(x)", 7, &[("x", "1")], None).is_empty());
    }
}
