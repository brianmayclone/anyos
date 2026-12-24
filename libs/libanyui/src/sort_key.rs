//! The order of number columns.

/// `(is_number, unit, integer_part, fractional_part)`, so cells without a
/// number come first. Handles leading spaces, a sign, a point or comma before the
/// fraction and the units of file sizes, "340 KB" before "1,2 MB". Other
/// suffixes such as "%" are ignored.
pub fn sort_key(s: &[u8]) -> (bool, u8, i64, i64) {
    const TEXT: (bool, u8, i64, i64) = (false, 0, 0, 0);
    let s = s.trim_ascii();
    let (negative, s) = match s {
        [b'-', rest @ ..] => (true, rest),
        _ => (false, s),
    };
    let digits = |s: &[u8]| s.iter().take_while(|b| b.is_ascii_digit()).count();
    let whole = digits(s);
    if whole == 0 {
        return TEXT;
    }
    let value = |s: &[u8]| s.iter().fold(0i64, |n, b| n.saturating_mul(10).saturating_add((b - b'0') as i64));
    let mut int_part = value(&s[..whole]);
    let mut rest = &s[whole..];

    // Fixed-point, 6 decimal places
    let mut frac_part = 0;
    if let [b'.' | b',', after @ ..] = rest {
        let count = digits(after);
        let kept = count.min(6);
        frac_part = value(&after[..kept]) * 10i64.pow(6 - kept as u32);
        rest = &after[count..];
    }
    let unit = match rest.trim_ascii_start() {
        b"KB" | b"KiB" => 1,
        b"MB" | b"MiB" => 2,
        b"GB" | b"GiB" => 3,
        b"TB" | b"TiB" => 4,
        _ => 0,
    };
    if negative {
        int_part = -int_part;
        frac_part = -frac_part;
    }
    (true, unit, int_part, frac_part)
}
