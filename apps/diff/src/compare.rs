//! Compares two lists of lines and pairs the lines that belong together.
//! Works on text alone, without files and windows.

use anyos_std::{String, Vec};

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

pub(crate) fn compute_edit_script(left: &[String], right: &[String]) -> Vec<EditOp> {
    let n = left.len();
    let m = right.len();

    if n == 0 && m == 0 {
        return Vec::new();
    }
    if n == 0 {
        let mut ops = Vec::new();
        for j in 0..m {
            ops.push(EditOp::Insert(j));
        }
        return ops;
    }
    if m == 0 {
        let mut ops = Vec::new();
        for i in 0..n {
            ops.push(EditOp::Delete(i));
        }
        return ops;
    }

    let max_d = n + m;
    let v_size = 2 * max_d + 1;
    let offset = max_d as isize;

    let mut v: Vec<usize> = Vec::new();
    v.resize(v_size, 0);

    let mut trace: Vec<Vec<usize>> = Vec::new();

    let mut found = false;
    for d in 0..=max_d {
        let v_snap = v.clone();

        let k_min = -(d as isize);
        let k_max = d as isize;
        let mut k = k_min;
        while k <= k_max {
            let ki = (k + offset) as usize;

            let mut x = if k == k_min || (k != k_max && v[ki - 1] < v[ki + 1]) {
                v[ki + 1]
            } else {
                v[ki - 1] + 1
            };

            let mut y = (x as isize - k) as usize;

            while x < n && y < m && left[x] == right[y] {
                x += 1;
                y += 1;
            }

            v[ki] = x;

            if x >= n && y >= m {
                found = true;
                break;
            }

            k += 2;
        }
        trace.push(v_snap);
        if found {
            break;
        }
    }

    backtrack(&trace, n, m, offset)
}

fn backtrack(trace: &[Vec<usize>], n: usize, m: usize, offset: isize) -> Vec<EditOp> {
    let mut ops: Vec<EditOp> = Vec::new();
    let mut x = n;
    let mut y = m;

    let d_count = trace.len();
    let mut d = d_count;
    while d > 0 {
        d -= 1;

        if d == 0 {
            // At d=0 the entire remaining path is a diagonal snake from (0,0)
            // to (x,y).  There is no insert/delete step.  We must NOT compute
            // prev_k/prev_x/prev_y the normal way because prev_y can wrap
            // around to usize::MAX (unsigned overflow of 0 - 1).
            let mut cx = x;
            let mut cy = y;
            while cx > 0 && cy > 0 {
                cx -= 1;
                cy -= 1;
                ops.push(EditOp::Equal(cx, cy));
            }
            break;
        }

        let v = &trace[d];
        let k = x as isize - y as isize;

        let prev_k = if k == -(d as isize)
            || (k != d as isize && v[(k - 1 + offset) as usize] < v[(k + 1 + offset) as usize])
        {
            k + 1
        } else {
            k - 1
        };

        let prev_x = v[(prev_k + offset) as usize];
        let prev_y = (prev_x as isize - prev_k) as usize;

        let mut cx = x;
        let mut cy = y;
        while cx > prev_x && cy > prev_y {
            cx -= 1;
            cy -= 1;
            ops.push(EditOp::Equal(cx, cy));
        }

        if prev_k == k - 1 {
            ops.push(EditOp::Delete(prev_x));
        } else {
            ops.push(EditOp::Insert(prev_y));
        }

        x = prev_x;
        y = prev_y;
    }

    ops.reverse();
    ops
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
                match_block(&deletes, &inserts, left, right, &mut result);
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
