//! Which lines the tests of a project reached.
use alloc::{collections::BTreeMap, string::String, vec::Vec};

/// How often every line ran that holds code.
pub type Lines = BTreeMap<u32, u64>;

#[derive(Default)]
pub struct Coverage {
    pub files: BTreeMap<String, Lines>,
}

/// Reached lines and all lines.
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct Share {
    pub reached: usize,
    pub all: usize,
}

impl Share {
    pub fn of(lines: &Lines) -> Self {
        Self { reached: lines.values().filter(|n| **n > 0).count(), all: lines.len() }
    }

    /// Rounded down, so that 100 means every line.
    pub fn percent(&self) -> usize {
        (self.reached * 100).checked_div(self.all).unwrap_or(0)
    }
}

impl Coverage {
    pub fn share(&self) -> Share {
        self.files.values().map(Share::of).fold(Share::default(), |a, b| Share { reached: a.reached + b.reached, all: a.all + b.all })
    }

    /// Several programs can hold the same line.
    pub fn add(&mut self, file: &str, line: u32, count: u64) {
        let lines = self.files.entry(file.into()).or_default();
        let known = lines.entry(line).or_insert(0);
        *known = known.saturating_add(count);
    }

    /// The report of `llvm-cov export --format=lcov`. `file` turns a path into
    /// one of anyOS, or drops it.
    pub fn read_lcov(&mut self, text: &str, file: &dyn Fn(&str) -> Option<String>) {
        let mut current = None;
        for line in text.lines() {
            if let Some(name) = line.strip_prefix("SF:") {
                current = file(name);
            } else if let (Some(name), Some((number, count))) = (&current, line.strip_prefix("DA:").and_then(|l| l.split_once(','))) {
                let count = count.split(',').next().unwrap_or("");
                if let (Ok(number), Ok(count)) = (number.parse(), count.parse()) {
                    self.add(name, number, count);
                }
            }
        }
    }

    /// The listings of `gcov --stdout`.
    pub fn read_gcov(&mut self, text: &str, file: &dyn Fn(&str) -> Option<String>) {
        let mut current = None;
        for line in text.lines() {
            let mut fields = line.splitn(3, ':');
            let (Some(count), Some(number), Some(rest)) = (fields.next(), fields.next(), fields.next()) else { continue };
            let Ok(number) = number.trim().parse::<u32>() else { continue };
            if number == 0 {
                if let Some(name) = rest.strip_prefix("Source:") {
                    current = file(name);
                }
                continue;
            }
            // A star marks a line of which some part never ran.
            let count = match count.trim().trim_end_matches('*') {
                "-" => continue,
                "#####" | "=====" => 0,
                n => match n.parse() {
                    Ok(n) => n,
                    Err(_) => continue,
                },
            };
            if let Some(name) = &current {
                self.add(name, number, count);
            }
        }
    }
}

impl Coverage {
    /// The report of JaCoCo. `file` gets "package/Name.java".
    pub fn read_jacoco(&mut self, text: &str, file: &dyn Fn(&str) -> Option<String>) {
        // The reader knows no document types.
        let start = text.find("<report").unwrap_or(text.len());
        let Ok(document) = anyos_std::xml::Document::parse(&text[start..]) else { return };
        for package in document.root.children_named("package") {
            let folder = package.attr("name").unwrap_or("");
            for source in package.children_named("sourcefile") {
                let name = source.attr("name").unwrap_or("");
                let place = if folder.is_empty() { String::from(name) } else { alloc::format!("{folder}/{name}") };
                let Some(name) = file(&place) else { continue };
                for line in source.children_named("line") {
                    let number = |key| line.attr(key).and_then(|n| n.parse::<u32>().ok());
                    if let (Some(line), Some(reached)) = (number("nr"), number("ci")) {
                        self.add(&name, line, reached.min(1).into());
                    }
                }
            }
        }
    }

    /// The profile of `go test`: "package/file.go:3.20,5.2 1 4", from line 3 to
    /// 5. Blocks can meet in a line, which then counts as reached.
    pub fn read_go(&mut self, text: &str, file: &dyn Fn(&str) -> Option<String>) {
        for line in text.lines() {
            let Some((name, rest)) = line.rsplit_once(':') else { continue };
            let mut words = rest.split(' ');
            let Some((from, to)) = words.next().and_then(|place| place.split_once(',')) else { continue };
            let number = |place: &str| place.split('.').next()?.parse::<u32>().ok();
            let (Some(from), Some(to)) = (number(from), number(to)) else { continue };
            let Some(count) = words.nth(1).and_then(|n| n.parse().ok()) else { continue };
            // Nobody writes longer blocks. A damaged file must not take forever.
            if let Some(name) = file(name).filter(|_| to.saturating_sub(from) < 10_000) {
                (from..=to).for_each(|line| self.add(&name, line, count));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_lcov() {
        let mut c = Coverage::default();
        let text = "SF:/r/src/lib.rs\nFN:1,x\nDA:1,2\nDA:3,0\nLF:2\nend_of_record\nSF:/usr/x.rs\nDA:1,1\nend_of_record\nSF:/r/src/lib.rs\nDA:3,1\nDA:4,0\n";
        c.read_lcov(text, &|f| f.strip_prefix("/r/").map(Into::into));
        assert_eq!(c.files.len(), 1);
        assert_eq!(c.files["src/lib.rs"], Lines::from([(1, 2), (3, 1), (4, 0)]));
        assert_eq!((c.share(), c.share().percent()), (Share { reached: 2, all: 3 }, 66));
    }

    #[test]
    fn reads_the_report_of_jacoco() {
        let mut c = Coverage::default();
        let text = r#"<?xml version="1.0"?><!DOCTYPE report PUBLIC "-//JACOCO//DTD Report 1.1//EN" "report.dtd"><report name="x"><sessioninfo id="a"/><package name="app"><class name="app/Main"/><sourcefile name="Main.java"><line nr="3" mi="0" ci="4" mb="0" cb="0"/><line nr="5" mi="2" ci="0" mb="0" cb="0"/><counter type="LINE" missed="1" covered="1"/></sourcefile></package></report>"#;
        c.read_jacoco(text, &|f| Some(f.into()));
        assert_eq!(c.files["app/Main.java"], Lines::from([(3, 1), (5, 0)]));
    }

    #[test]
    fn reads_the_profile_of_go() {
        let mut c = Coverage::default();
        let text = "mode: set\nshop/calc/a.go:3.24,4.12 1 1\nshop/calc/a.go:4.12,6.3 1 0\nshop/calc/a.go:7.2,7.10 1 1\nother/x.go:1.1,2.2 1 1\n";
        c.read_go(text, &|f| f.strip_prefix("shop/").map(Into::into));
        assert_eq!(c.files.len(), 1);
        assert_eq!(c.files["calc/a.go"], Lines::from([(3, 1), (4, 1), (5, 0), (6, 0), (7, 1)]));
    }

    #[test]
    fn reads_gcov() {
        let mut c = Coverage::default();
        let text = "        -:    0:Source:a.c\n        -:    0:Runs:1\n        -:    1:#include <stdio.h>\n        1:    2:int main() {\n       3*:    3:  if (c) a ? b : c;\n    #####:    4:    puts(\"no\");\n        -:    5:}\n------------------\nx:\n";
        c.read_gcov(text, &|f| Some(f.into()));
        assert_eq!(c.files["a.c"], Lines::from([(2, 1), (3, 3), (4, 0)]));
        assert_eq!(Coverage::default().share().percent(), 0);
    }
}
