//! Tests of Go modules: found in the sources, chosen for `go test` and followed
//! in what it prints. Nothing here touches the window or the system.
use alloc::{format, string::String, vec::Vec};

use super::go::Package;
use super::test_list::{Case, Group, Kind, State, Tests};
use crate::util::path;

const LONGEST_MESSAGE: usize = 16 * 1024;
/// Where Go itself lies. Its functions are never the cause of a failure.
const OWN: &str = "/opt/go/";

// ── Finding ────────────────────────────────────────────────────

/// The name of a test function that begins in this line.
fn test_name(line: &str) -> Option<&str> {
    let rest = line.strip_prefix("func ")?;
    let (name, after) = rest.split_once('(')?;
    let fits = |start: &str, argument: &str| {
        let more = name.strip_prefix(start)?;
        // "Testing" is no test, "Test_x" and "Test2" are.
        let good = !more.starts_with(|c: char| c.is_lowercase()) && after.contains(argument);
        good.then_some(name)
    };
    fits("Test", "*testing.T)").or_else(|| fits("Fuzz", "*testing.F)"))
}

fn tests_in(text: &str, file: &str, cases: &mut Vec<Case>) {
    let mut quoted = false;
    for (number, line) in text.lines().enumerate() {
        if !quoted {
            if let Some(name) = test_name(line) {
                cases.push(Case::new(alloc::vec![name.into()], file, number as u32 + 1));
            }
        }
        // Between backticks a text goes over several lines.
        if !line.trim_start().starts_with("//") {
            quoted ^= line.bytes().filter(|b| *b == b'`').count() % 2 == 1;
        }
    }
}

/// One group for every package with tests.
pub fn find(root: &str, packages: &[Package], read: &dyn Fn(&str) -> Option<String>) -> Vec<Group> {
    let mut groups = Vec::new();
    for package in packages {
        let folder = if package.folder.is_empty() { String::from(root) } else { path::join(root, &package.folder) };
        let mut cases = Vec::new();
        for file in package.files.iter().filter(|f| f.ends_with("_test.go")) {
            let file = path::join(&folder, file);
            if let Some(text) = read(&file) {
                tests_in(&text, &file, &mut cases);
            }
        }
        if !cases.is_empty() {
            let kind = Kind::Go { package: package.name.clone(), folder: package.folder.clone() };
            groups.push(Group { title: package.name.clone(), kind, cases });
        }
    }
    groups
}

/// Parts of tests only show up while they run. They stay in the list as long
/// as their test exists.
pub fn keep_parts(old: &Tests, new: &mut [Group]) {
    for group in new.iter_mut() {
        let Some(before) = old.groups.iter().find(|g| g.kind == group.kind) else { continue };
        for case in before.cases.iter().filter(|c| c.path.len() > 1) {
            let Some(top) = group.cases.iter_mut().find(|c| c.path == case.path[..1]) else { continue };
            let (file, line) = (top.file.clone(), top.line);
            top.holds = true;
            let mut part = Case::new(case.path.clone(), &file, line);
            part.holds = case.holds;
            insert(&mut group.cases, part);
        }
    }
}

/// Puts a case behind the one it belongs to and the others there.
pub(super) fn insert(cases: &mut Vec<Case>, case: Case) -> usize {
    let above = &case.path[..case.path.len() - 1];
    let mut at = cases.len();
    if let Some(top) = cases.iter().position(|c| c.path == above).filter(|_| !above.is_empty()) {
        at = top + 1 + cases[top + 1..].iter().take_while(|c| c.path.starts_with(above)).count();
    }
    cases.insert(at, case);
    at
}

// ── Choosing ───────────────────────────────────────────────────

/// Names may contain signs with a meaning in patterns.
fn quoted(name: &str) -> String {
    let mut out = String::new();
    for c in name.chars() {
        if r"\.+*?()|[]{}^$".contains(c) {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// The pattern that chooses these tests. None stands for all of the package.
pub fn pattern(group: &Group, chosen: &[usize]) -> Option<String> {
    let cases: Vec<&Case> = chosen.iter().filter_map(|c| group.cases.get(*c)).collect();
    if let [only] = cases[..] {
        // Every part has a pattern of its own.
        return Some(only.path.iter().map(|part| format!("^{}$", quoted(part))).collect::<Vec<_>>().join("/"));
    }
    let mut names: Vec<&str> = Vec::new();
    for case in &cases {
        if !names.contains(&case.path[0].as_str()) {
            names.push(&case.path[0]);
        }
    }
    let tops = group.cases.iter().filter(|c| c.path.len() == 1).count();
    if names.len() == tops {
        return None;
    }
    let names: Vec<String> = names.iter().map(|n| quoted(n)).collect();
    Some(format!("^({})$", names.join("|")))
}

/// How commands name the folder of a package.
pub fn place(folder: &str) -> String {
    if folder.is_empty() { String::from(".") } else { format!("./{folder}") }
}

// ── Following ──────────────────────────────────────────────────

struct Told {
    path: Vec<String>,
    state: Option<State>,
    millis: Option<u32>,
    message: String,
    failed_at: Option<(String, u32)>,
}

/// What `go test -v` has told about the package that it runs now. Only the
/// last line of a package says which one it was.
#[derive(Default)]
pub struct Follower {
    told: Vec<Told>,
    /// The test that the next lines belong to.
    now: Option<usize>,
}

impl Follower {
    fn test(&mut self, name: &str) -> usize {
        let path: Vec<String> = name.split('/').map(String::from).collect();
        self.told.iter().position(|t| t.path == path).unwrap_or_else(|| {
            self.told.push(Told { path, state: None, millis: None, message: String::new(), failed_at: None });
            self.told.len() - 1
        })
    }

    /// Reads a line. The number of tests that ended with it.
    pub fn line(&mut self, tests: &mut Tests, line: &str) -> usize {
        for start in ["=== RUN ", "=== CONT ", "=== NAME ", "=== PAUSE "] {
            if let Some(name) = line.strip_prefix(start) {
                let name = name.trim();
                self.now = (!name.is_empty()).then(|| self.test(name));
                return 0;
            }
        }
        // A program may have left its own text at the start of the line.
        for (mark, state) in [("--- PASS: ", State::Passed), ("--- FAIL: ", State::Failed), ("--- SKIP: ", State::Skipped)] {
            let result = line.split_once(mark).and_then(|(_, rest)| rest.trim_end().strip_suffix("s)")?.rsplit_once(" ("));
            if let Some((name, time)) = result {
                let at = self.test(name);
                self.told[at].state = Some(state);
                self.told[at].millis = super::test_list::millis(time);
                self.now = Some(at);
                return 1;
            }
        }
        if let Some(package) = package_end(line) {
            self.finish(tests, package);
            return 0;
        }
        if matches!(line, "PASS" | "FAIL") || line.starts_with("exit status ") {
            self.now = None;
            return 0;
        }
        if let Some(told) = self.now.map(|n| &mut self.told[n]) {
            told.add(line);
        }
        0
    }

    fn finish(&mut self, tests: &mut Tests, package: &str) {
        self.now = None;
        let told = core::mem::take(&mut self.told);
        let known = tests.groups.iter().position(|g| matches!(&g.kind, Kind::Go { package: p, .. } if p == package));
        let Some(group) = known.map(|g| &mut tests.groups[g]) else { return };
        let Kind::Go { folder, .. } = &group.kind else { return };
        let folder = folder.clone();
        for test in &told {
            // The process may have ended within the test.
            let Some(state) = test.state else { continue };
            let known = group.cases.iter().position(|c| c.path == test.path);
            let at = known.unwrap_or_else(|| {
                let top = group.cases.iter().find(|c| c.path == test.path[..1]);
                let (file, line) = top.map_or_else(Default::default, |c| (c.file.clone(), c.line));
                insert(&mut group.cases, Case::new(test.path.clone(), &file, line))
            });
            let below = |t: &&Told| t.path.len() > test.path.len() && t.path.starts_with(&test.path);
            let case = &mut group.cases[at];
            case.result(state);
            case.millis = test.millis;
            case.message = test.message.clone();
            case.failed_at = test.failed_at.clone().map(|(file, line)| {
                // Checks name files without their folder.
                (if file.starts_with('/') || folder.is_empty() { file } else { format!("{folder}/{file}") }, line)
            });
            // A test counts by its parts, unless it failed on its own.
            let failed = told.iter().filter(below).any(|t| t.state == Some(State::Failed));
            case.holds = told.iter().filter(below).count() > 0 && (state != State::Failed || failed);
        }
    }
}

impl Told {
    fn add(&mut self, line: &str) {
        let text = line.trim();
        let mut rest = text;
        if self.failed_at.is_none() {
            if let Some((file, number, message)) = check_place(text) {
                self.failed_at = Some((file.into(), number));
                rest = message;
            } else {
                self.failed_at = trace_place(line);
            }
        }
        if self.message.len() + rest.len() < LONGEST_MESSAGE && !(rest.is_empty() && self.message.is_empty()) {
            self.message.push_str(rest);
            self.message.push('\n');
        }
    }
}

/// "ok  \tpackage\t0.003s" or "FAIL\tpackage [build failed]"
fn package_end(line: &str) -> Option<&str> {
    let rest = line.strip_prefix("ok  \t").or_else(|| line.strip_prefix("FAIL\t"))?;
    rest.split(['\t', ' ']).next().filter(|p| !p.is_empty())
}

/// "average_test.go:7: average is 4"
fn check_place(text: &str) -> Option<(&str, u32, &str)> {
    let (file, rest) = text.split_once(".go:")?;
    let (number, message) = rest.split_once(':')?;
    let file = &text[..file.len() + 3];
    (!file.contains([' ', '/'])).then_some((file, number.parse().ok()?, message.trim_start()))
}

/// "\t/home/a/calc.go:7 +0x1d" in the trace of a panic
pub fn trace_place(line: &str) -> Option<(String, u32)> {
    let place = line.strip_prefix('\t')?.split(" +0x").next()?;
    let (file, number) = place.rsplit_once(':')?;
    let fits = file.starts_with('/') && file.ends_with(".go") && !file.starts_with(OWN);
    fits.then_some((file.into(), number.trim().parse().ok()?))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SOURCE: &str = "package calc\n\nfunc TestAdd(t *testing.T) {\n}\n\nconst x = `\nfunc TestNo(t *testing.T) {\n`\n\nfunc Testing(t *testing.T) {}\nfunc TestMain(m *testing.M) {}\nfunc FuzzParse(f *testing.F) {}\nfunc TestTable(tt *testing.T) {}\n";

    fn list() -> Tests {
        let package = |name: &str, folder: &str| Package { name: name.into(), folder: folder.into(), files: alloc::vec!["a.go".into(), "a_test.go".into()] };
        let all = [package("shop", ""), package("shop/calc", "calc")];
        Tests { groups: find("/p", &all, &|file| (file == "/p/calc/a_test.go").then(|| SOURCE.into())) }
    }

    fn follow(tests: &mut Tests, text: &str) -> usize {
        let mut follower = Follower::default();
        text.lines().map(|line| follower.line(tests, line)).sum()
    }

    #[test]
    fn finds_tests() {
        let tests = list();
        assert_eq!(tests.groups.len(), 1);
        let names: Vec<String> = tests.groups[0].cases.iter().map(|c| c.name()).collect();
        assert_eq!(names, ["TestAdd", "FuzzParse", "TestTable"]);
        assert_eq!((tests.groups[0].cases[0].file.as_str(), tests.groups[0].cases[0].line), ("/p/calc/a_test.go", 3));
    }

    const RUN: &str = "?   \tshop\t[no test files]\n=== RUN   TestAdd\nhello--- PASS: TestAdd (0.01s)\n=== RUN   TestTable\n=== RUN   TestTable/two_words\n    a_test.go:9: got 4\n        and more\n=== RUN   TestTable/b\n--- FAIL: TestTable (1.25s)\n    --- FAIL: TestTable/two_words (0.00s)\n    --- PASS: TestTable/b (0.00s)\nFAIL\nFAIL\tshop/calc\t0.003s\nFAIL\n";

    #[test]
    fn follows_a_run() {
        let mut tests = list();
        assert_eq!(follow(&mut tests, RUN), 4);
        let cases = &tests.groups[0].cases;
        let shown: Vec<_> = cases.iter().map(|c| (c.name(), c.state, c.holds)).collect();
        assert_eq!(shown, [
            ("TestAdd".into(), State::Passed, false),
            ("FuzzParse".into(), State::New, false),
            ("TestTable".into(), State::Failed, true),
            ("TestTable::two_words".into(), State::Failed, false),
            ("TestTable::b".into(), State::Passed, false),
        ]);
        assert_eq!(cases[2].millis, Some(1250));
        assert_eq!(cases[3].failed_at, Some(("calc/a_test.go".into(), 9)));
        assert_eq!(cases[3].message, "got 4\nand more\n");
        // A new look at the sources forgets no parts.
        let mut fresh = list().groups;
        keep_parts(&tests, &mut fresh);
        tests.replace(|k| matches!(k, Kind::Go { .. }), fresh);
        assert_eq!(tests.groups[0].cases.iter().map(|c| (c.name(), c.state, c.holds)).collect::<Vec<_>>(), shown);
    }

    #[test]
    fn follows_a_panic() {
        let mut tests = list();
        follow(&mut tests, "=== RUN   TestAdd\n--- FAIL: TestAdd (0.00s)\npanic: runtime error: index out of range [3] with length 2 [recovered]\n\ngoroutine 7 [running]:\npanic({0x1, 0x2})\n\t/opt/go/src/runtime/panic.go:860 +0x132\nshop/calc.Add(...)\n\t/home/a/calc/a.go:7 +0x1d\nFAIL\tshop/calc\t0.004s\n");
        let case = &tests.groups[0].cases[0];
        assert_eq!(case.failed_at, Some(("/home/a/calc/a.go".into(), 7)));
        assert!(case.message.starts_with("panic: runtime error: index"));
    }

    #[test]
    fn chooses_tests() {
        let mut tests = list();
        follow(&mut tests, RUN);
        let group = &tests.groups[0];
        assert_eq!(pattern(group, &[0]).unwrap(), "^TestAdd$");
        assert_eq!(pattern(group, &[3]).unwrap(), "^TestTable$/^two_words$");
        assert_eq!(pattern(group, &[0, 2, 3]).unwrap(), "^(TestAdd|TestTable)$");
        assert_eq!(pattern(group, &[0, 1, 2, 3, 4]), None);
        assert_eq!(quoted("a+b"), "a\\+b");
        assert_eq!((place(""), place("a/b")), (".".into(), "./a/b".into()));
    }
}
