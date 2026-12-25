#![no_std]
#![no_main]

//! Pause for a time, in seconds as everywhere on Unix.

anyos_std::entry!(main);

const USAGE: &str = "sleep - Pause for a time

Usage: sleep NUMBER[s|m|h|d|ms]...

NUMBER may have a fraction. Without a unit it means seconds.
Several times are added.";

/// Milliseconds of one argument such as 2, 0.5, 1.5m or 200ms
fn millis(text: &str) -> Option<u64> {
    let end = text.find(|c: char| c != '.' && !c.is_ascii_digit()).unwrap_or(text.len());
    let (number, unit) = text.split_at(end);
    let unit: u64 = match unit {
        "ms" => 1,
        "" | "s" => 1000,
        "m" => 60_000,
        "h" => 3_600_000,
        "d" => 86_400_000,
        _ => return None,
    };
    let (whole, part) = number.split_once('.').unwrap_or((number, ""));
    if whole.is_empty() && part.is_empty() || part.contains('.') {
        return None;
    }
    let whole = if whole.is_empty() { 0 } else { whole.parse::<u64>().ok()? };
    // Nine digits are far below a millisecond, even of a day.
    let (mut value, mut scale) = (0, 1);
    for digit in part.bytes().take(9) {
        value = value * 10 + (digit - b'0') as u64;
        scale *= 10;
    }
    whole.checked_mul(unit)?.checked_add((value * unit).div_ceil(scale))
}

fn main() {
    let mut buf = [0u8; anyos_std::process::ARGS_MAX];
    let args = anyos_std::process::args(&mut buf).trim();
    if args.is_empty() || args.split_whitespace().any(|a| a == "--help") {
        anyos_std::println!("{}", USAGE);
        if args.is_empty() {
            anyos_std::process::exit(1);
        }
        return;
    }
    let mut left = 0u64;
    for arg in args.split_whitespace() {
        let Some(ms) = millis(arg) else {
            anyos_std::println!("sleep: invalid time '{}'", arg);
            anyos_std::process::exit(1);
        };
        left = left.saturating_add(ms);
    }
    while left > 0 {
        let step = left.min(86_400_000);
        anyos_std::process::sleep(step as u32);
        left -= step;
    }
}
