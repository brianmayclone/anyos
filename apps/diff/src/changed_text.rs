//! Finds the characters that differ within a changed line.

use anyos_std::Vec;

/// Compute which bytes in `a` and `b` are NOT part of the LCS (i.e. differ).
/// Returns two Vec<u8> of the same lengths as a and b. 1 = different, 0 = same.
pub(crate) fn char_diff_flags(a: &[u8], b: &[u8]) -> (Vec<u8>, Vec<u8>) {
    let n = a.len();
    let m = b.len();
    let mut a_diff: Vec<u8> = Vec::new();
    a_diff.resize(n, 1);
    let mut b_diff: Vec<u8> = Vec::new();
    b_diff.resize(m, 1);

    if n == 0 || m == 0 {
        return (a_diff, b_diff);
    }

    // Build LCS DP table (u16 to save memory)
    let w = m + 1;
    let mut dp: Vec<u16> = Vec::new();
    dp.resize((n + 1) * w, 0);

    for i in 1..=n {
        for j in 1..=m {
            dp[i * w + j] = if a[i - 1] == b[j - 1] {
                dp[(i - 1) * w + (j - 1)] + 1
            } else if dp[(i - 1) * w + j] >= dp[i * w + (j - 1)] {
                dp[(i - 1) * w + j]
            } else {
                dp[i * w + (j - 1)]
            };
        }
    }

    // Backtrack to mark LCS characters as same (0)
    let mut i = n;
    let mut j = m;
    while i > 0 && j > 0 {
        if a[i - 1] == b[j - 1] {
            a_diff[i - 1] = 0;
            b_diff[j - 1] = 0;
            i -= 1;
            j -= 1;
        } else if dp[(i - 1) * w + j] >= dp[i * w + (j - 1)] {
            i -= 1;
        } else {
            j -= 1;
        }
    }

    expand_to_word_boundaries(a, &mut a_diff);
    expand_to_word_boundaries(b, &mut b_diff);

    (a_diff, b_diff)
}

/// Expand diff flags to cover full words rather than individual characters.
fn expand_to_word_boundaries(text: &[u8], flags: &mut [u8]) {
    let n = text.len();
    let mut i = 0;
    while i < n {
        if flags[i] != 0 {
            // Expand backwards to start of word
            let mut start = i;
            while start > 0 && !is_word_sep(text[start - 1]) {
                start -= 1;
            }
            // Skip forward past diff region
            while i < n && flags[i] != 0 {
                i += 1;
            }
            // Expand forward to end of word
            while i < n && !is_word_sep(text[i]) {
                i += 1;
            }
            // Mark entire range
            for j in start..i {
                flags[j] = 1;
            }
        } else {
            i += 1;
        }
    }
}

fn is_word_sep(b: u8) -> bool {
    b == b' '
        || b == b'\t'
        || b == b','
        || b == b';'
        || b == b'.'
        || b == b':'
        || b == b'('
        || b == b')'
        || b == b'['
        || b == b']'
        || b == b'{'
        || b == b'}'
        || b == b'<'
        || b == b'>'
        || b == b'"'
        || b == b'\''
}
