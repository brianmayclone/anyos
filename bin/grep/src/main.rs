#![no_std]
#![no_main]

anyos_std::entry!(main);

mod pattern;
use pattern::{Options, Pattern, Syntax};

const HELP: &str = "grep - Search text for pattern matches

Usage: grep [OPTIONS] PATTERN [FILE...]

Options:
  -E             Extended patterns: a|b, a+, a?, (ab){2}
  -F             The pattern is plain text
  -e PATTERN     The pattern, also when it begins with -
  -i             Case-insensitive matching
  -v             Invert match (show non-matching lines)
  -n             Show line numbers
  -c             Show match count only
  -l             Show filenames only
  -q             Show nothing, only the exit code
  -s             No message about files that cannot be read
  -w             Match whole words only
  -x             Match whole lines only
  -h, -H         Without or with the name of the file

Exit code: 0 found, 1 not found, 2 error";

struct Output {
    invert: bool,
    show_num: bool,
    count_only: bool,
    /// One match is enough
    first_only: bool,
}

/// Whether a line of the file was found
fn grep_stream(fd: u32, pattern: &Pattern, how: &Output, prefix: &str) -> bool {
    // Streams line by line: works on inputs of any size without loading
    // them into memory.
    let mut reader = anyos_std::lines::LineReader::new(fd);
    let mut out = anyos_std::lines::OutBuf::new(1);
    let mut match_count: u64 = 0;
    let mut line_no: u64 = 0;
    let mut tmp = anyos_std::String::new();

    while let Some(line) = reader.next_line() {
        line_no += 1;
        if pattern.matches(line) == how.invert {
            continue;
        }
        if how.first_only {
            return true;
        }
        match_count += 1;
        if how.count_only {
            continue;
        }
        tmp.clear();
        if !prefix.is_empty() {
            tmp.push_str(prefix);
            tmp.push(':');
        }
        if how.show_num {
            tmp.push_str(&anyos_std::format!("{}:", line_no));
        }
        out.write(tmp.as_bytes());
        out.write_line(line);
    }

    if how.count_only {
        out.flush();
        if !prefix.is_empty() {
            anyos_std::println!("{}:{}", prefix, match_count);
        } else {
            anyos_std::println!("{}", match_count);
        }
    }
    match_count > 0
}

fn main() -> u32 {
    let mut args_buf = [0u8; anyos_std::process::ARGS_MAX];
    let raw = anyos_std::process::args(&mut args_buf);
    if raw.split_whitespace().any(|word| word == "--help") {
        anyos_std::println!("{}", HELP);
        return 0;
    }
    let args = anyos_std::args::parse(raw, b"e");
    if let Some(option) = (b'!'..=b'~').find(|&o| args.has(o) && !b"EFGivnclqswxhH".contains(&o)) {
        anyos_std::eprintln!("grep: unknown option '-{}'", option as char);
        return 2;
    }

    let mut files = &args.positional[..args.pos_count];
    let text = match (args.opt(b'e'), files.split_first()) {
        (Some(text), _) => text,
        (None, Some((text, rest))) => {
            files = rest;
            *text
        }
        _ => {
            anyos_std::eprintln!("Usage: grep [-EFivnclqswxhH] PATTERN [FILE...]");
            return 2;
        }
    };
    let syntax = match (args.has(b'F'), args.has(b'E')) {
        (true, _) => Syntax::Fixed,
        (_, true) => Syntax::Extended,
        _ => Syntax::Basic,
    };
    let options = Options { ignore_case: args.has(b'i'), whole_word: args.has(b'w'), whole_line: args.has(b'x') };
    let pattern = match Pattern::new(text, syntax, options) {
        Ok(pattern) => pattern,
        Err(message) => {
            anyos_std::eprintln!("grep: {}", message);
            return 2;
        }
    };
    let (quiet, list_only) = (args.has(b'q'), args.has(b'l'));
    let how = Output {
        invert: args.has(b'v'),
        show_num: args.has(b'n'),
        count_only: args.has(b'c'),
        first_only: quiet || list_only,
    };

    let (mut found, mut failed) = (false, false);
    if files.is_empty() {
        found = grep_stream(0, &pattern, &how, "");
        if found && list_only && !quiet {
            anyos_std::println!("(standard input)");
        }
    }
    let named = !args.has(b'h') && (files.len() > 1 || args.has(b'H'));
    for path in files {
        let fd = anyos_std::fs::open(path, 0);
        if fd == u32::MAX {
            failed = true;
            if !args.has(b's') {
                anyos_std::eprintln!("grep: {}: No such file or directory", path);
            }
            continue;
        }
        let hit = grep_stream(fd, &pattern, &how, if named { path } else { "" });
        anyos_std::fs::close(fd);
        found |= hit;
        if hit && quiet {
            return 0;
        }
        if hit && list_only {
            anyos_std::println!("{}", path);
        }
    }
    match (failed, found) {
        (true, _) => 2,
        (_, found) => !found as u32,
    }
}
