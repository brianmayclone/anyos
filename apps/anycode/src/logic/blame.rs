//! Who wrote which line of a file, as Git tells it.
use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;

#[derive(Clone, Default, PartialEq, Debug)]
pub struct Commit {
    pub id: String,
    pub author: String,
    /// Seconds in the time of the author.
    pub time: i64,
    pub summary: String,
}

impl Commit {
    /// Changed, but in no commit yet.
    pub fn is_open(&self) -> bool {
        self.id.bytes().all(|b| b == b'0')
    }
}

#[derive(Default)]
pub struct Blame {
    commits: Vec<Commit>,
    /// The commit and the text of every line.
    lines: Vec<(usize, String)>,
    /// Lines at the start and at the end that are still as Git knows them,
    /// and how many there are now.
    front: usize,
    back: usize,
    total: usize,
}

impl Blame {
    /// Reads the answer to `blame --porcelain`. Empty for files that Git does
    /// not know.
    pub fn parse(output: &str) -> Self {
        let mut blame = Self::default();
        let mut known: BTreeMap<&str, usize> = BTreeMap::new();
        let mut now = None;
        for line in output.split('\n') {
            if let Some(text) = line.strip_prefix('\t') {
                if let Some(commit) = now {
                    blame.lines.push((commit, text.trim_end_matches('\r').into()));
                }
                continue;
            }
            let (word, rest) = line.split_once(' ').unwrap_or((line, ""));
            if word.len() >= 40 && word.bytes().all(|b| b.is_ascii_hexdigit()) {
                now = Some(*known.entry(word).or_insert_with(|| {
                    blame.commits.push(Commit { id: word.into(), ..Default::default() });
                    blame.commits.len() - 1
                }));
                continue;
            }
            let Some(commit) = now.and_then(|i| blame.commits.get_mut(i)) else { continue };
            match word {
                "author" => commit.author = rest.into(),
                "author-time" => commit.time += rest.parse::<i64>().unwrap_or(0),
                "author-tz" => commit.time += zone(rest),
                "summary" => commit.summary = rest.into(),
                _ => {}
            }
        }
        blame.total = blame.lines.len();
        blame.front = blame.total;
        blame
    }

    pub fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }

    /// Compares with the text in the editor, which may have changed since.
    pub fn compare(&mut self, text: &str) {
        let now: Vec<&str> = text.split('\n').map(|l| l.trim_end_matches('\r')).collect();
        let same = |(a, b): &(&(usize, String), &&str)| a.1 == **b;
        self.front = self.lines.iter().zip(&now).take_while(same).count();
        let rest = self.lines.len().min(now.len()) - self.front;
        // The empty line after the last one is none for Git.
        let end = usize::from(now.last() == Some(&"") && self.lines.last().is_some_and(|l| !l.1.is_empty()));
        self.total = now.len() - end;
        let new = now[..self.total].iter().rev();
        self.back = self.lines.iter().rev().zip(new).take(rest).take_while(same).count();
    }

    /// The commit of a line of the text compared last. None for a line that
    /// was written since.
    pub fn commit(&self, line: usize) -> Option<&Commit> {
        let old = if line < self.front {
            line
        } else if line < self.total && line >= self.total - self.back {
            line + self.lines.len() - self.total
        } else {
            return None;
        };
        self.commits.get(self.lines.get(old)?.0).filter(|c| !c.is_open())
    }
}

/// "+0130" in seconds.
fn zone(text: &str) -> i64 {
    let number: i64 = text.parse().unwrap_or(0);
    (number / 100 * 60 + number % 100) * 60
}

/// A list of changes that were set aside: how Git calls them, and the branch
/// with its last commit.
pub fn set_aside(output: &str) -> Vec<(String, String, i64)> {
    output
        .lines()
        .filter_map(|line| {
            let mut parts = line.splitn(3, '\t');
            let id = parts.next().filter(|id| id.starts_with("stash@{"))?;
            let seconds = parts.next()?.parse().ok()?;
            let text = parts.next()?;
            let text = text.strip_prefix("WIP on ").or_else(|| text.strip_prefix("On ")).unwrap_or(text);
            // "main: 1a2b3c4 Summary", the number says nothing.
            let label = match text.split_once(": ") {
                Some((branch, rest)) => match rest.split_once(' ') {
                    Some((id, summary)) if id.len() >= 7 && id.bytes().all(|b| b.is_ascii_hexdigit()) => {
                        alloc::format!("{branch}: {summary}")
                    }
                    _ => text.into(),
                },
                None => text.into(),
            };
            Some((id.into(), label, seconds))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    const A: &str = "4dae59442002f15fe909537f9b9b9e9fb5d19c73";
    const B: &str = "fe7086a49c7e8a85dfc1876a9fb31b7f698d8a4b";
    const NONE: &str = "0000000000000000000000000000000000000000";

    fn blame() -> Blame {
        Blame::parse(&alloc::format!(
            "warning: x\n{A} 1 1 2\nauthor Ada L\nauthor-mail <a@example.org>\nauthor-time 1000\nauthor-tz +0130\nsummary First one\n\
             filename a.c\n\tone\n{A} 2 2\n\ttwo\n{B} 3 3 1\nauthor Ben\nauthor-time 2000\nauthor-tz -0100\nsummary Next\n\tthree\n\
             {NONE} 4 4 1\nauthor Not Committed Yet\nauthor-time 1\nauthor-tz +0000\nsummary x\n\tfour\n"
        ))
    }

    #[test]
    fn lines_have_their_commit() {
        let blame = blame();
        let first = blame.commit(1).unwrap();
        assert_eq!((first.author.as_str(), first.time, first.summary.as_str()), ("Ada L", 1000 + 5400, "First one"));
        assert_eq!(blame.commit(2).map(|c| (c.id.as_str(), c.time)), Some((B, 2000 - 3600)));
        assert_eq!((blame.commit(3), blame.commit(4)), (None, None));
        assert!(Blame::parse("fatal: no such path 'x' in HEAD\n").is_empty());
    }

    #[test]
    fn a_changed_text_keeps_the_rest() {
        let mut blame = blame();
        let who = |b: &Blame, n: usize| b.commit(n).map(|c| c.author.clone());
        blame.compare("one\nnew\ntwo\nthree\nfour\n");
        assert_eq!([0, 1, 2, 3, 4, 5].map(|n| who(&blame, n).is_some()), [true, false, true, true, false, false]);
        assert_eq!(who(&blame, 3), Some("Ben".into()));
        blame.compare("three\nfour");
        assert_eq!([0, 1].map(|n| who(&blame, n)), [Some("Ben".into()), None]);
        blame.compare("");
        assert_eq!(who(&blame, 0), None);
        blame.compare("one\ntwo\nthree\nfour\n");
        assert_eq!(who(&blame, 0), Some("Ada L".into()));
    }

    #[test]
    fn what_was_set_aside_is_listed() {
        let list = set_aside("stash@{0}\t1000\tWIP on main: 1a2b3c4 Add a menu\nstash@{1}\t900\tOn fix/a: points 4\nfatal: x\n");
        assert_eq!(list[0], ("stash@{0}".into(), "main: Add a menu".into(), 1000));
        assert_eq!(list[1].1, "fix/a: points 4");
        assert_eq!(list.len(), 2);
    }
}
