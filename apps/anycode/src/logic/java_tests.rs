//! JUnit tests of Java projects: found in the sources, chosen for the build and
//! read from the reports that it writes. Nothing here touches the window or
//! the system.
use alloc::{format, string::String, vec::Vec};
use anyos_std::xml;

use super::java::Source;
use super::test_list::{Case, Group, Kind, State, Tests};

const LONGEST_MESSAGE: usize = 16 * 1024;
/// Most characters for the choice of tests in a command.
const LONGEST_CHOICE: usize = 110;

// ── Finding ────────────────────────────────────────────────────

/// Marks of methods that JUnit runs.
const MARKS: [&str; 5] = ["Test", "ParameterizedTest", "RepeatedTest", "TestFactory", "TestTemplate"];

/// "@Test(x) void add() {" without the marks at its start. Tells whether one of
/// them stands for a test.
fn without_marks(mut line: &str) -> (&str, bool) {
    let mut test = false;
    while let Some(rest) = line.strip_prefix('@') {
        let end = rest.find(|c: char| !c.is_alphanumeric() && c != '_' && c != '.').unwrap_or(rest.len());
        let name = rest[..end].rsplit('.').next().unwrap_or("");
        test |= MARKS.contains(&name);
        line = &rest[end..];
        if line.starts_with('(') {
            // Texts inside may hold brackets.
            let (mut depth, mut quoted, mut escaped) = (0, false, false);
            let close = line.char_indices().find(|(_, c)| {
                match c {
                    _ if escaped => escaped = false,
                    '\\' => escaped = true,
                    '"' => quoted = !quoted,
                    '(' if !quoted => depth += 1,
                    ')' if !quoted => depth -= 1,
                    _ => {}
                }
                depth == 0
            });
            line = close.map_or("", |(at, _)| &line[at + 1..]);
        }
        line = line.trim_start();
    }
    (line, test)
}

/// Brackets outside of texts and comments.
fn depth_change(line: &str) -> i32 {
    let (mut change, mut quote, mut escaped, mut last) = (0, None, false, ' ');
    for c in line.chars() {
        match c {
            _ if escaped => escaped = false,
            '\\' if quote.is_some() => escaped = true,
            '"' | '\'' if quote == Some(c) => quote = None,
            '"' | '\'' if quote.is_none() => quote = Some(c),
            '/' if last == '/' && quote.is_none() => break,
            '{' if quote.is_none() => change += 1,
            '}' if quote.is_none() => change -= 1,
            _ => {}
        }
        last = c;
    }
    change
}

fn word_after<'a>(line: &'a str, start: &str) -> Option<&'a str> {
    let at = line.match_indices(start).map(|m| m.0).find(|at| *at == 0 || line[..*at].ends_with(' '))?;
    let rest = &line[at + start.len()..];
    let name = &rest[..rest.find(|c: char| !c.is_alphanumeric() && c != '_').unwrap_or(rest.len())];
    (!name.is_empty()).then_some(name)
}

fn tests_in(text: &str, file: &str, cases: &mut Vec<Case>) {
    let (mut comment, mut quoted, mut marked) = (false, false, false);
    let mut depth = 0;
    // Classes around the line and how deep they lie. The first is the file's.
    let mut classes: Vec<(i32, String)> = Vec::new();
    for (number, line) in text.lines().enumerate() {
        let line = line.trim();
        if comment || !quoted && line.starts_with("/*") {
            comment = !line.contains("*/");
            continue;
        }
        let was_quoted = quoted;
        // Texts over several lines.
        quoted ^= line.matches("\"\"\"").count() % 2 == 1;
        if was_quoted || line.is_empty() || line.starts_with("//") {
            continue;
        }
        let (rest, test) = without_marks(line);
        marked |= test;
        if rest.is_empty() {
            continue;
        }
        if let Some(name) = word_after(rest, "class ") {
            classes.push((depth, name.into()));
            marked = false;
        } else if marked {
            if let Some((before, _)) = rest.split_once('(') {
                let name = before.rsplit(' ').next().unwrap_or("").trim();
                if !name.is_empty() && before.contains(' ') {
                    let path = classes.iter().skip(1).map(|c| c.1.clone()).chain([name.into()]).collect();
                    cases.push(Case::new(path, file, number as u32 + 1));
                }
                marked = false;
            }
        }
        depth += depth_change(rest);
        // The bracket of a class may stand in the next line.
        if line.contains('}') {
            classes.retain(|c| c.0 < depth);
        }
    }
}

/// One group for every class with tests.
pub fn find(sources: &[Source], read: super::java::Read) -> Vec<Group> {
    let mut groups = Vec::new();
    for source in sources {
        let mut cases = Vec::new();
        if let Some(text) = read(&source.file) {
            tests_in(&text, &source.file, &mut cases);
        }
        if !cases.is_empty() {
            let kind = Kind::Java { module: source.module.clone(), class: source.class.clone() };
            groups.push(Group { title: source.class.clone(), kind, cases });
        }
    }
    groups
}

/// Values that tests ran with only show up while they run. They stay in the
/// list as long as their test exists.
pub fn keep_parts(old: &Tests, new: &mut [Group]) {
    for group in new.iter_mut() {
        let Some(before) = old.groups.iter().find(|g| g.kind == group.kind) else { continue };
        for case in &before.cases {
            let Some((part, above)) = case.path.split_last().filter(|(part, _)| is_part(part)) else { continue };
            let Some(top) = group.cases.iter_mut().find(|c| c.path == above) else { continue };
            let (file, line) = (top.file.clone(), top.line);
            top.holds = true;
            let path = above.iter().chain([part]).cloned().collect();
            super::go_tests::insert(&mut group.cases, Case::new(path, &file, line));
        }
    }
}

// ── Choosing ───────────────────────────────────────────────────

/// How Maven and our script choose these tests of a class. Parts of a test cannot be chosen
/// on their own.
pub fn choice(group: &Group, chosen: &[usize]) -> Option<String> {
    let Kind::Java { class, .. } = &group.kind else { return None };
    let top = |case: &Case| case.path.iter().take_while(|p| !is_part(p)).cloned().collect::<Vec<_>>();
    let mut names: Vec<(String, Vec<String>)> = Vec::new();
    for case in chosen.iter().filter_map(|c| group.cases.get(*c)) {
        let mut path = top(case);
        let Some(method) = path.pop() else { continue };
        path.insert(0, class.clone());
        let owner = path.join("$");
        match names.iter_mut().find(|n| n.0 == owner) {
            Some(known) if !known.1.contains(&method) => known.1.push(method),
            Some(_) => {}
            None => names.push((owner, alloc::vec![method])),
        }
    }
    let names: Vec<String> = names.iter().map(|(owner, methods)| format!("{owner}#{}", methods.join("+"))).collect();
    (!names.is_empty()).then(|| names.join(","))
}

/// The option for all chosen tests, or None if everything has to run because
/// the choice is too long for a command.
pub fn option(groups: &[(&Group, &[usize])]) -> Option<String> {
    let exact = groups.iter().map(|(group, chosen)| choice(group, chosen)).collect::<Option<Vec<_>>>()?.join(",");
    let classes = || groups.iter().filter_map(|(g, _)| match &g.kind {
        // The classes inside have names of their own.
        Kind::Java { class, .. } => Some(format!("{class}*")),
        _ => None,
    }).collect::<Vec<_>>().join(",");
    let text = if exact.len() <= LONGEST_CHOICE { exact } else { classes() };
    (!text.is_empty() && text.len() <= LONGEST_CHOICE).then(|| format!("-Dtest={text}"))
}

/// "[2] Milk" is one of the values that a test ran with.
fn is_part(name: &str) -> bool {
    name.starts_with('[')
}

// ── Reading ────────────────────────────────────────────────────

/// "prices(String)[2]" becomes "prices" and "[2]".
fn split_name(name: &str) -> (&str, Option<&str>) {
    let method = name.find(['(', '[', '{']).map_or(name, |at| &name[..at]);
    let part = name.rfind('[').filter(|_| name.ends_with(']') && method.len() < name.len()).map(|at| &name[at..]);
    (method, part)
}

/// Reads one report. `place` finds the source of a class in a trace. Tells how
/// many tests ran.
pub fn report(tests: &mut Tests, module: &str, text: &str, place: &dyn Fn(&str, &str) -> Option<String>) -> usize {
    let Ok(document) = xml::Document::parse(text) else { return 0 };
    let mut count = 0;
    for result in document.root.children_named("testcase") {
        let (Some(name), Some(owner)) = (result.attr("name"), result.attr("classname")) else { continue };
        let mut owners = owner.split('$').map(String::from);
        let class = owners.next().unwrap_or_default();
        let kind = Kind::Java { module: module.into(), class };
        let Some(group) = tests.groups.iter_mut().find(|g| g.kind == kind) else { continue };
        let (method, part) = split_name(name);
        let mut path: Vec<String> = owners.chain([method.into()]).collect();
        let Some(top) = group.cases.iter().position(|c| c.path == path) else { continue };
        let mut at = top;
        if let Some(part) = part {
            path.push(part.into());
            at = group.cases.iter().position(|c| c.path == path).unwrap_or_else(|| {
                let (file, line) = (group.cases[top].file.clone(), group.cases[top].line);
                super::go_tests::insert(&mut group.cases, Case::new(path, &file, line))
            });
        }
        let problem = result.child("failure").or_else(|| result.child("error"));
        let state = match problem {
            Some(_) => State::Failed,
            None if result.child("skipped").is_some() => State::Skipped,
            None => State::Passed,
        };
        let case = &mut group.cases[at];
        case.result(state);
        case.millis = result.attr("time").and_then(|t| super::test_list::millis(&t.replace(',', "")));
        if let Some(problem) = problem {
            let trace = problem.text_content();
            case.message = message(problem.attr("message"), &trace, place);
            case.failed_at = trace.lines().filter_map(super::java::trace_place).find_map(|(class, file, line)| Some((place(class, file)?, line)));
        } else if let Some(reason) = result.child("skipped").and_then(|s| s.attr("message")) {
            case.message = reason.into();
        }
        if part.is_some() {
            // The test itself counts by its parts.
            let below = group.cases[top + 1..].iter().take_while(|c| c.path.starts_with(&group.cases[top].path));
            let worst = below.map(|c| c.state).fold(State::Passed, State::max);
            group.cases[top].result(worst);
            group.cases[top].holds = true;
        }
        count += 1;
    }
    count
}

/// What went wrong and the lines of the project that led there.
fn message(said: Option<&str>, trace: &str, place: &dyn Fn(&str, &str) -> Option<String>) -> String {
    let first = trace.lines().next().unwrap_or("").trim();
    let kind = first.split(':').next().unwrap_or("").rsplit('.').next().unwrap_or("");
    let mut text = match said {
        // Everybody knows that a check failed.
        Some(said) if kind.starts_with("Assertion") => String::from(said),
        Some(said) => format!("{kind}: {said}"),
        None => String::from(first),
    };
    let own = trace.lines().filter(|line| super::java::trace_place(line).is_some_and(|(class, file, _)| place(class, file).is_some()));
    for line in own {
        text.push('\n');
        text.push_str(line.trim());
    }
    let mut end = text.len().min(LONGEST_MESSAGE);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    text.truncate(end);
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    const SOURCE: &str = r#"package shop;

/** @Test void no() {} */
class ShopTest {
    @ParameterizedTest(name = "a) b")
    @ValueSource(strings = {"Tea", "Milk (fat)"})
    void prices(String name) {
        String s = "}";
    }

    @Test void again() {}

    @Test
    @DisplayName("a nice name")
    public void named()
    {
    }

    void helper() {}

    // @Test
    void not() {}

    String text = """
        @Test void quoted() {
        """;

    @Nested
    class Empty {
        @org.junit.jupiter.api.Test
        void nothing() {}
    }

    @Test void last() {}
}
"#;

    fn list() -> Tests {
        let source = Source { file: "/p/core/ShopTest.java".into(), class: "shop.ShopTest".into(), module: "core".into() };
        Tests { groups: find(&[source], &|_| Some(SOURCE.into())) }
    }

    const REPORT: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<testsuite name="shop.ShopTest" time="0.121" tests="7">
  <properties><property name="a" value="b"/></properties>
  <testcase name="prices(String)[1]" classname="shop.ShopTest" time="0.047"><system-out><![CDATA[asks
]]></system-out></testcase>
  <testcase name="prices(String)[2]" classname="shop.ShopTest" time="1,234.006">
    <error message="It &quot;is&quot; null" type="java.lang.NullPointerException"><![CDATA[java.lang.NullPointerException: It "is" null
	at java.base/java.util.Map.get(Map.java:3)
	at shop.Shop.price(Shop.java:10)
	at shop.ShopTest.prices(ShopTest.java:14)
]]></error>
  </testcase>
  <testcase name="again" classname="shop.ShopTest" time="0.0"><skipped message="later"/></testcase>
  <testcase name="nothing" classname="shop.ShopTest$Empty" time="0.002">
    <failure message="expected: &lt;true&gt;" type="org.opentest4j.AssertionFailedError"><![CDATA[org.opentest4j.AssertionFailedError: x
	at org.junit.jupiter.api.Assertions.assertTrue(Assertions.java:232)
	at shop.ShopTest$Empty.nothing(ShopTest.java:32)
]]></failure>
  </testcase>
  <testcase name="gone" classname="shop.ShopTest" time="0.1"/>
</testsuite>"#;

    fn place(class: &str, file: &str) -> Option<String> {
        class.starts_with("shop.").then(|| format!("/p/{file}"))
    }

    #[test]
    fn finds_tests() {
        let tests = list();
        let found: Vec<_> = tests.groups[0].cases.iter().map(|c| (c.name(), c.line)).collect();
        assert_eq!(found, [("prices".into(), 7), ("again".into(), 11), ("named".into(), 15), ("Empty::nothing".into(), 31), ("last".into(), 34)]);
    }

    #[test]
    fn reads_reports() {
        let mut tests = list();
        assert_eq!(report(&mut tests, "core", REPORT, &place), 4);
        assert_eq!(report(&mut tests, "other", REPORT, &place), 0);
        let cases = &tests.groups[0].cases;
        let shown: Vec<_> = cases.iter().map(|c| (c.name(), c.state, c.holds)).collect();
        assert_eq!(shown[..4], [
            ("prices".into(), State::Failed, true),
            ("prices::[1]".into(), State::Passed, false),
            ("prices::[2]".into(), State::Failed, false),
            ("again".into(), State::Skipped, false),
        ]);
        assert_eq!(cases[2].message, "NullPointerException: It \"is\" null\nat shop.Shop.price(Shop.java:10)\nat shop.ShopTest.prices(ShopTest.java:14)");
        assert_eq!((cases[2].failed_at.clone(), cases[2].millis), (Some(("/p/Shop.java".into(), 10)), Some(1_234_006)));
        assert_eq!(cases[5].message, "expected: <true>\nat shop.ShopTest$Empty.nothing(ShopTest.java:32)");
        // A new look at the sources forgets no parts.
        let mut fresh = list().groups;
        keep_parts(&tests, &mut fresh);
        tests.replace(|k| matches!(k, Kind::Java { .. }), fresh);
        assert_eq!(tests.groups[0].cases.iter().map(|c| (c.name(), c.state, c.holds)).collect::<Vec<_>>(), shown);
    }

    #[test]
    fn chooses_tests() {
        let mut tests = list();
        report(&mut tests, "core", REPORT, &place);
        let group = &tests.groups[0];
        assert_eq!(choice(group, &[2]).unwrap(), "shop.ShopTest#prices");
        assert_eq!(choice(group, &[0, 1, 2, 3, 5]).unwrap(), "shop.ShopTest#prices+again,shop.ShopTest$Empty#nothing");
        assert_eq!(option(&[(group, &[3])]).unwrap(), "-Dtest=shop.ShopTest#again");
        let many: Vec<(&Group, &[usize])> = (0..5).map(|_| (group, &[0usize, 3][..])).collect();
        assert_eq!(option(&many).unwrap().matches("shop.ShopTest*").count(), 5);
        assert_eq!(option(&many.repeat(5)), None);
    }
}
