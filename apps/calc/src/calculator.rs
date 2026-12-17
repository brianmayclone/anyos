//! Shared keypad and keyboard state. Test with rustc --edition 2021 --test calculator.rs.
extern crate alloc;

use self::alloc::{format, string::String};

const DIGITS: usize = 12;

#[derive(Clone, Copy, PartialEq)]
enum Op {
    Add,
    Sub,
    Mul,
    Div,
}

impl Op {
    fn apply(self, left: f64, right: f64) -> f64 {
        let value = match self {
            Op::Add => left + right,
            Op::Sub => left - right,
            Op::Mul => left * right,
            Op::Div => left / right,
        };
        // Decimal inputs can differ by one binary rounding step after a
        // calculation (e.g. 0.1 + 0.2 − 0.3). Only suppress cancellation
        // relative to the operands, never genuinely small products/quotients.
        if matches!(self, Op::Add | Op::Sub) && value.abs() <= f64::EPSILON * left.abs() {
            0.0
        } else {
            value
        }
    }

    fn label(self) -> &'static str {
        match self {
            Op::Add => "+",
            Op::Sub => "-",
            Op::Mul => "x",
            Op::Div => "/",
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Phase {
    Editing,
    Waiting,
    // Preserve full precision in chained operations even when the display rounds.
    Result(f64),
    Error,
}

pub struct Calculator {
    text: String,
    phase: Phase,
    pending: Option<(Op, f64)>,
    repeat: Option<(Op, f64)>,
    comma: bool,
}

impl Calculator {
    pub fn new(comma: bool) -> Self {
        Self {
            text: "0".into(),
            phase: Phase::Result(0.0),
            pending: None,
            repeat: None,
            comma,
        }
    }

    pub fn display(&self) -> String {
        if self.comma {
            self.text.replace('.', ",")
        } else {
            self.text.clone()
        }
    }

    pub fn decimal_label(&self) -> &'static str {
        if self.comma {
            ","
        } else {
            "."
        }
    }

    pub fn clear_label(&self) -> &'static str {
        if self.phase == Phase::Editing && self.text != "0" {
            "C"
        } else {
            "AC"
        }
    }

    pub fn active_operator(&self) -> Option<&'static str> {
        self.pending
            .filter(|_| self.phase == Phase::Waiting)
            .map(|(op, _)| op.label())
    }

    fn value(&self) -> f64 {
        match self.phase {
            Phase::Editing => self.text.parse().unwrap_or(f64::NAN),
            Phase::Waiting => self.pending.map_or(0.0, |(_, lhs)| lhs),
            Phase::Result(value) => value,
            Phase::Error => f64::NAN,
        }
    }

    fn result(&mut self, value: f64) {
        if value.is_finite() {
            self.phase = Phase::Result(value);
            self.text = format_number(value);
        } else {
            self.phase = Phase::Error;
            self.pending = None;
            self.repeat = None;
            self.text = "Error".into();
        }
    }

    fn begin_entry(&mut self) {
        if self.phase != Phase::Editing {
            self.text = "0".into();
            self.phase = Phase::Editing;
            self.repeat = None;
        }
    }

    fn digit(&mut self, digit: char) {
        self.begin_entry();
        if self.text == "0" || self.text == "-0" {
            self.text.pop();
        }
        if self.text.bytes().filter(u8::is_ascii_digit).count() < DIGITS {
            self.text.push(digit);
        }
    }

    fn backspace(&mut self) {
        if self.phase == Phase::Editing {
            self.text.pop();
            if self.text.is_empty() || self.text == "-" {
                self.text = "0".into();
            }
        } else if self.phase == Phase::Error {
            *self = Self::new(self.comma);
        }
    }

    fn operator(&mut self, op: Op) {
        if let Some((old, left)) = self.pending {
            if self.phase != Phase::Waiting {
                self.result(old.apply(left, self.value()));
            }
        }
        if self.phase != Phase::Error {
            self.pending = Some((op, self.value()));
            self.phase = Phase::Waiting;
            self.repeat = None;
        }
    }

    fn equals(&mut self) {
        let value = self.value();
        if let Some((op, left)) = self.pending.take() {
            self.repeat = Some((op, value));
            self.result(op.apply(left, value));
        } else if let Some((op, right)) = self.repeat {
            self.result(op.apply(value, right));
        } else {
            self.result(value);
        }
    }

    fn negate(&mut self) {
        if self.phase == Phase::Waiting {
            self.begin_entry();
        }
        if self.phase == Phase::Editing {
            if self.text.starts_with('-') {
                self.text.remove(0);
            } else {
                self.text.insert(0, '-');
            }
        } else {
            self.repeat = None;
            self.result(-self.value());
        }
    }

    fn percent(&mut self) {
        let fraction = self.value() / 100.0;
        self.repeat = None;
        self.result(match self.pending {
            Some((Op::Add | Op::Sub, left)) => left * fraction,
            _ => fraction,
        });
    }

    /// The caller passes the visible button label, or its keyboard equivalent.
    pub fn press(&mut self, key: &str) {
        match key {
            "." | "," => {
                self.begin_entry();
                if !self.text.contains('.') {
                    self.comma = key == ",";
                    self.text.push('.');
                }
            }
            "+" => self.operator(Op::Add),
            "-" | "−" => self.operator(Op::Sub),
            "x" | "X" | "*" | "×" => self.operator(Op::Mul),
            "/" | "÷" => self.operator(Op::Div),
            "=" | "\n" | "\r" => self.equals(),
            "+/-" => self.negate(),
            "%" => self.percent(),
            "Backspace" | "\u{8}" => self.backspace(),
            "C" if self.clear_label() == "C" => {
                self.text = "0".into();
                self.phase = Phase::Result(0.0);
            }
            "AC" | "C" => *self = Self::new(self.comma),
            _ if key.len() == 1 && key.as_bytes()[0].is_ascii_digit() => {
                self.digit(key.as_bytes()[0] as char)
            }
            _ => {}
        }
    }
}

/// Round to the keypad's precision. Switch to scientific notation before a
/// very small fraction would appear as zero or a large integer would overflow.
fn format_number(value: f64) -> String {
    if value == 0.0 {
        return "0".into();
    }
    let scientific = format!("{:.*e}", DIGITS - 1, value);
    let Some((significand, exponent)) = scientific.split_once('e') else {
        return scientific;
    };
    let exp = exponent.parse::<i32>().unwrap_or(0);
    if !(-5..DIGITS as i32).contains(&exp) {
        let compact = significand.trim_end_matches('0').trim_end_matches('.');
        return format!("{}e{}", compact, exponent);
    }
    let decimals = (DIGITS as i32 - 1 - exp) as usize;
    let mut fixed = format!("{:.*}", decimals, value);
    if decimals != 0 {
        fixed.truncate(fixed.trim_end_matches('0').trim_end_matches('.').len());
    }
    fixed
}

#[cfg(test)]
mod tests {
    use super::*;

    fn enter(keys: &str) -> Calculator {
        let mut calc = Calculator::new(false);
        for key in keys.chars() {
            calc.press(key.encode_utf8(&mut [0; 4]));
        }
        calc
    }

    #[test]
    fn zero_is_single_and_fraction_keeps_entered_zeros() {
        for (keys, expected) in [
            ("0", "0"),
            ("000", "0"),
            ("0008", "8"),
            ("00.0050", "0.0050"),
            ("1+00", "0"),
            ("1+0002=", "3"),
            ("2=0", "0"),
            ("1234567890123", "123456789012"),
        ] {
            assert_eq!(enter(keys).display(), expected, "{keys}");
        }
    }

    #[test]
    fn backspace_removes_a_digit_without_corrupting_sign_or_operator() {
        let mut calc = enter("8+5");
        calc.press("+/-");
        assert_eq!(calc.display(), "-5");
        calc.press("Backspace");
        assert_eq!(calc.display(), "0");
        calc.press("2");
        calc.press("=");
        assert_eq!(calc.display(), "10");
        calc.press("Backspace");
        assert_eq!(calc.display(), "10");
        assert_eq!(enter("2.0\u{8}\u{8}").display(), "2");
        assert_eq!(enter("2+\u{8}3=").display(), "5");
    }

    #[test]
    fn decimal_separator_and_user_precision() {
        assert_eq!(Calculator::new(true).decimal_label(), ",");
        for (keys, expected) in [
            (",5+1,25=", "1,75"),
            ("1,,2.3", "1,23"),
            (".7+.2=", "0.9"),
            ("0.1+0.2=", "0.3"),
            ("0.1+0.2-0.3=", "0"),
            ("0.3-0.1=", "0.2"),
            ("1/3=", "0.333333333333"),
            ("1/3=*3=", "1"),
            ("1/10000000000=", "1e-10"),
            ("1/10000000000=/10000000000=+0=", "1e-20"),
            ("999999999999+1=", "1e12"),
            ("1/10000000000=*10000000000=", "1"),
        ] {
            assert_eq!(enter(keys).display(), expected, "{keys}");
        }
    }

    #[test]
    fn chaining_replacement_and_repeat_equals() {
        assert_eq!(enter("8+*").active_operator(), Some("x"));
        assert_eq!(enter("8+*2").active_operator(), None);
        for (keys, expected) in [
            ("8+*2=", "16"),
            ("1+2x4=", "12"),
            ("7-10=", "-3"),
            ("9÷3×2=", "6"),
            ("1+2==", "5"),
            ("2+=", "4"),
            ("2+3=7=", "7"),
            ("7+5\r", "12"),
            ("2-5=+3=", "0"),
        ] {
            assert_eq!(enter(keys).display(), expected, "{keys}");
        }
    }

    #[test]
    fn clear_entry_sign_and_percentage() {
        assert_eq!(enter("9+3C4=").display(), "13");
        assert_eq!(enter("9+3CC4=").display(), "4");
        let mut calc = enter("3*");
        calc.press("+/-");
        calc.press("2");
        calc.press("=");
        assert_eq!(calc.display(), "-6");
        for (keys, expected) in [
            ("200+10%=", "220"),
            ("200-10%=", "180"),
            ("200x10%=", "20"),
            ("200/10%=", "2000"),
            ("50%", "0.5"),
            ("200+10%+10%=", "242"),
        ] {
            assert_eq!(enter(keys).display(), expected, "{keys}");
        }
    }

    #[test]
    fn division_by_zero_clears_pending_operation_and_next_digit_recovers() {
        for keys in ["1/0=", "0/0=", "1/0+=", "1/0=="] {
            let mut calc = enter(keys);
            assert_eq!(calc.display(), "Error", "{keys}");
            assert_eq!(calc.active_operator(), None);
            calc.press("7");
            calc.press("=");
            assert_eq!(calc.display(), "7");
        }
        assert_eq!(enter("1/0=C").display(), "0");
    }
}
