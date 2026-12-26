//! Which lines differ between two texts.
use alloc::{string::String, vec, vec::Vec};
use core::ops::Range;

/// More differences than this are taken as one large one.
const MOST: usize = 600;

/// Lines of the old text that others stand for now. One side can be empty.
#[derive(Clone, Debug, PartialEq)]
pub struct Change {
    pub old: Range<usize>,
    pub new: Range<usize>,
}

pub fn lines(text: &str) -> Vec<String> {
    text.split('\n').map(|l| l.trim_end_matches('\r').into()).collect()
}

/// Where a line of the old text is in the new one. In a changed part it is the
/// line that differs only in its blanks, or else the one at the same place.
pub fn follow(old: &[String], new: &[String], changes: &[Change], line: usize) -> usize {
    let Some(change) = changes.iter().rev().find(|c| c.old.start <= line) else { return line };
    if line >= change.old.end {
        return line - change.old.end + change.new.end;
    }
    let bare = |l: &String| l.split_whitespace().collect::<String>();
    let own = bare(&old[line]);
    let same = change.new.clone().filter(|n| !own.is_empty() && bare(&new[*n]) == own);
    let at = change.new.start + line - change.old.start;
    same.min_by_key(|n| n.abs_diff(at)).unwrap_or(at.min(change.new.end.max(change.new.start + 1) - 1))
}

/// The changes from top to bottom. The search is that of Myers.
pub fn compare(old: &[String], new: &[String]) -> Vec<Change> {
    let front = old.iter().zip(new).take_while(|(a, b)| a == b).count();
    let rest = old.len().min(new.len()) - front;
    let back = old.iter().rev().zip(new.iter().rev()).take(rest).take_while(|(a, b)| a == b).count();
    let (a, b) = (&old[front..old.len() - back], &new[front..new.len() - back]);
    let whole = Change { old: front..front + a.len(), new: front..front + b.len() };
    if a.is_empty() && b.is_empty() {
        return Vec::new();
    }
    if a.is_empty() || b.is_empty() {
        return vec![whole];
    }
    let Some(steps) = search(a, b) else { return vec![whole] };
    let mut changes: Vec<Change> = Vec::new();
    for (x, y, from_old) in steps {
        let (x, y) = (x + front, y + front);
        let (dx, dy) = (usize::from(from_old), usize::from(!from_old));
        match changes.last_mut() {
            Some(last) if last.old.end == x && last.new.end == y => {
                last.old.end += dx;
                last.new.end += dy;
            }
            _ => changes.push(Change { old: x..x + dx, new: y..y + dy }),
        }
    }
    changes
}

/// Every line that goes (true) or comes, with the place before it.
fn search(a: &[String], b: &[String]) -> Option<Vec<(usize, usize, bool)>> {
    let most = MOST.min(a.len() + b.len());
    let middle = most as isize + 1;
    let mut far = vec![0usize; 2 * most + 3];
    let mut trace: Vec<Vec<usize>> = Vec::new();
    let at = |k: isize| (k + middle) as usize;
    'search: {
        for d in 0..=most as isize {
            trace.push(far[at(-d - 1)..=at(d + 1)].to_vec());
            for k in (-d..=d).step_by(2) {
                let down = k == -d || (k != d && far[at(k - 1)] < far[at(k + 1)]);
                let mut x = if down { far[at(k + 1)] } else { far[at(k - 1)] + 1 };
                let mut y = (x as isize - k) as usize;
                while x < a.len() && y < b.len() && a[x] == b[y] {
                    x += 1;
                    y += 1;
                }
                far[at(k)] = x;
                if x >= a.len() && y >= b.len() {
                    break 'search;
                }
            }
        }
        return None;
    }
    let (mut x, mut y) = (a.len() as isize, b.len() as isize);
    let mut steps = Vec::new();
    for d in (1..trace.len() as isize).rev() {
        // The part of `far` before this round, from -d - 1 on.
        let far = |k: isize| trace[d as usize][(k + d + 1) as usize] as isize;
        let k = x - y;
        let down = k == -d || (k != d && far(k - 1) < far(k + 1));
        let before = if down { k + 1 } else { k - 1 };
        x = far(before);
        y = x - before;
        steps.push((x as usize, y as usize, !down));
    }
    steps.reverse();
    Some(steps)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(old: &str, new: &str) -> Vec<Change> {
        let (a, b) = (lines(old), lines(new));
        let changes = compare(&a, &b);
        // Applying them has to give the new text.
        let mut made = Vec::new();
        let mut at = 0;
        for c in &changes {
            made.extend_from_slice(&a[at..c.old.start]);
            assert_eq!(made.len(), c.new.start);
            made.extend_from_slice(&b[c.new.clone()]);
            at = c.old.end;
        }
        made.extend_from_slice(&a[at..]);
        assert_eq!(made, b);
        changes
    }

    #[test]
    fn finds_single_places() {
        assert!(check("a\nb", "a\r\nb").is_empty());
        assert_eq!(check("a\nb\nc\nd\ne", "a\nB\nc\nd\nnew\ne"), [Change { old: 1..2, new: 1..2 }, Change { old: 4..4, new: 4..5 }]);
        assert_eq!(check("a\nb\nc", "a\nc"), [Change { old: 1..2, new: 1..1 }]);
        assert_eq!(check("", "x\ny"), [Change { old: 0..1, new: 0..2 }]);
    }

    #[test]
    fn any_two_texts() {
        let mut seed = 7u32;
        let mut next = |n: u32| {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
            (seed >> 16) % n
        };
        for _ in 0..500 {
            let mut text = |n| (0..next(n)).map(|_| ["a", "b", "c", ""][next(4) as usize]).collect::<Vec<_>>().join("\n");
            check(&text(14), &text(14));
        }
        let many = |c: char| (0..2000).map(|i| alloc::format!("{c}{i}")).collect::<Vec<_>>().join("\n");
        assert_eq!(check(&many('a'), &many('b')).len(), 1);
    }

    #[test]
    fn lines_are_found_again() {
        let old = lines("a {\n    x;\n    if(y){z;}\n    end;\n}\nb;\n");
        let new = lines("a {\n  x;\n  if (y) {\n    z;\n  }\n  end;\n}\nb;\n");
        let changes = compare(&old, &new);
        let to: Vec<usize> = (0..old.len()).map(|l| follow(&old, &new, &changes, l)).collect();
        assert_eq!(to, [0, 1, 2, 5, 6, 7, 8]);
        // Everything gone.
        let gone = lines("");
        assert_eq!(follow(&old, &gone, &compare(&old, &gone), 3), 0);
    }
}
