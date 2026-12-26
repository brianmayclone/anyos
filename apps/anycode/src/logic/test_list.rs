//! The tests of a project: found in its sources, followed in the output of the
//! programs that run them. Nothing here touches the window or the system.
use alloc::{format, string::String, vec::Vec};

use super::test_values::{self, Values};
use crate::util::path;

/// More would make the list useless and the window slow.
const MOST: usize = 5000;
const LONGEST_MESSAGE: usize = 16 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum State {
    /// Not run since the project was opened.
    New,
    Skipped,
    Passed,
    Failed,
    Waiting,
    Running,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    /// A test program of Cargo.
    Cargo {
        package: String,
        /// Relative to the package, as Cargo prints it. Empty for doc tests.
        source: String,
        /// The argument that builds only this program.
        choice: String,
    },
    CTest,
    /// The program that tests a driver, in a virtual machine.
    Driver,
    /// A package of a Go module.
    Go {
        /// How others import it.
        package: String,
        /// Below the root of the module.
        folder: String,
    },
    /// A class of a Java project.
    Java {
        /// The folder of its module below the root.
        module: String,
        /// With its packages.
        class: String,
    },
    /// The number of a test controller of an extension.
    Extension(u32),
}

#[derive(Clone, Debug)]
pub struct Case {
    /// Modules or suites, then the name.
    pub path: Vec<String>,
    /// The number that CTest or the extension host uses.
    pub id: u32,
    pub file: String,
    /// Counted from 1, or 0 if unknown.
    pub line: u32,
    pub ignored: bool,
    /// Other tests stand below it, as extensions list them.
    pub holds: bool,
    /// CTest starts this.
    pub command: Vec<String>,
    pub state: State,
    pub millis: Option<u32>,
    pub message: String,
    /// What it compared, if the runner tells that on its own.
    pub values: Option<Values>,
    /// Where a check failed.
    pub failed_at: Option<(String, u32)>,
}

impl Case {
    pub fn new(path: Vec<String>, file: &str, line: u32) -> Self {
        Self {
            path,
            id: 0,
            file: file.into(),
            line,
            ignored: false,
            holds: false,
            command: Vec::new(),
            state: State::New,
            millis: None,
            message: String::new(),
            values: None,
            failed_at: None,
        }
    }

    pub fn name(&self) -> String {
        self.path.join("::")
    }

    pub fn result(&mut self, state: State) {
        self.state = state;
        self.message.clear();
        self.values = None;
        self.failed_at = None;
    }

    /// The two values that were not equal.
    pub fn compared(&self) -> Option<Values> {
        if self.state != State::Failed {
            return None;
        }
        self.values.clone().or_else(|| test_values::find(&self.message))
    }
}

#[derive(Clone, Debug)]
pub struct Group {
    pub title: String,
    pub kind: Kind,
    pub cases: Vec<Case>,
}

/// One test: its group and its place there.
pub type Place = (usize, usize);

#[derive(Default)]
pub struct Tests {
    pub groups: Vec<Group>,
}

impl Tests {
    pub fn places(&self) -> impl Iterator<Item = (Place, &Case)> {
        self.groups.iter().enumerate().flat_map(|(g, group)| group.cases.iter().enumerate().map(move |(c, case)| ((g, c), case)))
    }

    pub fn case(&self, at: Place) -> Option<&Case> {
        self.groups.get(at.0)?.cases.get(at.1)
    }

    pub fn case_mut(&mut self, at: Place) -> Option<&mut Case> {
        self.groups.get_mut(at.0)?.cases.get_mut(at.1)
    }

    pub fn count(&self, state: State) -> usize {
        self.places().filter(|(_, c)| !c.holds && c.state == state).count()
    }

    pub fn count_all(&self) -> usize {
        self.places().filter(|(_, c)| !c.holds).count()
    }

    /// The state of a test, or the most important one of those below it.
    pub fn state(&self, at: Place) -> State {
        let Some(rest) = self.groups.get(at.0).and_then(|g| g.cases.get(at.1..)) else { return State::New };
        let Some((case, below)) = rest.split_first() else { return State::New };
        let below = below.iter().take_while(|c| c.path.len() > case.path.len());
        below.map(|c| c.state).fold(case.state, State::max)
    }

    /// Replaces the groups for which `ours` holds and keeps what is known about
    /// tests that still exist.
    pub fn replace(&mut self, ours: impl Fn(&Kind) -> bool, new: Vec<Group>) {
        let (old, mut rest): (Vec<Group>, Vec<Group>) = core::mem::take(&mut self.groups).into_iter().partition(|g| ours(&g.kind));
        let mut new = new;
        for group in &mut new {
            let Some(before) = old.iter().find(|g| g.kind == group.kind) else { continue };
            let mut known: Vec<&Case> = before.cases.iter().collect();
            known.sort_by(|a, b| a.path.cmp(&b.path));
            for case in &mut group.cases {
                let Ok(at) = known.binary_search_by(|k| k.path.cmp(&case.path)) else { continue };
                let k = known[at];
                case.state = k.state;
                case.millis = k.millis;
                case.message = k.message.clone();
                case.values = k.values.clone();
                case.failed_at = k.failed_at.clone();
            }
        }
        new.append(&mut rest);
        self.groups = new;
    }

    /// Tests that were to run but did not are as unknown as before.
    pub fn settle(&mut self) {
        for case in self.groups.iter_mut().flat_map(|g| &mut g.cases) {
            if matches!(case.state, State::Waiting | State::Running) {
                case.result(State::New);
            }
        }
    }

    fn find(&mut self, group: usize, path: &[String]) -> Option<usize> {
        self.groups[group].cases.iter().position(|c| c.path == path)
    }

    /// The place of a test, which is added if the sources did not show it.
    fn place(&mut self, group: usize, path: Vec<String>) -> usize {
        self.find(group, &path).unwrap_or_else(|| {
            self.groups[group].cases.push(Case::new(path, "", 0));
            self.groups[group].cases.len() - 1
        })
    }
}

// ── Rust sources ───────────────────────────────────────────────

/// A package of Cargo to look for tests in.
pub struct Package {
    pub name: String,
    /// Folder of its Cargo.toml.
    pub root: String,
}

/// `read` returns the text of a file, `list` the names in a folder.
pub fn rust_tests(package: &Package, read: &dyn Fn(&str) -> Option<String>, list: &dyn Fn(&str) -> Vec<String>) -> Vec<Group> {
    let mut programs: Vec<(String, String)> = alloc::vec![
        (String::from("src/lib.rs"), String::from("--lib")),
        (String::from("src/main.rs"), format!("--bin {}", package.name)),
    ];
    for (folder, option) in [("src/bin", "--bin"), ("tests", "--test")] {
        let mut names = list(&path::join(&package.root, folder));
        names.sort();
        for name in names {
            match name.strip_suffix(".rs") {
                Some(stem) => programs.push((format!("{folder}/{name}"), format!("{option} {stem}"))),
                None => programs.push((format!("{folder}/{name}/main.rs"), format!("{option} {name}"))),
            }
        }
    }
    let mut groups = Vec::new();
    for (source, choice) in programs {
        let mut scan = Scan { read, cases: Vec::new(), files: 0 };
        let file = path::join(&package.root, &source);
        let Some(text) = read(&file) else { continue };
        scan.file(&file, &text, true, &mut Vec::new());
        if !scan.cases.is_empty() {
            let title = format!("{} · {}", package.name, source);
            groups.push(Group { title, kind: Kind::Cargo { package: package.name.clone(), source, choice }, cases: scan.cases });
        }
    }
    groups
}

struct Scan<'a> {
    read: &'a dyn Fn(&str) -> Option<String>,
    cases: Vec<Case>,
    files: usize,
}

#[derive(PartialEq)]
enum Block {
    Module,
    /// Functions and macros. What they contain is not a test of its own.
    Body,
    Other,
}

impl Scan<'_> {
    /// `owner` says whether modules lie beside the file, as for `mod.rs`.
    fn file(&mut self, file: &str, text: &str, owner: bool, modules: &mut Vec<String>) {
        self.files += 1;
        if self.files > MOST || self.cases.len() > MOST || modules.len() > 32 {
            return;
        }
        let beside = path::parent(file);
        let stem = path::basename(file).trim_end_matches(".rs");
        let base = if owner { String::from(beside) } else { path::join(beside, stem) };
        let outside = modules.len();
        let mut blocks: Vec<Block> = Vec::new();
        let mut next = Block::Other;
        let (mut test, mut ignored, mut place) = (false, false, None);
        let mut tokens = Tokens { text, at: 0, line: 1 };
        while let Some((token, line)) = tokens.next() {
            match token {
                Token::Attribute(inner) => {
                    let name = inner.split(['(', '=']).next().unwrap_or("").trim();
                    match name.rsplit("::").next().unwrap_or("").trim() {
                        "test" => test = true,
                        "ignore" => ignored = true,
                        "path" => place = inner.split('"').nth(1).map(String::from),
                        _ => {}
                    }
                    continue;
                }
                Token::Word("mod") => {
                    if let Some((Token::Word(name), _)) = tokens.next() {
                        match tokens.next() {
                            Some((Token::Sign('{'), _)) => {
                                modules.push(name.into());
                                blocks.push(Block::Module);
                            }
                            Some((Token::Sign(';'), _)) if !blocks.contains(&Block::Body) => {
                                let folder = modules[outside..].iter().fold(base.clone(), |f, m| path::join(&f, m));
                                let options = match place.take() {
                                    Some(p) => alloc::vec![(path::join(beside, &p), true)],
                                    None => alloc::vec![
                                        (path::join(&folder, &format!("{name}.rs")), false),
                                        (path::join(&folder, &format!("{name}/mod.rs")), true),
                                    ],
                                };
                                if let Some((file, owner, text)) = options.into_iter().find_map(|(f, o)| (self.read)(&f).map(|t| (f, o, t))) {
                                    modules.push(name.into());
                                    self.file(&file, &text, owner, modules);
                                    modules.pop();
                                }
                            }
                            _ => {}
                        }
                    }
                }
                Token::Word("fn") => {
                    next = Block::Body;
                    if let Some((Token::Word(name), _)) = tokens.next() {
                        if test && !blocks.contains(&Block::Body) {
                            let mut path = modules.clone();
                            path.push(name.into());
                            let mut case = Case::new(path, file, line);
                            case.ignored = ignored;
                            self.cases.push(case);
                        }
                    }
                }
                Token::Word("macro_rules") => next = Block::Body,
                // What may stand between the attributes and the function.
                Token::Word(_) => continue,
                Token::Sign('{') => blocks.push(core::mem::replace(&mut next, Block::Other)),
                Token::Sign('}') => {
                    if blocks.pop() == Some(Block::Module) {
                        modules.pop();
                    }
                }
                Token::Sign(';') => next = Block::Other,
                Token::Sign(_) => continue,
            }
            (test, ignored, place) = (false, false, None);
        }
        modules.truncate(outside);
    }
}

enum Token<'a> {
    Word(&'a str),
    Sign(char),
    /// What stands in `#[…]`.
    Attribute(&'a str),
}

struct Tokens<'a> {
    text: &'a str,
    at: usize,
    line: u32,
}

impl<'a> Tokens<'a> {
    fn byte(&self, ahead: usize) -> u8 {
        self.text.as_bytes().get(self.at + ahead).copied().unwrap_or(0)
    }

    fn step(&mut self) {
        self.line += (self.byte(0) == b'\n') as u32;
        self.at += 1;
    }

    /// Skips comments, texts and characters. False if there is none here.
    fn skip(&mut self) -> bool {
        let end = self.text.len();
        match self.byte(0) {
            b'/' if self.byte(1) == b'/' => {
                while self.at < end && self.byte(0) != b'\n' {
                    self.at += 1;
                }
            }
            b'/' if self.byte(1) == b'*' => {
                let mut depth = 0;
                while self.at < end {
                    match (self.byte(0), self.byte(1)) {
                        (b'/', b'*') => (depth, self.at) = (depth + 1, self.at + 1),
                        (b'*', b'/') => (depth, self.at) = (depth - 1, self.at + 1),
                        _ => {}
                    }
                    self.step();
                    if depth == 0 {
                        break;
                    }
                }
            }
            b'"' => self.quoted(),
            b'r' if matches!(self.byte(1), b'"' | b'#') => {
                let signs = self.text.as_bytes()[self.at + 1..].iter().take_while(|b| **b == b'#').count();
                if self.byte(1 + signs) != b'"' {
                    return false; // a raw name
                }
                let close = format!("\"{}", "#".repeat(signs));
                self.at += signs + 2;
                let stop = self.text.get(self.at..).and_then(|t| t.find(&close)).map_or(end, |n| self.at + n + close.len());
                while self.at < stop {
                    self.step();
                }
            }
            b'\'' => {
                // A lifetime has no second quote after one character.
                let rest = &self.text[self.at + 1..];
                let first = rest.chars().next();
                if first == Some('\\') {
                    self.at += 3;
                    while self.at < end && self.byte(0) != b'\'' {
                        self.step();
                    }
                    self.at += 1;
                } else if first.is_some_and(|c| rest[c.len_utf8()..].starts_with('\'')) {
                    self.at += 2 + first.map_or(0, char::len_utf8);
                } else {
                    self.at += 1;
                }
            }
            _ => return false,
        }
        true
    }

    fn quoted(&mut self) {
        self.at += 1;
        while self.at < self.text.len() && self.byte(0) != b'"' {
            if self.byte(0) == b'\\' {
                self.at += 1;
            }
            self.step();
        }
        self.at += 1;
    }

    fn next(&mut self) -> Option<(Token<'a>, u32)> {
        let word = |b: u8| b == b'_' || b.is_ascii_alphanumeric() || b >= 128;
        while self.at < self.text.len() {
            if self.skip() {
                continue;
            }
            let (start, line) = (self.at, self.line);
            let b = self.byte(0);
            if word(b) {
                while word(self.byte(0)) {
                    self.at += 1;
                }
                return Some((Token::Word(&self.text[start..self.at]), line));
            }
            if b == b'#' && self.byte(1) == b'[' {
                self.at += 1;
                let mut depth = 0;
                while self.at < self.text.len() {
                    if self.skip() {
                        continue;
                    }
                    match self.byte(0) {
                        b'[' => depth += 1,
                        b']' => depth -= 1,
                        _ => {}
                    }
                    self.step();
                    if depth == 0 {
                        break;
                    }
                }
                let inner = self.text.get(start + 2..self.at.saturating_sub(1)).unwrap_or("");
                return Some((Token::Attribute(inner), line));
            }
            self.step();
            if !b.is_ascii_whitespace() {
                return Some((Token::Sign(b as char), line));
            }
        }
        None
    }
}

// ── CTest ──────────────────────────────────────────────────────

/// The tests that CMake wrote below `folder`. `native` turns a path in Linux
/// into one of anyOS.
pub fn ctest_tests(folder: &str, read: &dyn Fn(&str) -> Option<String>, native: &dyn Fn(&str) -> String) -> Vec<Case> {
    let mut cases = Vec::new();
    ctest_file(&path::join(folder, "CTestTestfile.cmake"), folder, read, native, &mut cases, 0);
    cases
}

fn ctest_file(file: &str, folder: &str, read: &dyn Fn(&str) -> Option<String>, native: &dyn Fn(&str) -> String, cases: &mut Vec<Case>, depth: u32) {
    let Some(text) = read(file).filter(|_| depth < 32 && cases.len() < MOST) else { return };
    let absolute = |name: &str, base: &str| if name.starts_with('/') { native(name) } else { path::join(base, name) };
    let mut rest = text.as_str();
    while let Some((name, words, after)) = cmake_command(rest) {
        rest = after;
        match (name, &words[..]) {
            ("add_test", [_, ..]) => {
                // Older versions of CMake write names with spaces without quotes.
                let first = words.iter().skip(1).position(|w| w.1).map_or(words.len(), |n| n + 1);
                let first = if words[0].1 { 1 } else { first };
                let name: Vec<&str> = words[..first].iter().map(|w| w.0).collect();
                let mut case = Case::new(alloc::vec![name.join(" ")], "", 0);
                case.command = words[first..].iter().map(|w| w.0.replace("\\\"", "\"").replace("\\\\", "\\")).collect();
                case.id = cases.len() as u32 + 1;
                cases.push(case);
            }
            ("set_tests_properties", _) => {
                let value = |key: &str| words.iter().position(|w| w.0 == key).and_then(|n| words.get(n + 1)).map(|w| w.0);
                let Some(case) = cases.last_mut().filter(|c| text_starts(&words, &c.path[0])) else { continue };
                case.ignored = value("DISABLED").is_some_and(|v| matches!(v, "TRUE" | "ON" | "1"));
                if let Some(mut place) = value("_BACKTRACE_TRIPLES").map(|v| v.split(';')) {
                    case.file = place.next().map(native).unwrap_or_default();
                    case.line = place.next().and_then(|n| n.parse().ok()).unwrap_or(0);
                }
            }
            ("subdirs", _) => {
                for (name, _) in &words {
                    let folder = absolute(name, folder);
                    ctest_file(&path::join(&folder, "CTestTestfile.cmake"), &folder, read, native, cases, depth + 1);
                }
            }
            ("include", [(name, _), ..]) => ctest_file(&absolute(name, folder), folder, read, native, cases, depth + 1),
            _ => {}
        }
    }
}

fn text_starts(words: &[(&str, bool)], name: &str) -> bool {
    let mut left = name;
    for (word, _) in words {
        match left.strip_prefix(word) {
            Some("") => return true,
            Some(more) => left = more.trim_start(),
            None => return false,
        }
    }
    false
}

type Words<'a> = Vec<(&'a str, bool)>;

/// The next command: its name, its words and whether they were quoted, and the
/// text after it.
fn cmake_command(text: &str) -> Option<(&str, Words<'_>, &str)> {
    let mut rest = text;
    let name = loop {
        rest = rest.trim_start();
        if rest.starts_with('#') {
            rest = rest.split_once('\n')?.1;
            continue;
        }
        let end = rest.find(|c: char| !c.is_ascii_alphanumeric() && c != '_').unwrap_or(rest.len());
        if end == 0 {
            let mut chars = rest.chars();
            chars.next()?;
            rest = chars.as_str();
            continue;
        }
        let (name, after) = rest.split_at(end);
        rest = after;
        if let Some(inner) = after.trim_start().strip_prefix('(') {
            rest = inner;
            break name;
        }
    };
    let mut words = Vec::new();
    loop {
        rest = rest.trim_start();
        let first = rest.chars().next()?;
        let equals = rest[1.min(rest.len())..].chars().take_while(|c| *c == '=').count();
        if first == ')' {
            return Some((name, words, &rest[1..]));
        } else if first == '"' {
            let mut escaped = false;
            let end = rest[1..].find(|c| {
                let end = c == '"' && !escaped;
                escaped = c == '\\' && !escaped;
                end
            })?;
            words.push((&rest[1..1 + end], true));
            rest = &rest[end + 2..];
        } else if first == '[' && rest[1 + equals..].starts_with('[') {
            let close = format!("]{}]", "=".repeat(equals));
            let inner = &rest[equals + 2..];
            let end = inner.find(&close)?;
            words.push((&inner[..end], true));
            rest = &inner[end + close.len()..];
        } else {
            let end = rest.find(|c: char| c.is_whitespace() || c == ')' || c == '"').unwrap_or(rest.len());
            words.push((&rest[..end], false));
            rest = &rest[end..];
        }
    }
}

// ── Drivers ────────────────────────────────────────────────────

/// Every `TEST(name)` in the C files of a folder.
pub fn driver_tests(folder: &str, read: &dyn Fn(&str) -> Option<String>, list: &dyn Fn(&str) -> Vec<String>) -> Vec<Case> {
    let mut files: Vec<String> = list(folder).into_iter().filter(|f| f.ends_with(".c")).collect();
    files.sort();
    let mut cases = Vec::new();
    for file in files.iter().map(|f| path::join(folder, f)) {
        for (i, line) in read(&file).unwrap_or_default().lines().enumerate() {
            let Some((name, _)) = line.strip_prefix("TEST(").and_then(|l| l.split_once(')')) else { continue };
            let name = name.trim();
            if cases.len() < MOST && !name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
                cases.push(Case::new(alloc::vec![name.into()], &file, i as u32 + 1));
            }
        }
    }
    cases
}

/// The option of `avm driver` for these tests, the shortest one last.
pub fn driver_arguments(group: &Group, chosen: &[usize]) -> Vec<String> {
    let names: Vec<String> = chosen.iter().filter_map(|c| group.cases.get(*c)).map(Case::name).collect();
    let mut options = Vec::new();
    if names.len() < group.cases.len() {
        options.push(format!("--test={}", names.join(",")));
    }
    options.push("--test".into());
    options
}

// ── Following a run ────────────────────────────────────────────

/// Reads the output of a run line by line.
#[derive(Default)]
pub struct Follower {
    line: String,
    group: Option<usize>,
    /// Programs that this run showed already.
    seen: Vec<usize>,
    /// The test whose output comes now.
    telling: Option<Place>,
    /// The test programs that Cargo started, as it prints them.
    pub programs: Vec<String>,
    /// Tests that ended.
    pub results: usize,
    /// Reports tell the results, not the output.
    pub reported: bool,
    /// Go runs the tests.
    pub go: Option<super::go_tests::Follower>,
}

impl Follower {
    pub fn text(&mut self, tests: &mut Tests, text: &str) {
        for part in text.split_inclusive('\n') {
            self.line.push_str(part);
            if part.ends_with('\n') {
                let line = core::mem::take(&mut self.line);
                self.take(tests, line.trim_end_matches(['\n', '\r']));
            }
        }
    }

    pub fn end(&mut self, tests: &mut Tests) {
        let line = core::mem::take(&mut self.line);
        self.take(tests, &line);
        for case in tests.groups.iter_mut().flat_map(|g| &mut g.cases) {
            let kept = case.message.trim_matches('\n').trim_end().len();
            case.message.truncate(case.message.trim_end().len());
            case.message.drain(..case.message.len() - kept.min(case.message.len()));
        }
    }

    fn take(&mut self, tests: &mut Tests, line: &str) {
        if self.reported {
            return;
        }
        if let Some(go) = &mut self.go {
            self.results += go.line(tests, line);
            return;
        }
        if !self.cargo(tests, line) && !self.ctest(tests, line) && !self.driver(tests, line) {
            if let Some(case) = self.telling.and_then(|at| tests.case_mut(at)) {
                // The place is shown on its own.
                let place = panicked_at(line).filter(|_| case.failed_at.is_none());
                if place.is_some() {
                    case.failed_at = place;
                } else if line.starts_with("note: run with `RUST_BACKTRACE=") {
                } else if case.message.len() + line.len() < LONGEST_MESSAGE {
                    case.message.push_str(line);
                    case.message.push('\n');
                }
            }
        }
    }

    fn cargo(&mut self, tests: &mut Tests, line: &str) -> bool {
        let trimmed = line.trim_start();
        if let Some((source, program)) = trimmed.strip_prefix("Running ").and_then(|l| l.strip_suffix(')')?.rsplit_once(" (")) {
            let source = source.trim_start_matches("unittests ");
            self.programs.push(program.into());
            self.telling = None;
            self.group = Some(self.program(tests, source, program));
            return true;
        }
        if let Some(name) = trimmed.strip_prefix("Doc-tests ") {
            self.telling = None;
            self.group = Some(self.documentation(tests, name));
            return true;
        }
        let Some(group) = self.group else { return false };
        if let Some((name, result)) = line.strip_prefix("test ").and_then(|l| l.rsplit_once(" ... ")) {
            let state = match result.split([',', ' ']).next().unwrap_or("") {
                "ok" => State::Passed,
                "FAILED" => State::Failed,
                "ignored" => State::Skipped,
                _ => return false,
            };
            let at = tests.place(group, self.name(tests, group, name));
            self.results += 1;
            let case = &mut tests.groups[group].cases[at];
            case.result(state);
            if case.line == 0 {
                // "src/lib.rs - twice (line 3)"
                case.line = name.rsplit_once("(line ").and_then(|(_, n)| n.split(')').next()?.parse().ok()).unwrap_or(0);
            }
            return true;
        }
        if let Some(name) = line.strip_prefix("---- ").and_then(|l| l.strip_suffix(" stdout ----")) {
            let at = tests.place(group, self.name(tests, group, name));
            self.telling = Some((group, at));
            return true;
        }
        if line == "failures:" || line.starts_with("test result: ") {
            self.telling = None;
            return true;
        }
        false
    }

    fn name(&self, tests: &Tests, group: usize, name: &str) -> Vec<String> {
        if matches!(&tests.groups[group].kind, Kind::Cargo { choice, .. } if choice == "--doc") {
            return alloc::vec![name.into()];
        }
        name.strip_suffix(" - should panic").unwrap_or(name).split("::").map(String::from).collect()
    }

    /// The group of a test program. Packages may have files of the same name.
    /// Cargo runs them in the order of the package names.
    fn program(&mut self, tests: &mut Tests, source: &str, program: &str) -> usize {
        let file = path::basename(program);
        let stem = file.rsplit_once('-').map_or(file, |(stem, _)| stem);
        let mut fitting: Vec<(&str, usize)> = Vec::new();
        for (i, group) in tests.groups.iter().enumerate() {
            let Kind::Cargo { package, source: own, choice } = &group.kind else { continue };
            // In a workspace the path may begin with the folder of the member.
            let same = source == own || source.strip_suffix(own.as_str()).is_some_and(|s| s.ends_with('/'));
            let target = if choice == "--lib" { package } else { choice.rsplit(' ').next().unwrap_or("") };
            if same && !own.is_empty() && !self.seen.contains(&i) && target.replace('-', "_") == stem.replace('-', "_") {
                fitting.push((package, i));
            }
        }
        fitting.sort();
        let found = fitting.first().map(|f| f.1).unwrap_or_else(|| {
            let kind = Kind::Cargo { package: String::new(), source: source.into(), choice: String::new() };
            Self::group(tests, format!("{stem} · {source}"), kind)
        });
        self.seen.push(found);
        found
    }

    fn documentation(&mut self, tests: &mut Tests, name: &str) -> usize {
        let packages = tests.groups.iter().filter_map(|g| match &g.kind {
            Kind::Cargo { package, .. } => Some(package),
            _ => None,
        });
        let package = packages.into_iter().find(|p| p.replace('-', "_") == name).cloned();
        let title = format!("{} · doc", package.as_deref().unwrap_or(name));
        let kind = Kind::Cargo { package: package.unwrap_or_default(), source: String::new(), choice: "--doc".into() };
        Self::group(tests, title, kind)
    }

    fn group(tests: &mut Tests, title: String, kind: Kind) -> usize {
        tests.groups.iter().position(|g| g.kind == kind && g.title == title).unwrap_or_else(|| {
            tests.groups.push(Group { title, kind, cases: Vec::new() });
            tests.groups.len() - 1
        })
    }

    fn ctest(&mut self, tests: &mut Tests, line: &str) -> bool {
        let Some(group) = tests.groups.iter().position(|g| g.kind == Kind::CTest) else { return false };
        let number = |text: &str| text.trim_start().strip_prefix('#').unwrap_or(text).trim_start().parse::<u32>().ok();
        let trimmed = line.trim_start();
        if let Some((id, name)) = trimmed.strip_prefix("Start ").and_then(|l| l.split_once(": ")) {
            let Some(id) = number(id) else { return false };
            let at = Self::numbered(tests, group, id, name);
            tests.groups[group].cases[at].result(State::Running);
            self.telling = None;
            return true;
        }
        if trimmed.split_once("% tests passed").is_some_and(|(n, _)| n.parse::<u32>().is_ok()) {
            self.telling = None;
            return true;
        }
        // " 1/3 Test #1: good ....   Passed    0.00 sec"
        let Some((count, rest)) = trimmed.split_once(" Test ") else { return false };
        if !count.split('/').all(|n| n.trim().parse::<u32>().is_ok()) {
            return false;
        }
        let Some((id, rest)) = rest.split_once(": ") else { return false };
        let Some(id) = number(id) else { return false };
        let Some((before, time)) = rest.trim_end().strip_suffix(" sec").and_then(|r| r.rsplit_once(' ')) else { return false };
        let state = if before.contains("***Skipped") || before.contains("(Disabled)") {
            State::Skipped
        } else if before.contains("***") {
            State::Failed
        } else {
            State::Passed
        };
        let at = Self::numbered(tests, group, id, rest.split(" ..").next().unwrap_or(rest));
        self.results += 1;
        let case = &mut tests.groups[group].cases[at];
        case.result(state);
        case.millis = millis(time);
        if state == State::Failed {
            // The kind of failure, such as a timeout or a crash.
            let reason = before.rsplit("***").next().unwrap_or("").trim();
            if reason != "Failed" {
                case.message = format!("{reason}\n");
            }
        }
        self.telling = Some((group, at));
        true
    }

    fn driver(&mut self, tests: &mut Tests, line: &str) -> bool {
        let Some(group) = tests.groups.iter().position(|g| g.kind == Kind::Driver) else { return false };
        if let Some(rest) = line.strip_prefix("test ") {
            let (name, result) = rest.split_once(" ... ").map_or((rest, None), |(name, result)| (name, Some(result)));
            if name.is_empty() || name.contains(' ') {
                return false;
            }
            let at = tests.place(group, alloc::vec![name.into()]);
            let case = &mut tests.groups[group].cases[at];
            match result {
                None => {
                    case.result(State::Running);
                    self.telling = Some((group, at));
                }
                Some(result) => {
                    case.state = if result == "ok" { State::Passed } else { State::Failed };
                    self.results += 1;
                    self.telling = None;
                }
            }
            return true;
        }
        let Some((place, what)) = line.split_once("error: ") else { return false };
        let Some(case) = self.telling.and_then(|at| tests.case_mut(at)) else { return false };
        if let Some((file, line)) = place.trim_end_matches([' ', ':']).rsplit_once(':').and_then(|(l, _)| l.rsplit_once(':')) {
            if case.failed_at.is_none() {
                case.failed_at = line.parse().ok().map(|line| (file.into(), line));
            }
            case.message.push_str(&format!("{what}\n"));
        } else if place.is_empty() && (what.starts_with("The test program ") || what.starts_with("The test system crashed")) {
            case.state = State::Failed;
            case.message.push_str(&format!("{what}\n"));
            self.results += 1;
            self.telling = None;
        } else {
            return false;
        }
        true
    }

    fn numbered(tests: &mut Tests, group: usize, id: u32, name: &str) -> usize {
        let cases = &mut tests.groups[group].cases;
        cases.iter().position(|c| c.id == id).unwrap_or_else(|| {
            let mut case = Case::new(alloc::vec![name.trim().into()], "", 0);
            case.id = id;
            cases.push(case);
            cases.len() - 1
        })
    }
}

/// "0.25" in thousandths.
pub fn millis(seconds: &str) -> Option<u32> {
    let (whole, part) = seconds.split_once('.')?;
    let part = format!("{:0<3}", part.get(..part.len().min(3))?);
    whole.parse::<u32>().ok()?.checked_mul(1000)?.checked_add(part.parse().ok()?)
}

/// "thread 'x' (12) panicked at src/lib.rs:3:5:"
fn panicked_at(line: &str) -> Option<(String, u32)> {
    let place = line.split_once(" panicked at ")?.1.trim_end_matches(':');
    let mut parts = place.rsplitn(3, ':');
    let (_, line, file) = (parts.next()?, parts.next()?, parts.next()?);
    Some((file.into(), line.parse().ok()?))
}

// ── Choosing ───────────────────────────────────────────────────

/// Arguments for Cargo to run some tests of one program, the exact ones first
/// and shorter ones that run more after them.
pub fn cargo_arguments(group: &Group, chosen: &[usize]) -> Vec<String> {
    let Kind::Cargo { package, choice, .. } = &group.kind else { return Vec::new() };
    let mut start = String::from("test --no-fail-fast");
    if !package.is_empty() {
        start.push_str(&format!(" -p {package}"));
    }
    if !choice.is_empty() {
        start.push_str(&format!(" {choice}"));
    }
    let cases: Vec<&Case> = chosen.iter().filter_map(|c| group.cases.get(*c)).collect();
    let mut options = Vec::new();
    if cases.len() < group.cases.len() || cases.iter().all(|c| c.ignored) {
        let forced = if cases.iter().all(|c| c.ignored) { "--include-ignored " } else { "" };
        if choice != "--doc" {
            let names: Vec<String> = cases.iter().map(|c| c.name()).collect();
            options.push(format!("{start} -- {forced}--exact {}", names.join(" ")));
            let first = cases.first().map_or(&[][..], |c| &c.path[..c.path.len() - 1]);
            let common = cases.iter().fold(first, |common, c| {
                let same = common.iter().zip(&c.path).take_while(|(a, b)| a == b).count();
                &common[..same]
            });
            if !common.is_empty() {
                options.push(format!("{start} -- {forced}{}::", common.join("::")));
            }
        }
    }
    options.push(start);
    options
}

/// The same for CTest, which counts its tests.
pub fn ctest_arguments(folder: &str, group: &Group, chosen: &[usize]) -> Vec<String> {
    let start = format!("--test-dir {folder} --output-on-failure");
    let ids: Vec<String> = chosen.iter().filter_map(|c| group.cases.get(*c)).map(|c| format!("{}", c.id)).collect();
    let mut options = Vec::new();
    if let Some(first) = ids.first().filter(|_| ids.len() < group.cases.len()) {
        // First and last number, step, then single numbers.
        options.push(format!("{start} -I {first},{first},1{}", ids[1..].iter().map(|i| format!(",{i}")).collect::<String>()));
    }
    options.push(start);
    options
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::collections::BTreeMap;

    #[test]
    fn tests_of_a_driver() {
        let read = |f: &str| (f == "/p/test/a.c").then(|| String::from("#include \"test.h\"\nTEST(good)\n{\n}\nTEST(bad)\n// TEST(no)\nTEST(crash)\n"));
        let list = |_: &str| alloc::vec![String::from("a.c"), "test.h".into()];
        let cases = driver_tests("/p/test", &read, &list);
        assert_eq!(cases.iter().map(|c| (c.name(), c.line)).collect::<Vec<_>>(), [("good".into(), 2), ("bad".into(), 5), ("crash".into(), 7)]);
        let group = Group { title: "demo".into(), kind: Kind::Driver, cases };
        assert_eq!(driver_arguments(&group, &[0, 2]), ["--test=good,crash", "--test"]);
        assert_eq!(driver_arguments(&group, &[0, 1, 2]), ["--test"]);
        let mut tests = Tests { groups: alloc::vec![group] };
        let mut follower = Follower::default();
        follower.text(&mut tests, "The driver is running.\ntest good\n5! = 120\ntest good ... ok\ntest bad\n\
            test/a.c:6:1: error: x is not true\ntest bad ... FAILED\ntest crash\n\
            error: The test program ended by signal 11.\nGoodbye\n");
        follower.end(&mut tests);
        let [good, bad, crash] = &tests.groups[0].cases[..] else { panic!() };
        assert_eq!((good.state, good.message.as_str()), (State::Passed, "5! = 120"));
        assert_eq!((bad.state, bad.message.as_str(), bad.failed_at.clone()), (State::Failed, "x is not true", Some(("test/a.c".into(), 6))));
        assert_eq!((crash.state, crash.message.as_str()), (State::Failed, "The test program ended by signal 11."));
        assert_eq!(follower.results, 3);
    }

    fn rust(files: &[(&str, &str)]) -> Vec<Group> {
        let files: BTreeMap<String, String> = files.iter().map(|(n, t)| (format!("/p/{n}"), String::from(*t))).collect();
        let read = |f: &str| files.get(f).cloned();
        let list = |f: &str| {
            let folder = format!("{f}/");
            files.keys().filter_map(|k| k.strip_prefix(&folder)).map(|k| String::from(k.split('/').next().unwrap())).collect()
        };
        rust_tests(&Package { name: "my-shapes".into(), root: "/p".into() }, &read, &list)
    }

    fn sample() -> Tests {
        let groups = rust(&[
            ("src/lib.rs", "pub mod geo;\n#[cfg(test)]\nmod tests {\n  #[test]\n  fn doubles() { let a = \"{ #[test] fn no() {\"; }\n  mod inner {\n    #[test]\n    #[ignore = \"slow\"]\n    fn later() {}\n    #[test]\n    #[should_panic(expected = \"}\")]\n    pub async fn panics() { let c = '}'; fn x<'a>() {} }\n  }\n}\n"),
            ("src/geo/mod.rs", "/* { /* */ */ #[cfg(test)] mod tests;"),
            ("src/geo/tests.rs", "#[test] fn area_is_right() {}"),
            ("src/main.rs", "fn main() {} #[tokio::test(flavor = \"x\")] async fn in_main() {}"),
            ("tests/api.rs", "macro_rules! m { () => { #[test] fn made() {} } }\n#[test] fn outside() { #[test] fn within() {} }\nmod r#more { const R: &str = r#\"} \"#; }"),
        ]);
        Tests { groups }
    }

    #[test]
    fn finds_rust_tests() {
        let tests = sample();
        let names: Vec<String> = tests.places().map(|((g, _), c)| format!("{g} {} {}", c.name(), c.line)).collect();
        assert_eq!(names, ["0 geo::tests::area_is_right 1", "0 tests::doubles 5", "0 tests::inner::later 9", "0 tests::inner::panics 12", "1 in_main 1", "2 outside 2"]);
        assert!(tests.groups[0].cases[2].ignored);
        assert_eq!(tests.groups[0].cases[0].file, "/p/src/geo/tests.rs");
    }

    const CARGO: &str = "     Running unittests src/lib.rs (target/debug/deps/my_shapes-58e0)

running 4 tests
test tests::inner::later ... ignored, slow
test tests::doubles ... ok
test tests::inner::panics - should panic ... ok
test geo::tests::area_is_right ... FAILED

failures:

---- geo::tests::area_is_right stdout ----
hello

thread 'geo::tests::area_is_right' (2938201) panicked at src/geo/tests.rs:1:49:
assertion `left == right` failed: wrong area

failures:
    geo::tests::area_is_right

test result: FAILED. 2 passed; 1 failed; 1 ignored; 0 measured; 0 filtered out; finished in 0.00s

error: test failed, to rerun pass `--lib`
     Running unittests src/main.rs (target/debug/deps/my_shapes-8a97)
test in_main ... ok
     Running tests/api.rs (target/debug/deps/api-af0d)
test outside ... ok
test unknown::made ... ok
   Doc-tests my_shapes
test src/lib.rs - twice (line 3) ... ok
";

    #[test]
    fn follows_cargo() {
        let mut tests = sample();
        let mut follower = Follower::default();
        // Output arrives in pieces.
        for piece in CARGO.as_bytes().chunks(7) {
            follower.text(&mut tests, core::str::from_utf8(piece).unwrap());
        }
        follower.end(&mut tests);
        assert_eq!((tests.count(State::Passed), tests.count(State::Failed), tests.count(State::Skipped)), (6, 1, 1));
        let failed = &tests.groups[0].cases[0];
        assert_eq!(failed.failed_at, Some(("src/geo/tests.rs".into(), 1)));
        assert!(failed.message.starts_with("hello\n") && failed.message.ends_with("wrong area"));
        assert!(failed.compared().is_none());
        assert_eq!(tests.groups[2].cases[1].name(), "unknown::made");
        assert_eq!((tests.groups[3].title.as_str(), tests.groups[3].cases[0].line), ("my-shapes · doc", 3));
        assert_eq!(follower.programs.len(), 3);
        // Looking again keeps the results.
        tests.replace(|k| matches!(k, Kind::Cargo { .. }), sample().groups);
        assert_eq!((tests.count(State::Passed), tests.count(State::Failed)), (4, 1));
    }

    #[test]
    fn tells_equal_files_of_packages_apart() {
        let group = |package: &str| Group {
            title: package.into(),
            kind: Kind::Cargo { package: package.into(), source: "tests/api.rs".into(), choice: "--test api".into() },
            cases: Vec::new(),
        };
        let mut tests = Tests { groups: alloc::vec![group("b"), group("a")] };
        let run = "  Running tests/api.rs (target/debug/deps/api-1)\ntest one ... ok\n  Running tests/api.rs (target/debug/deps/api-2)\ntest two ... ok\n";
        Follower::default().text(&mut tests, run);
        assert_eq!((tests.groups[0].cases[0].name(), tests.groups[1].cases[0].name()), ("two".into(), "one".into()));
    }

    #[test]
    fn chooses_arguments() {
        let tests = sample();
        let group = &tests.groups[0];
        assert_eq!(cargo_arguments(group, &[0, 1, 2, 3]), ["test --no-fail-fast -p my-shapes --lib"]);
        assert_eq!(cargo_arguments(group, &[1, 3])[..2], ["test --no-fail-fast -p my-shapes --lib -- --exact tests::doubles tests::inner::panics", "test --no-fail-fast -p my-shapes --lib -- tests::"]);
        assert!(cargo_arguments(group, &[2])[0].contains("--include-ignored"));
    }

    const CTEST: &str = r#"# Generated
add_test(good "/r/build/a")
set_tests_properties(good PROPERTIES  _BACKTRACE_TRIPLES "/r/CMakeLists.txt;5;add_test;/r/CMakeLists.txt;0;")
add_test(bad one "/r/build/a" "say \"1\"")
set_tests_properties(bad one PROPERTIES  _BACKTRACE_TRIPLES "/r/CMakeLists.txt;6;add_test;")
add_test([=[S.t (x)]=] /r/build/g [==[--gtest_filter=S.t]==])
subdirs("sub")
"#;

    #[test]
    fn reads_and_follows_ctest() {
        let read = |f: &str| match f {
            "/r/build/CTestTestfile.cmake" => Some(String::from(CTEST)),
            "/r/build/sub/CTestTestfile.cmake" => Some("add_test(deep \"/r/build/a\")\nset_tests_properties(deep PROPERTIES  DISABLED \"TRUE\" _BACKTRACE_TRIPLES \"/r/sub/CMakeLists.txt;1;\")".into()),
            _ => None,
        };
        let cases = ctest_tests("/r/build", &read, &|p| p.into());
        let names: Vec<String> = cases.iter().map(|c| format!("{} {} {}", c.id, c.name(), c.line)).collect();
        assert_eq!(names, ["1 good 5", "2 bad one 6", "3 S.t (x) 0", "4 deep 1"]);
        assert_eq!(cases[1].command, ["/r/build/a", "say \"1\""]);
        assert_eq!(cases[2].command, ["/r/build/g", "--gtest_filter=S.t"]);
        let group = Group { title: "CTest".into(), kind: Kind::CTest, cases };
        assert_eq!(ctest_arguments("build", &group, &[1, 3])[0], "--test-dir build --output-on-failure -I 2,2,1,4");
        let mut tests = Tests { groups: alloc::vec![group] };
        let mut follower = Follower::default();
        follower.text(&mut tests, "Test project /r/build\n    Start 1: good\n1/3 Test #1: good .............................   Passed    0.25 sec\n    Start 2: bad one\n2/3 Test #2: bad one ..............................***Failed    1.00 sec\nno good\n\n    Start 3: S.t (x)\n3/3 Test  #3: S.t (x) ....***Timeout   2.5 sec\n    Start 4: deep\n4/4 Test #4: deep ....***Not Run (Disabled)   0.00 sec\n\n33% tests passed, 2 tests failed out of 3\n\nTotal\n");
        follower.end(&mut tests);
        let shown: Vec<_> = tests.groups[0].cases.iter().map(|c| (c.state, c.millis, c.message.as_str())).collect();
        assert_eq!(shown, [(State::Passed, Some(250), ""), (State::Failed, Some(1000), "no good"), (State::Failed, Some(2500), "Timeout"), (State::Skipped, Some(0), "")]);
    }
}
