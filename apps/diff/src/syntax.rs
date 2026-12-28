//! Colours for source code: finds the language by the file name, colours a line
//! and removes comments for the comparison.

use anyos_std::{String, Vec};

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum SyntaxLang {
    None,
    C, // C/C++
    Rust,
    Python,
    Shell,
    JavaScript,
}

const SYN_KEYWORD: u32 = 0xFF569CD6; // blue

const SYN_STRING: u32 = 0xFFCE9178; // orange

const SYN_COMMENT: u32 = 0xFF6A9955; // green

const SYN_NUMBER: u32 = 0xFFB5CEA8; // light green

const SYN_TYPE: u32 = 0xFF4EC9B0; // teal

const SYN_PREPROC: u32 = 0xFFC586C0; // purple

pub(crate) fn detect_language(path: &str) -> SyntaxLang {
    let ext = path.rsplit('.').next().unwrap_or("");
    match ext {
        "c" | "h" | "cpp" | "cxx" | "cc" | "hpp" | "hxx" => SyntaxLang::C,
        "rs" => SyntaxLang::Rust,
        "py" => SyntaxLang::Python,
        "sh" | "bash" | "zsh" => SyntaxLang::Shell,
        "js" | "ts" | "jsx" | "tsx" => SyntaxLang::JavaScript,
        _ => SyntaxLang::None,
    }
}

fn is_ident_char(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

pub(crate) fn colorize_line(line: &[u8], lang: SyntaxLang) -> Vec<u32> {
    if lang == SyntaxLang::None || line.is_empty() {
        return Vec::new();
    }
    let n = line.len();
    let mut colors: Vec<u32> = Vec::new();
    colors.resize(n, 0);
    let mut i = 0;

    while i < n {
        // Line comments
        if i + 1 < n && line[i] == b'/' && line[i + 1] == b'/' {
            for j in i..n {
                colors[j] = SYN_COMMENT;
            }
            break;
        }
        // Python/Shell comments
        if line[i] == b'#' && (lang == SyntaxLang::Python || lang == SyntaxLang::Shell) {
            for j in i..n {
                colors[j] = SYN_COMMENT;
            }
            break;
        }
        // Preprocessor
        if i == 0 && line[i] == b'#' && (lang == SyntaxLang::C) {
            for j in 0..n {
                colors[j] = SYN_PREPROC;
            }
            break;
        }
        // Strings
        if line[i] == b'"' || line[i] == b'\'' {
            let quote = line[i];
            let start = i;
            i += 1;
            while i < n && line[i] != quote {
                if line[i] == b'\\' && i + 1 < n {
                    i += 1;
                }
                i += 1;
            }
            if i < n {
                i += 1;
            }
            for j in start..i {
                colors[j] = SYN_STRING;
            }
            continue;
        }
        // Numbers
        if line[i].is_ascii_digit() && (i == 0 || !is_ident_char(line[i - 1])) {
            let start = i;
            while i < n
                && (line[i].is_ascii_alphanumeric()
                    || line[i] == b'.'
                    || line[i] == b'x'
                    || line[i] == b'X')
            {
                i += 1;
            }
            for j in start..i {
                colors[j] = SYN_NUMBER;
            }
            continue;
        }
        // Identifiers / keywords
        if line[i].is_ascii_alphabetic() || line[i] == b'_' {
            let start = i;
            while i < n && is_ident_char(line[i]) {
                i += 1;
            }
            let word = &line[start..i];
            if is_keyword(word, lang) {
                for j in start..i {
                    colors[j] = SYN_KEYWORD;
                }
            } else if is_type_word(word, lang) {
                for j in start..i {
                    colors[j] = SYN_TYPE;
                }
            }
            continue;
        }
        i += 1;
    }
    colors
}

fn is_keyword(word: &[u8], lang: SyntaxLang) -> bool {
    match lang {
        SyntaxLang::C => matches!(
            word,
            b"if"
                | b"else"
                | b"for"
                | b"while"
                | b"do"
                | b"switch"
                | b"case"
                | b"break"
                | b"continue"
                | b"return"
                | b"goto"
                | b"typedef"
                | b"struct"
                | b"union"
                | b"enum"
                | b"const"
                | b"static"
                | b"extern"
                | b"inline"
                | b"sizeof"
                | b"volatile"
                | b"class"
                | b"public"
                | b"private"
                | b"protected"
                | b"virtual"
                | b"override"
                | b"template"
                | b"typename"
                | b"namespace"
                | b"using"
                | b"new"
                | b"delete"
                | b"try"
                | b"catch"
                | b"throw"
                | b"nullptr"
                | b"auto"
                | b"constexpr"
        ),
        SyntaxLang::Rust => matches!(
            word,
            b"fn"
                | b"let"
                | b"mut"
                | b"if"
                | b"else"
                | b"for"
                | b"while"
                | b"loop"
                | b"match"
                | b"return"
                | b"break"
                | b"continue"
                | b"struct"
                | b"enum"
                | b"impl"
                | b"trait"
                | b"pub"
                | b"use"
                | b"mod"
                | b"crate"
                | b"self"
                | b"super"
                | b"as"
                | b"in"
                | b"ref"
                | b"move"
                | b"where"
                | b"type"
                | b"const"
                | b"static"
                | b"unsafe"
                | b"extern"
                | b"async"
                | b"await"
                | b"dyn"
                | b"true"
                | b"false"
        ),
        SyntaxLang::Python => matches!(
            word,
            b"def"
                | b"class"
                | b"if"
                | b"elif"
                | b"else"
                | b"for"
                | b"while"
                | b"return"
                | b"import"
                | b"from"
                | b"as"
                | b"with"
                | b"try"
                | b"except"
                | b"finally"
                | b"raise"
                | b"pass"
                | b"break"
                | b"continue"
                | b"lambda"
                | b"yield"
                | b"in"
                | b"not"
                | b"and"
                | b"or"
                | b"is"
                | b"True"
                | b"False"
                | b"None"
                | b"self"
                | b"global"
                | b"nonlocal"
                | b"assert"
                | b"del"
                | b"async"
                | b"await"
        ),
        SyntaxLang::Shell => matches!(
            word,
            b"if"
                | b"then"
                | b"else"
                | b"elif"
                | b"fi"
                | b"for"
                | b"while"
                | b"do"
                | b"done"
                | b"case"
                | b"esac"
                | b"function"
                | b"return"
                | b"local"
                | b"export"
                | b"source"
                | b"in"
                | b"select"
                | b"until"
                | b"shift"
                | b"eval"
                | b"exec"
                | b"exit"
                | b"set"
                | b"unset"
                | b"readonly"
                | b"declare"
                | b"typeset"
        ),
        SyntaxLang::JavaScript => matches!(
            word,
            b"function"
                | b"var"
                | b"let"
                | b"const"
                | b"if"
                | b"else"
                | b"for"
                | b"while"
                | b"do"
                | b"switch"
                | b"case"
                | b"break"
                | b"continue"
                | b"return"
                | b"new"
                | b"delete"
                | b"typeof"
                | b"instanceof"
                | b"in"
                | b"of"
                | b"class"
                | b"extends"
                | b"import"
                | b"export"
                | b"default"
                | b"try"
                | b"catch"
                | b"finally"
                | b"throw"
                | b"async"
                | b"await"
                | b"yield"
                | b"this"
                | b"super"
                | b"true"
                | b"false"
                | b"null"
        ),
        SyntaxLang::None => false,
    }
}

fn is_type_word(word: &[u8], lang: SyntaxLang) -> bool {
    match lang {
        SyntaxLang::C => matches!(
            word,
            b"int"
                | b"char"
                | b"float"
                | b"double"
                | b"void"
                | b"long"
                | b"short"
                | b"unsigned"
                | b"signed"
                | b"bool"
                | b"size_t"
                | b"uint8_t"
                | b"uint16_t"
                | b"uint32_t"
                | b"uint64_t"
                | b"int8_t"
                | b"int16_t"
                | b"int32_t"
                | b"int64_t"
                | b"string"
                | b"vector"
                | b"map"
                | b"set"
        ),
        SyntaxLang::Rust => matches!(
            word,
            b"u8"
                | b"u16"
                | b"u32"
                | b"u64"
                | b"u128"
                | b"usize"
                | b"i8"
                | b"i16"
                | b"i32"
                | b"i64"
                | b"i128"
                | b"isize"
                | b"f32"
                | b"f64"
                | b"bool"
                | b"char"
                | b"str"
                | b"String"
                | b"Vec"
                | b"Option"
                | b"Result"
                | b"Box"
                | b"Rc"
                | b"Arc"
                | b"Self"
                | b"Some"
                | b"None"
                | b"Ok"
                | b"Err"
        ),
        SyntaxLang::Python => matches!(
            word,
            b"int"
                | b"float"
                | b"str"
                | b"bool"
                | b"list"
                | b"dict"
                | b"set"
                | b"tuple"
                | b"bytes"
                | b"type"
                | b"object"
                | b"range"
                | b"print"
                | b"len"
                | b"super"
        ),
        SyntaxLang::JavaScript => matches!(
            word,
            b"Array"
                | b"Object"
                | b"String"
                | b"Number"
                | b"Boolean"
                | b"Map"
                | b"Set"
                | b"Promise"
                | b"undefined"
                | b"NaN"
                | b"Infinity"
                | b"console"
                | b"document"
                | b"window"
        ),
        _ => false,
    }
}

pub(crate) fn strip_comments(line: &str, lang: SyntaxLang, in_block_comment: &mut bool) -> String {
    if lang == SyntaxLang::None {
        return String::from(line);
    }
    let bytes = line.as_bytes();
    let n = bytes.len();
    let mut result = Vec::new();
    let mut i = 0;

    while i < n {
        if *in_block_comment {
            // Look for */
            if i + 1 < n && bytes[i] == b'*' && bytes[i + 1] == b'/' {
                *in_block_comment = false;
                i += 2;
            } else {
                i += 1;
            }
            continue;
        }
        // Block comment start /* (C, Rust, JS)
        if i + 1 < n
            && bytes[i] == b'/'
            && bytes[i + 1] == b'*'
            && (lang == SyntaxLang::C || lang == SyntaxLang::Rust || lang == SyntaxLang::JavaScript)
        {
            *in_block_comment = true;
            i += 2;
            continue;
        }
        // Line comment //
        if i + 1 < n
            && bytes[i] == b'/'
            && bytes[i + 1] == b'/'
            && (lang == SyntaxLang::C || lang == SyntaxLang::Rust || lang == SyntaxLang::JavaScript)
        {
            break;
        }
        // Python/Shell line comment #
        if bytes[i] == b'#' && (lang == SyntaxLang::Python || lang == SyntaxLang::Shell) {
            break;
        }
        // Skip strings
        if bytes[i] == b'"' || bytes[i] == b'\'' {
            let quote = bytes[i];
            result.push(bytes[i]);
            i += 1;
            while i < n && bytes[i] != quote {
                if bytes[i] == b'\\' && i + 1 < n {
                    result.push(bytes[i]);
                    i += 1;
                }
                result.push(bytes[i]);
                i += 1;
            }
            if i < n {
                result.push(bytes[i]);
                i += 1;
            }
            continue;
        }
        result.push(bytes[i]);
        i += 1;
    }

    String::from(core::str::from_utf8(&result).unwrap_or(""))
}
