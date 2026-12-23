fn parse_float_px(s: &str) -> Option<f32> {
    let s = s.trim();
    if s.is_empty() {
        return None;
    }
    let mut result: f32 = 0.0;
    let mut frac: f32 = 0.0;
    let mut in_frac = false;
    let mut frac_div: f32 = 10.0;
    let mut has_digit = false;
    for b in s.as_bytes() {
        match b {
            b'0'..=b'9' => {
                has_digit = true;
                if in_frac {
                    frac += (*b - b'0') as f32 / frac_div;
                    frac_div *= 10.0;
                } else {
                    result = result * 10.0 + (*b - b'0') as f32;
                }
            }
            b'.' if !in_frac => in_frac = true,
            _ => break,
        }
    }
    if has_digit { Some(result + frac) } else { None }
}
