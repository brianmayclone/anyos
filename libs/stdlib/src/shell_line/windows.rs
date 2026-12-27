//! Command lines for Windows programs.

use crate::{format, String};
use super::tokenize;

/// `args` of a shell, with the name of the program first, as the arguments of
/// `wxe` that start the Windows program `path`. Windows programs only know
/// double quotes and take backslashes as they are.
pub fn windows_args(path: &str, args: &str) -> String {
    let mut line = format!("wxe run -- {path}");
    for (n, word) in tokenize(args).iter().skip(1).enumerate() {
        line.push_str(if n == 0 { " -- " } else { " " });
        if !word.is_empty() && !word.contains([' ', '\t', '"']) {
            line.push_str(word);
            continue;
        }
        // Backslashes count only in front of a quote.
        let mut slashes = 0;
        line.push('"');
        for c in word.chars() {
            match c {
                '\\' => slashes += 1,
                '"' => {
                    line.extend(core::iter::repeat_n('\\', slashes + 1));
                    slashes = 0;
                }
                _ => slashes = 0,
            }
            line.push(c);
        }
        line.extend(core::iter::repeat_n('\\', slashes));
        line.push('"');
    }
    line
}

#[cfg(test)]
mod tests {
    use super::windows_args;

    #[test]
    fn arguments_arrive_in_windows_programs() {
        let line = |args| windows_args("/Users/a/My Tools/t.exe", args);
        assert_eq!(line("t.exe"), "wxe run -- /Users/a/My Tools/t.exe");
        assert_eq!(line("\"My Tools/t.exe\" -v a"), "wxe run -- /Users/a/My Tools/t.exe -- -v a");
        assert_eq!(line(r"t 'C:\a b\' 'C:\x' ''"), r#"wxe run -- /Users/a/My Tools/t.exe -- "C:\a b\\" C:\x """#);
        assert_eq!(line(r#"t 'say "hi"'"#), r#"wxe run -- /Users/a/My Tools/t.exe -- "say \"hi\"""#);
    }
}
