//! `<`, `>`, `>>` and `2>`.

use super::words::unquoted;
use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;

/// Output redirect descriptor.
#[derive(Clone)]
pub struct Redirect {
    pub target: String,
    pub append: bool,
    /// `2>`: only the errors go to the file.
    pub errors: bool,
    /// `> file 2>&1`: the errors go to the file too.
    pub both: bool,
    /// `> file 2> log`: the errors go to a file of their own.
    pub other: Option<Box<Redirect>>,
    /// The open file after the first output.
    pub(crate) file: Option<alloc::rc::Rc<crate::fs::File>>,
    /// Some output could not be written.
    pub(crate) lost: Option<crate::error::Error>,
}

/// Input redirect descriptor.
#[derive(Clone)]
pub struct InputRedirect {
    pub source: String,
}

/// Split "file rest". `expand` makes the name of the file out of the word.
fn split_target<'a>(text: &'a str, expand: &dyn Fn(&str) -> String) -> (String, &'a str) {
    let plain = unquoted(text);
    let end = text
        .char_indices()
        .find(|&(i, c)| c.is_whitespace() && plain[i])
        .map_or(text.len(), |(i, _)| i);
    (expand(&text[..end]), text[end..].trim_start())
}

/// Where an output goes.
#[derive(Clone, PartialEq)]
enum Goal {
    /// Where the output goes without a redirect: the screen or the next command.
    Output,
    /// Where errors go without one: always the screen.
    Errors,
    File { target: String, append: bool },
}

/// `>`, `>>`, `2>`, `2>>`, `1>`, `1>>`, `&>`, `2>&1` or `>&2` at `at`:
/// (its length, outputs it is for, appends, copies the other output)
fn output_operator(line: &str, plain: &[bool], at: usize) -> Option<(usize, [bool; 2], bool, bool)> {
    let bytes = line.as_bytes();
    let is = |i: usize, c: u8| bytes.get(i) == Some(&c) && plain[i];
    // A digit belongs to the operator only as a word of its own.
    let starts_word = at == 0 || bytes[at - 1].is_ascii_whitespace() && plain[at - 1];
    let (mut end, outputs) = match bytes[at] {
        b'>' if plain[at] => (at + 1, [true, false]),
        b'1' if starts_word && is(at + 1, b'>') => (at + 2, [true, false]),
        b'2' if starts_word && is(at + 1, b'>') => (at + 2, [false, true]),
        b'&' if plain[at] && is(at + 1, b'>') => (at + 2, [true, true]),
        _ => return None,
    };
    let append = is(end, b'>');
    end += append as usize;
    let source = if outputs[0] { b'2' } else { b'1' };
    let copies = !append && outputs != [true, true] && is(end, b'&') && is(end + 1, source);
    end += if copies { 2 } else { 0 };
    Some((end - at, outputs, append, copies))
}

/// The outputs of a command in a pipeline that have no file.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct StageOutputs {
    /// `2>&1`: the next command reads the errors too.
    pub errors_on: bool,
    /// `>&2`: the output is shown like the errors.
    pub output_shown: bool,
}

/// Strip output redirect operators from `line` and return (clean_cmd, redirect).
///
/// They count from left to right: in `2>&1 > file` the errors still go to the
/// terminal. Relative paths are resolved against `cwd`. A line with `|` stays
/// as it is, every command of it has its own redirects.
pub(crate) fn parse_redirects(line: &str, cwd: &str, expand: &dyn Fn(&str) -> String) -> (String, Option<Redirect>) {
    if super::operators::split_pipe_segments(line).len() > 1 {
        return (String::from(line), None);
    }
    let (command, redirect, _) = parse_stage(line, cwd, expand);
    (command, redirect)
}

/// The same for one command of a pipeline.
pub(crate) fn parse_stage(line: &str, cwd: &str, expand: &dyn Fn(&str) -> String) -> (String, Option<Redirect>, StageOutputs) {
    let plain = unquoted(line);
    let mut goals = [Goal::Output, Goal::Errors];
    let mut command = String::new();
    let (mut start, mut at) = (0, 0);
    while at < line.len() {
        let Some((len, outputs, append, copies)) = output_operator(line, &plain, at) else {
            at += 1;
            continue;
        };
        let behind = &line[at + len..];
        let mut end = at + len;
        if copies {
            goals = if outputs[0] { [goals[1].clone(), goals[1].clone()] } else { [goals[0].clone(), goals[0].clone()] };
        } else {
            let name = behind.trim_start();
            let (target, rest) = split_target(name, expand);
            if target.is_empty() {
                at += len;
                continue;
            }
            end = line.len() - rest.len();
            let goal = Goal::File { target: resolve_redirect_path(&target, cwd), append };
            for (output, _) in outputs.iter().enumerate().filter(|(_, wanted)| **wanted) {
                goals[output] = goal.clone();
            }
        }
        add_part(&mut command, &line[start..at]);
        start = end;
        at = end;
    }
    let outputs = StageOutputs { errors_on: goals[1] == Goal::Output, output_shown: goals[0] == Goal::Errors };
    if start == 0 {
        return (String::from(line), None, outputs);
    }
    add_part(&mut command, &line[start..]);
    let both = goals[0] == goals[1];
    let [output, errors] = goals;
    let mut redirect = Redirect::to(output, false);
    match &mut redirect {
        Some(redirect) if both => redirect.both = true,
        Some(redirect) => redirect.other = Redirect::to(errors, true).map(Box::new),
        None => redirect = Redirect::to(errors, true),
    }
    (command, redirect, outputs)
}

fn add_part(command: &mut String, part: &str) {
    let part = part.trim();
    if !command.is_empty() && !part.is_empty() {
        command.push(' ');
    }
    command.push_str(part);
}

impl Redirect {
    fn to(goal: Goal, errors: bool) -> Option<Self> {
        match goal {
            Goal::Output | Goal::Errors => None,
            Goal::File { target, append } => {
                Some(Redirect { target, append, errors, both: false, other: None, file: None, lost: None })
            }
        }
    }
}

/// Remove one here-document from the first command of a foreground pipeline.
/// Return the command and its literal delimiter, with shell quoting removed.
/// Reject ambiguous input before opening any output files.
pub fn parse_heredoc(line: &str) -> Result<Option<(String, String)>, ()> {
    if !line.contains("<<") {
        return Ok(None);
    }
    let (plain, closed) = super::words::unquoted_and_closed(line);
    let inputs = line.match_indices('<').filter_map(|(i, _)| plain[i].then_some(i));
    let Some(at) = inputs.clone().find(|&i| line[i..].starts_with("<<")) else {
        return Ok(None);
    };
    if !closed || !inputs.eq([at, at + 1])
        || line[..at].match_indices('|').any(|(i, _)| plain[i])
        || super::operators::split_logical_operators(line).is_some()
        || super::operators::split_background(line).1
    {
        return Err(());
    }

    // Only stdin may be selected explicitly, as in "cat 0<<E".
    let before = &line[..at];
    let last = before.char_indices().rev().find(|&(i, c)| plain[i] && c.is_whitespace());
    let descriptor = last.map_or(before, |(i, c)| &before[i + c.len_utf8()..]);
    let before = if !descriptor.is_empty() && descriptor.bytes().all(|c| c.is_ascii_digit()) {
        if descriptor != "0" {
            return Err(());
        }
        &before[..before.len() - 1]
    } else {
        before
    };
    let tail = line[at + 2..].trim_start();
    let start = line.len() - tail.len();
    let end = tail.char_indices().find(|&(i, c)| {
        plain[start + i] && (c.is_whitespace() || "<>|&;".contains(c))
    }).map_or(tail.len(), |(i, _)| i);
    let words = super::words::split_marked(&tail[..end]);
    let [word] = words.as_slice() else { return Err(()) };
    let mut command = String::new();
    add_part(&mut command, before);
    add_part(&mut command, &tail[end..]);
    if super::operators::split_pipe_segments(&command).iter().any(|part| part.trim().is_empty()) {
        return Err(());
    }
    Ok(Some((command, super::words::unmark(word))))
}

/// Strip input redirect `< file` from `line`. Returns (clean_cmd, redirect).
pub(crate) fn parse_input_redirect(line: &str, cwd: &str, expand: &dyn Fn(&str) -> String) -> (String, Option<InputRedirect>) {
    let bytes = line.as_bytes();
    let plain = unquoted(line);
    for i in 0..bytes.len() {
        if bytes[i] != b'<' || !plain[i] {
            continue;
        }
        // Skip `<<` (here-doc) and `<(`
        if i + 1 < bytes.len() && (bytes[i + 1] == b'<' || bytes[i + 1] == b'(') {
            continue;
        }
        // Skip `2<` etc.
        if i > 0 && bytes[i - 1] >= b'0' && bytes[i - 1] <= b'9' {
            continue;
        }

        let cmd_part = line[..i].trim();
        let (target, rest) = split_target(line[i + 1..].trim(), expand);
        if target.is_empty() {
            continue;
        }
        let abs = resolve_redirect_path(&target, cwd);
        let clean = if rest.is_empty() {
            String::from(cmd_part)
        } else {
            format!("{} {}", cmd_part, rest)
        };
        return (clean, Some(InputRedirect { source: abs }));
    }
    (String::from(line), None)
}

fn resolve_redirect_path(target: &str, cwd: &str) -> String {
    if target.starts_with('/') {
        String::from(target)
    } else if cwd == "/" {
        format!("/{}", target)
    } else {
        format!("{}/{}", cwd, target)
    }
}

#[cfg(test)]
mod tests {
    use super::super::words::tokenize;
    use super::*;

    fn parse_redirects(line: &str, cwd: &str) -> (String, Option<Redirect>) {
        super::parse_redirects(line, cwd, &|word| tokenize(word).concat())
    }

    fn parse_input_redirect(line: &str, cwd: &str) -> (String, Option<InputRedirect>) {
        super::parse_input_redirect(line, cwd, &|word| tokenize(word).concat())
    }

    #[test]
    fn heredoc_keeps_arguments_and_output_redirections() {
        for (line, command, delimiter) in [
            ("cat > note.txt << E", "cat > note.txt", "E"),
            ("cat <<E>note.txt", "cat >note.txt", "E"),
            ("cat 0<<E|cat > note", "cat |cat > note", "E"),
            ("cat << 'End | Ω' -n | cat >> log", "cat -n | cat >> log", "End | Ω"),
            (r#"cat<<"$END" 2>&1"#, "cat 2>&1", "$END"),
            (r"cat <<E\ F &>log", "cat &>log", "E F"),
            ("cat <<''", "cat", ""),
            ("cat <<$(echo E)", "cat", "$(echo E)"),
            ("cat '<<' <<E", "cat '<<'", "E"),
        ] {
            assert_eq!(parse_heredoc(line), Ok(Some((command.into(), delimiter.into()))), "{line}");
        }
    }

    #[test]
    fn heredoc_ignores_literal_operators() {
        for line in ["cat < in", "echo '<< E'", r#"echo "<<""#, r"echo \<\<", "echo $(echo a<<b)",
                     "echo `echo a<<b`", "echo ${name:-<<}"] {
            assert_eq!(parse_heredoc(line), Ok(None), "{line}");
        }
    }

    #[test]
    fn unsupported_heredocs_do_not_run_the_partial_command() {
        for line in ["cat <<", "cat << > out", "cat <<'E", "cat <<< text", "cat <<E <<F",
                     "cat <<E < in", "cat 2<<E", "cat | cat <<E", "cat <<E && true",
                     "true; cat <<E", "cat <<E &", "cat <<E |", "<<E"] {
            assert_eq!(parse_heredoc(line), Err(()), "{line}");
        }
    }

    #[test]
    fn redirects_ignore_quoted_operators() {
        for line in ["echo \"a < b > c\"", "echo 'a < b > c'", "echo a \\< b \\> c"] {
            assert!(parse_input_redirect(line, "/").1.is_none(), "{line}");
            assert!(parse_redirects(line, "/").1.is_none(), "{line}");
        }
    }

    #[test]
    fn redirects_take_quoted_names() {
        let (line, input) = parse_input_redirect("wc \"<\" < \"my file\" -l", "/tmp");
        assert_eq!(line, "wc \"<\" -l");
        assert_eq!(input.unwrap().source, "/tmp/my file");
        let (line, output) = parse_redirects("echo \"a > b\" >> 'my file'", "/");
        let output = output.unwrap();
        assert_eq!((line.as_str(), output.target.as_str(), output.append), ("echo \"a > b\"", "/my file", true));
        assert!(!output.errors);
        let (line, output) = parse_redirects("make 2> log", "/");
        assert!(line == "make" && output.unwrap().errors);
    }

    #[test]
    fn errors_follow_the_output() {
        for (line, both) in [
            ("make -k > log 2>&1", true),
            ("make -k >> log 2>&1", true),
            ("make -k 2>&1 > log", false),
            ("make -k > log", false),
        ] {
            let (command, output) = parse_redirects(line, "/");
            let output = output.unwrap();
            assert_eq!((command.as_str(), output.target.as_str(), output.both, output.errors), ("make -k", "/log", both, false), "{line}");
        }
        for line in ["make 2>&1 > log", "make &> log"] {
            assert_eq!(parse_redirects(line, "/").1.unwrap().both, line.contains('&') && !line.contains("2>"), "{line}");
        }
        let (line, output) = parse_redirects("make 2> log >&2", "/");
        assert!(line == "make" && output.unwrap().both);
        let (line, output) = parse_redirects("echo oops >&2", "/");
        assert!(line == "echo oops" && output.is_none());
    }

    #[test]
    fn commands_of_a_pipeline_choose_what_is_passed_on() {
        for (line, file, errors_on, output_shown) in [
            ("make", false, false, false),
            ("make 2>&1", false, true, false),
            ("make 2>&1 > log", true, true, false),
            ("make > log 2>&1", true, false, false),
            ("make 2> log", true, false, false),
            ("make >&2", false, false, true),
            ("make 2> log >&2", true, false, false),
        ] {
            let (command, redirect, outputs) = parse_stage(line, "/", &|word| tokenize(word).concat());
            assert_eq!((command.as_str(), redirect.is_some()), ("make", file), "{line}");
            assert_eq!(outputs, StageOutputs { errors_on, output_shown }, "{line}");
        }
    }

    #[test]
    fn both_outputs_have_a_file() {
        for line in ["make -k > out 2>> log", "make 2>> log -k > out", "make 2>>log >out -k"] {
            let (command, output) = parse_redirects(line, "/tmp");
            let output = output.unwrap();
            assert_eq!((command.as_str(), output.target.as_str(), output.append, output.both), ("make -k", "/tmp/out", false, false), "{line}");
            let errors = output.other.unwrap();
            assert!(errors.errors && errors.append && errors.target == "/tmp/log", "{line}");
        }
    }

    #[test]
    fn digits_in_words_are_no_descriptors() {
        let (line, output) = parse_redirects("echo a2> file", "/");
        assert!(line == "echo a2" && !output.unwrap().errors);
        let (line, output) = parse_redirects("echo 2 > file", "/");
        assert!(line == "echo 2" && !output.unwrap().errors);
    }

    #[test]
    fn a_pipeline_keeps_its_redirects() {
        let line = "make 2> log | sort > out";
        let (kept, output) = parse_redirects(line, "/");
        assert!(kept == line && output.is_none());
    }
}
