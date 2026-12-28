//! Finds lines by patterns and works with their fields.

#![no_std]
#![no_main]

use anyos_std::{fs, String, Vec};

anyos_std::entry!(main);

// no_std doesn't have libm; provide basic implementations

mod interpreter;
mod lexer;
mod libm;
mod parser;
mod print_format;
mod program;
mod regex;
mod value;

use crate::interpreter::Interpreter;
use crate::lexer::Lexer;
use crate::parser::Parser;
use crate::program::Pattern;
use crate::program::Rule;
use crate::value::Value;

fn main() {
    let mut args_buf = [0u8; anyos_std::process::ARGS_MAX];
    let args_str = anyos_std::process::args(&mut args_buf);

    if args_str.contains("--help") {
        anyos_std::println!(
            "awk - Pattern scanning and processing\n\nUsage: awk 'PATTERN {{ACTION}}' [FILE...]"
        );
        return;
    }

    // Parse arguments: awk [-F fs] [-v var=val] 'program' [file ...]
    // or: awk [-F fs] [-v var=val] -f progfile [file ...]
    let mut fs_opt: Option<String> = None;
    let mut var_assigns: Vec<(String, String)> = Vec::new();
    let mut program_text: Option<String> = None;
    let mut files: Vec<String> = Vec::new();

    let mut parts: Vec<&str> = Vec::new();
    let mut in_quote = false;
    let mut quote_char = ' ';
    let mut start = 0;
    let bytes = args_str.as_bytes();
    let mut i = 0;
    // Custom splitting that respects quotes
    while i < bytes.len() {
        let c = bytes[i] as char;
        if in_quote {
            if c == quote_char {
                in_quote = false;
            }
            i += 1;
        } else if c == '\'' || c == '"' {
            in_quote = true;
            quote_char = c;
            i += 1;
        } else if c == ' ' || c == '\t' {
            if i > start {
                parts.push(&args_str[start..i]);
            }
            i += 1;
            start = i;
        } else {
            i += 1;
        }
    }
    if i > start {
        parts.push(&args_str[start..i]);
    }

    let mut pi = 0;
    while pi < parts.len() {
        let arg = parts[pi];
        if arg == "-F" && pi + 1 < parts.len() {
            pi += 1;
            fs_opt = Some(String::from(parts[pi]));
        } else if arg.starts_with("-F") {
            fs_opt = Some(String::from(&arg[2..]));
        } else if arg == "-v" && pi + 1 < parts.len() {
            pi += 1;
            let assign = parts[pi];
            if let Some(eq) = assign.find('=') {
                var_assigns.push((String::from(&assign[..eq]), String::from(&assign[eq + 1..])));
            }
        } else if arg.starts_with("-v") {
            let assign = &arg[2..];
            if let Some(eq) = assign.find('=') {
                var_assigns.push((String::from(&assign[..eq]), String::from(&assign[eq + 1..])));
            }
        } else if program_text.is_none() {
            // Strip surrounding quotes if present
            let mut p = arg;
            if (p.starts_with('\'') && p.ends_with('\''))
                || (p.starts_with('"') && p.ends_with('"'))
            {
                p = &p[1..p.len() - 1];
            }
            program_text = Some(String::from(p));
        } else {
            files.push(String::from(arg));
        }
        pi += 1;
    }

    let program = match program_text {
        Some(p) => p,
        None => {
            anyos_std::println!("awk: no program text");
            return;
        }
    };

    // Lex and parse
    let mut lexer = Lexer::new(&program);
    let tokens = lexer.tokenize();
    let mut parser = Parser::new(tokens);
    let rules = parser.parse_program();

    // Set up interpreter
    let mut interp = Interpreter::new();
    if let Some(ref fs) = fs_opt {
        interp.fs = fs.clone();
    }
    for (k, v) in &var_assigns {
        interp.set_var(k, Value::Str(v.clone()));
    }

    // Stream input line by line: BEGIN once, every record, END once.
    interp.run_begin(&rules);

    // A program with only BEGIN rules must not read any input.
    let needs_input = rules.iter().any(|r| !matches!(r.pattern, Pattern::Begin));
    if needs_input {
        if files.is_empty() {
            stream_records(&mut interp, &rules, 0);
        } else {
            for file in &files {
                interp.fnr = 0;
                interp.set_var("FILENAME", Value::Str(file.clone()));
                let fd = fs::open(file, 0);
                if fd == u32::MAX {
                    anyos_std::println!("awk: cannot open '{}'", file);
                    continue;
                }
                stream_records(&mut interp, &rules, fd);
                fs::close(fd);
            }
        }
    }
    interp.run_end(&rules);
}

fn stream_records(interp: &mut Interpreter, rules: &[Rule], fd: u32) {
    let mut reader = anyos_std::lines::LineReader::new(fd);
    while let Some(raw) = reader.next_line() {
        match core::str::from_utf8(raw) {
            Ok(line) => interp.process_line(rules, line),
            Err(_) => {
                let lossy = String::from_utf8_lossy(raw);
                interp.process_line(rules, &lossy);
            }
        }
    }
}
