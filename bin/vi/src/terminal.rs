//! The size of the terminal.

const DEFAULT_ROWS: usize = 24;

const DEFAULT_COLS: usize = 80;

pub(crate) const GUTTER_WIDTH: usize = 5; // "1234 " — 4 digits + space

pub(crate) fn get_term_size() -> (usize, usize) {
    let mut cols_buf = [0u8; 16];
    let mut rows_buf = [0u8; 16];
    let cols_len = anyos_std::env::get("COLUMNS", &mut cols_buf);
    let rows_len = anyos_std::env::get("LINES", &mut rows_buf);
    let cols = if cols_len != u32::MAX && cols_len > 0 {
        parse_usize(&cols_buf[..cols_len as usize]).unwrap_or(DEFAULT_COLS)
    } else {
        DEFAULT_COLS
    };
    let rows = if rows_len != u32::MAX && rows_len > 0 {
        parse_usize(&rows_buf[..rows_len as usize]).unwrap_or(DEFAULT_ROWS)
    } else {
        DEFAULT_ROWS
    };
    (cols.max(20), rows.max(5))
}

fn parse_usize(s: &[u8]) -> Option<usize> {
    let mut val: usize = 0;
    for &b in s {
        if b >= b'0' && b <= b'9' {
            val = val * 10 + (b - b'0') as usize;
        } else {
            break;
        }
    }
    if val > 0 {
        Some(val)
    } else {
        None
    }
}
