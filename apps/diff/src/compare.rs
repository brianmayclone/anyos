//! Compares two lists of lines and pairs the lines that belong together.
//! Works on text alone, without files and windows.

use alloc::{string::String, vec::Vec};

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum DiffKind {
    Equal,
    Added,
    Deleted,
    Changed,
}

pub(crate) struct DiffLine {
    pub(crate) kind: DiffKind,
    pub(crate) left_idx: Option<usize>,
    pub(crate) right_idx: Option<usize>,
}

pub(crate) struct DiffHunk {
    pub(crate) start: usize,
    pub(crate) end: usize,
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum EditOp {
    Equal(usize, usize),
    Insert(usize),
    Delete(usize),
}

/// Most differences that are searched at once. The way back needs memory for the
/// square of this number: 16 MB.
const MOST_STEPS: usize = 2048;
/// Longest block of lines that is paired at once. The time grows with its square.
const MOST_PAIRED: usize = 400;

/// The shortest list of steps from `left` to `right` (Myers). Files with more than
/// `MOST_STEPS` differences are compared in pieces: still correct, but not always
/// the shortest list.
pub(crate) fn compute_edit_script(left: &[String], right: &[String]) -> Vec<EditOp> {
    let mut ops = Vec::new();
    let (mut x, mut y) = (0, 0);
    while x < left.len() || y < right.len() {
        let (dx, dy) = search_piece(&left[x..], &right[y..], (x, y), &mut ops);
        x += dx;
        y += dy;
    }
    ops
}

/// Adds the steps up to the end, or up to the farthest point that
/// `MOST_STEPS` differences reach. Returns that point.
fn search_piece(left: &[String], right: &[String], start: (usize, usize), ops: &mut Vec<EditOp>) -> (usize, usize) {
    let (n, m) = (left.len(), right.len());
    let most = (n + m).min(MOST_STEPS);
    let offset = most as isize + 1;
    // The farthest x on every diagonal k = x - y
    let mut v: Vec<u32> = Vec::new();
    v.resize(2 * most + 3, 0);
    // Before step d only the diagonals -d..=d matter.
    let mut trace: Vec<Vec<u32>> = Vec::new();
    let mut end = (0, 0);

    'steps: for d in 0..=most as isize {
        trace.push(v[(offset - d) as usize..=(offset + d) as usize].to_vec());
        end = (0, 0);
        for k in (-d..=d).step_by(2) {
            let ki = (k + offset) as usize;
            let mut x = if k == -d || (k != d && v[ki - 1] < v[ki + 1]) { v[ki + 1] } else { v[ki - 1] + 1 } as usize;
            let mut y = (x as isize - k) as usize;
            while x < n && y < m && left[x] == right[y] {
                x += 1;
                y += 1;
            }
            v[ki] = x as u32;
            if x <= n && y <= m && x + y >= end.0 + end.1 {
                end = (x, y);
            }
            if x >= n && y >= m {
                break 'steps;
            }
        }
    }
    backtrack(&trace, end, start, ops);
    end
}

/// Follows the search back from `end` and adds the steps in reading order.
fn backtrack(trace: &[Vec<u32>], end: (usize, usize), start: (usize, usize), ops: &mut Vec<EditOp>) {
    let first = ops.len();
    let (mut x, mut y) = end;
    for d in (0..trace.len() as isize).rev() {
        let k = x as isize - y as isize;
        let at = |k: isize| trace[d as usize][(k + d) as usize];
        // The first step is only a run of equal lines from the start.
        let (before, down) = if d == 0 {
            ((0, 0), false)
        } else {
            let down = k == -d || (k != d && at(k - 1) < at(k + 1));
            let k = if down { k + 1 } else { k - 1 };
            let x = at(k) as usize;
            ((x, (x as isize - k) as usize), down)
        };
        while x > before.0 && y > before.1 {
            x -= 1;
            y -= 1;
            ops.push(EditOp::Equal(start.0 + x, start.1 + y));
        }
        if d > 0 {
            ops.push(if down { EditOp::Insert(start.1 + before.1) } else { EditOp::Delete(start.0 + before.0) });
        }
        (x, y) = before;
    }
    ops[first..].reverse();
}

/// Compute similarity between two lines as a percentage (0..100).
/// Uses longest common subsequence length.
fn line_similarity(a: &str, b: &str) -> usize {
    if a == b {
        return 100;
    }
    let ab = a.as_bytes();
    let bb = b.as_bytes();
    let n = ab.len();
    let m = bb.len();
    if n == 0 || m == 0 {
        return 0;
    }
    let mut prev: Vec<usize> = Vec::new();
    prev.resize(m + 1, 0);
    let mut curr: Vec<usize> = Vec::new();
    curr.resize(m + 1, 0);

    for i in 1..=n {
        for j in 1..=m {
            curr[j] = if ab[i - 1] == bb[j - 1] {
                prev[j - 1] + 1
            } else if prev[j] >= curr[j - 1] {
                prev[j]
            } else {
                curr[j - 1]
            };
        }
        for j in 0..=m {
            prev[j] = curr[j];
            curr[j] = 0;
        }
    }

    (200 * prev[m]) / (n + m)
}

/// Match a block of consecutive Delete/Insert operations using similarity-based alignment.
/// Similar lines (above threshold) become Changed, others remain Delete/Add.
fn match_block(
    deletes: &[usize],
    inserts: &[usize],
    left: &[String],
    right: &[String],
    result: &mut Vec<DiffLine>,
) {
    let nd = deletes.len();
    let ni = inserts.len();
    if nd == 0 {
        for idx in 0..ni {
            result.push(DiffLine {
                kind: DiffKind::Added,
                left_idx: None,
                right_idx: Some(inserts[idx]),
            });
        }
        return;
    }
    if ni == 0 {
        for idx in 0..nd {
            result.push(DiffLine {
                kind: DiffKind::Deleted,
                left_idx: Some(deletes[idx]),
                right_idx: None,
            });
        }
        return;
    }

    const THRESHOLD: usize = 40;
    let w = ni + 1;

    // Precompute similarity matrix
    let mut sims: Vec<usize> = Vec::new();
    sims.resize(nd * ni, 0);
    for d in 0..nd {
        let ls = if deletes[d] < left.len() {
            left[deletes[d]].as_str()
        } else {
            ""
        };
        for ins in 0..ni {
            let rs = if inserts[ins] < right.len() {
                right[inserts[ins]].as_str()
            } else {
                ""
            };
            sims[d * ni + ins] = line_similarity(ls, rs);
        }
    }

    // DP alignment
    let sz = (nd + 1) * w;
    let mut dp: Vec<isize> = Vec::new();
    dp.resize(sz, 0);
    let mut choice: Vec<u8> = Vec::new();
    choice.resize(sz, 0);

    for d in 1..=nd {
        for i in 1..=ni {
            let sim = sims[(d - 1) * ni + (i - 1)];
            let match_score = if sim >= THRESHOLD {
                dp[(d - 1) * w + (i - 1)] + sim as isize
            } else {
                -1
            };
            let skip_d = dp[(d - 1) * w + i];
            let skip_i = dp[d * w + (i - 1)];

            if match_score >= skip_d && match_score >= skip_i {
                dp[d * w + i] = match_score;
                choice[d * w + i] = 1;
            } else if skip_d >= skip_i {
                dp[d * w + i] = skip_d;
                choice[d * w + i] = 2;
            } else {
                dp[d * w + i] = skip_i;
                choice[d * w + i] = 3;
            }
        }
    }

    // Backtrack
    let start_idx = result.len();
    let mut d = nd;
    let mut i = ni;
    while d > 0 || i > 0 {
        if d == 0 {
            result.push(DiffLine {
                kind: DiffKind::Added,
                left_idx: None,
                right_idx: Some(inserts[i - 1]),
            });
            i -= 1;
        } else if i == 0 {
            result.push(DiffLine {
                kind: DiffKind::Deleted,
                left_idx: Some(deletes[d - 1]),
                right_idx: None,
            });
            d -= 1;
        } else {
            match choice[d * w + i] {
                1 => {
                    result.push(DiffLine {
                        kind: DiffKind::Changed,
                        left_idx: Some(deletes[d - 1]),
                        right_idx: Some(inserts[i - 1]),
                    });
                    d -= 1;
                    i -= 1;
                }
                2 => {
                    result.push(DiffLine {
                        kind: DiffKind::Deleted,
                        left_idx: Some(deletes[d - 1]),
                        right_idx: None,
                    });
                    d -= 1;
                }
                _ => {
                    result.push(DiffLine {
                        kind: DiffKind::Added,
                        left_idx: None,
                        right_idx: Some(inserts[i - 1]),
                    });
                    i -= 1;
                }
            }
        }
    }
    result[start_idx..].reverse();
}

pub(crate) fn build_diff_lines(ops: &[EditOp], left: &[String], right: &[String]) -> Vec<DiffLine> {
    let mut result: Vec<DiffLine> = Vec::new();
    let mut i = 0;
    while i < ops.len() {
        match ops[i] {
            EditOp::Equal(li, ri) => {
                result.push(DiffLine {
                    kind: DiffKind::Equal,
                    left_idx: Some(li),
                    right_idx: Some(ri),
                });
                i += 1;
            }
            _ => {
                // Collect consecutive Delete/Insert block
                let mut deletes: Vec<usize> = Vec::new();
                let mut inserts: Vec<usize> = Vec::new();
                while i < ops.len() {
                    match ops[i] {
                        EditOp::Delete(li) => {
                            deletes.push(li);
                            i += 1;
                        }
                        EditOp::Insert(ri) => {
                            inserts.push(ri);
                            i += 1;
                        }
                        _ => break,
                    }
                }
                let pieces = deletes.len().max(inserts.len()).div_ceil(MOST_PAIRED);
                let part = |list: &[usize], i: usize| list.len() * i / pieces;
                for i in 0..pieces {
                    let deletes = &deletes[part(&deletes, i)..part(&deletes, i + 1)];
                    let inserts = &inserts[part(&inserts, i)..part(&inserts, i + 1)];
                    match_block(deletes, inserts, left, right, &mut result);
                }
            }
        }
    }
    result
}

pub(crate) fn extract_hunks(diff_lines: &[DiffLine]) -> Vec<DiffHunk> {
    let mut hunks = Vec::new();
    let mut i = 0;
    while i < diff_lines.len() {
        if diff_lines[i].kind != DiffKind::Equal {
            let start = i;
            while i < diff_lines.len() && diff_lines[i].kind != DiffKind::Equal {
                i += 1;
            }
            hunks.push(DiffHunk { start, end: i });
        } else {
            i += 1;
        }
    }
    hunks
}

pub(crate) fn count_stats(diff_lines: &[DiffLine]) -> (usize, usize, usize) {
    let mut added = 0;
    let mut deleted = 0;
    let mut changed = 0;
    for dl in diff_lines {
        match dl.kind {
            DiffKind::Added => added += 1,
            DiffKind::Deleted => deleted += 1,
            DiffKind::Changed => changed += 1,
            DiffKind::Equal => {}
        }
    }
    (added, deleted, changed)
}
