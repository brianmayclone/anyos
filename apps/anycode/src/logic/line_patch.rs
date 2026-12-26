//! A patch for Git that changes one place of a file.
use super::line_diff::Change;
use alloc::{format, string::String, vec::Vec};

/// Unchanged lines around the place, by which Git finds it.
const AROUND: usize = 3;

/// The text with these lines at the place of others. Line ends stay as they
/// are in the text.
fn changed(text: &str, change: &Change, lines: &[String]) -> String {
    let old: Vec<&str> = text.split('\n').collect();
    let end = if old.len() > 1 && old[0].ends_with('\r') { "\r" } else { "" };
    let last = change.old.end == old.len();
    let mut all: Vec<String> = old[..change.old.start].iter().map(|l| String::from(*l)).collect();
    // Nothing follows on the last line, so it has no line end.
    if change.old.start == old.len() {
        if let Some(line) = all.last_mut().filter(|l| !l.ends_with('\r')) {
            line.push_str(end);
        }
    }
    all.extend(lines.iter().enumerate().map(|(i, l)| format!("{l}{}", if last && i + 1 == lines.len() { "" } else { end })));
    if last && lines.is_empty() {
        if let Some(line) = all.last_mut().filter(|l| l.ends_with('\r')) {
            line.pop();
        }
    }
    all.extend(old[change.old.end..].iter().map(|l| String::from(*l)));
    all.join("\n")
}

/// Puts `lines` where the text has the old side of the change. None if that
/// makes no difference.
pub fn patch(name: &str, text: &str, change: &Change, lines: &[String]) -> Option<String> {
    let new = changed(text, change, lines);
    let (a, b): (Vec<&str>, Vec<&str>) = (text.split_inclusive('\n').collect(), new.split_inclusive('\n').collect());
    let front = a.iter().zip(&b).take_while(|(a, b)| a == b).count();
    let rest = a.len().min(b.len()) - front;
    let back = a.iter().rev().zip(b.iter().rev()).take(rest).take_while(|(a, b)| a == b).count();
    let (gone, come) = (&a[front..a.len() - back], &b[front..b.len() - back]);
    if gone.is_empty() && come.is_empty() {
        return None;
    }
    let before = &a[front.saturating_sub(AROUND)..front];
    let after = &a[a.len() - back..(a.len() - back + AROUND).min(a.len())];
    let same = before.len() + after.len();
    // An empty side is named by the line before it.
    let side = |count: usize| format!("{},{count}", front - before.len() + usize::from(count > 0));
    let mut patch = format!("--- a/{name}\n+++ b/{name}\n@@ -{} +{} @@\n", side(same + gone.len()), side(same + come.len()));
    for (mark, lines) in [(' ', before), ('-', gone), ('+', come), (' ', after)] {
        for line in lines {
            patch.push(mark);
            patch.push_str(line);
            if !line.ends_with('\n') {
                patch.push_str("\n\\ No newline at end of file\n");
            }
        }
    }
    Some(patch)
}

#[cfg(test)]
mod tests {
    use super::super::line_diff;
    use super::*;
    use std::process::Command;

    fn git(folder: &std::path::Path, args: &[&str]) -> std::process::Output {
        let none = "/dev/null";
        Command::new("git").current_dir(folder).env("GIT_CONFIG_GLOBAL", none).env("GIT_CONFIG_SYSTEM", none).args(args).output().unwrap()
    }

    /// Git takes every single change of any two texts, and all of them
    /// together give the new text.
    #[test]
    fn git_takes_every_place() {
        let folder = std::env::temp_dir().join(std::format!("anycode-patch-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        assert!(git(&folder, &["init", "-q"]).status.success());
        let mut seed = 11u32;
        let mut next = |n: u32| {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
            (seed >> 16) % n
        };
        for round in 0..60 {
            let end = if round % 3 == 0 { "\r\n" } else { "\n" };
            let text = |next: &mut dyn FnMut(u32) -> u32| {
                let lines: Vec<String> = (0..next(9)).map(|_| format!("line {}", next(4))).collect();
                let mut text = lines.join(end);
                if next(3) > 0 && !text.is_empty() {
                    text.push_str(end);
                }
                text
            };
            let (mut index, wanted) = (text(&mut next), text(&mut next));
            std::fs::write(folder.join("a.txt"), &index).unwrap();
            assert!(git(&folder, &["add", "a.txt"]).status.success());
            let new = line_diff::lines(&wanted);
            for _ in 0..40 {
                let changes = line_diff::compare(&line_diff::lines(&index), &new);
                let Some(change) = changes.get(next(changes.len().max(1) as u32) as usize) else { break };
                let expected = changed(&index, change, &new[change.new.clone()]);
                let patch = patch("a.txt", &index, change, &new[change.new.clone()]).unwrap();
                std::fs::write(folder.join("patch"), &patch).unwrap();
                let done = git(&folder, &["apply", "--cached", "--whitespace=nowarn", "patch"]);
                assert!(done.status.success(), "{index:?}\n{patch}\n{}", String::from_utf8_lossy(&done.stderr));
                index = String::from_utf8(git(&folder, &["show", ":a.txt"]).stdout).unwrap();
                assert_eq!(index, expected);
            }
            assert_eq!(line_diff::lines(&index), new, "{wanted:?}");
        }
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
