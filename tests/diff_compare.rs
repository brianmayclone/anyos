//! rustc --edition 2021 --test tests/diff_compare.rs -o build/diff-compare && build/diff-compare
//! The comparison of the Diff program: complete, in order, and within bounds.
extern crate alloc;
#[path = "../apps/diff/src/compare.rs"]
mod compare;

use compare::{build_diff_lines, compute_edit_script, extract_hunks, DiffKind, EditOp};

fn lines(text: &str) -> Vec<String> {
    text.chars().map(String::from).collect()
}

/// Repeatable numbers without a crate
fn random(seed: &mut u32, below: u32) -> u32 {
    *seed ^= *seed << 13;
    *seed ^= *seed >> 17;
    *seed ^= *seed << 5;
    *seed % below
}

/// Every line of both files is there once and in order. Returns the differences.
fn check(left: &[String], right: &[String]) -> usize {
    let ops = compute_edit_script(left, right);
    let (mut x, mut y, mut changes) = (0, 0, 0);
    for op in &ops {
        match *op {
            EditOp::Equal(l, r) => {
                assert_eq!((l, r), (x, y));
                assert_eq!(left[l], right[r]);
                x += 1;
                y += 1;
            }
            EditOp::Delete(l) => {
                assert_eq!(l, x);
                x += 1;
                changes += 1;
            }
            EditOp::Insert(r) => {
                assert_eq!(r, y);
                y += 1;
                changes += 1;
            }
        }
    }
    assert_eq!((x, y), (left.len(), right.len()));
    let shown = build_diff_lines(&ops, left, right);
    assert!(shown.iter().filter_map(|l| l.left_idx).eq(0..left.len()));
    assert!(shown.iter().filter_map(|l| l.right_idx).eq(0..right.len()));
    assert!(shown.iter().all(|l| (l.kind == DiffKind::Equal) <= (l.left_idx.is_some() && l.right_idx.is_some())));
    changes
}

#[test]
fn finds_the_shortest_way() {
    assert_eq!(check(&[], &[]), 0);
    assert_eq!(check(&lines("abc"), &[]), 3);
    assert_eq!(check(&[], &lines("abc")), 3);
    assert_eq!(check(&lines("abcabba"), &lines("cbabac")), 5);
    assert_eq!(check(&lines("same"), &lines("same")), 0);
}

#[test]
fn keeps_every_line_of_random_files() {
    let mut seed = 1;
    for _ in 0..3000 {
        let mut file = || (0..random(&mut seed, 14)).map(|_| random(&mut seed, 4).to_string()).collect::<Vec<_>>();
        let (left, right) = (file(), file());
        // The longest common part, counted the slow way
        let mut common = vec![vec![0; right.len() + 1]; left.len() + 1];
        for x in 0..left.len() {
            for y in 0..right.len() {
                common[x + 1][y + 1] =
                    if left[x] == right[y] { common[x][y] + 1 } else { common[x][y + 1].max(common[x + 1][y]) };
            }
        }
        assert_eq!(check(&left, &right), left.len() + right.len() - 2 * common[left.len()][right.len()]);
    }
}

#[test]
fn large_files_without_a_common_line_stay_affordable() {
    let file = |mark: &str| (0..6000).map(|n| format!("{mark}{n}")).collect::<Vec<_>>();
    assert_eq!(check(&file("a"), &file("b")), 12000);
}

#[test]
fn a_similar_line_is_a_change() {
    let one = |s: &str| vec![String::from("first"), String::from(s), String::from("last")];
    let (left, right) = (one("let count = 1;"), one("let count = 2;"));
    let shown = build_diff_lines(&compute_edit_script(&left, &right), &left, &right);
    assert!(shown[1].kind == DiffKind::Changed && shown.len() == 3);
    let hunks = extract_hunks(&shown);
    assert_eq!((hunks.len(), hunks[0].start, hunks[0].end), (1, 1, 2));
}
