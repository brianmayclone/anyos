// Methods of integers with a sign.
fn abs(self) -> Own { if self < 0 { self.wrapping_neg() } else { self } }
fn wrapping_abs(self) -> Own { self.abs() }
fn unsigned_abs(self) -> Unsigned { self.abs() as Unsigned }
fn abs_diff(self, other: Own) -> Unsigned {
    if self < other { (other as Unsigned).wrapping_sub(self as Unsigned) } else { (self as Unsigned).wrapping_sub(other as Unsigned) }
}
fn signum(self) -> Own { if self < 0 { let one: Own = 1; one.wrapping_neg() } else if self > 0 { 1 } else { 0 } }
fn is_negative(self) -> bool { self < 0 }
fn is_positive(self) -> bool { self > 0 }
fn rem_euclid(self, other: Own) -> Own { let rest: Own = self % other; if rest < 0 { rest + other.abs() } else { rest } }
fn div_euclid(self, other: Own) -> Own {
    let result: Own = self / other;
    if self % other < 0 { if other > 0 { result - 1 } else { result + 1 } } else { result }
}
fn checked_add(self, other: Own) -> Option<Own> {
    let sum: Own = self + other;
    if (self < 0) == (other < 0) && (sum < 0) != (self < 0) { None } else { Some(sum) }
}
fn checked_sub(self, other: Own) -> Option<Own> {
    let rest: Own = self - other;
    if (self < 0) != (other < 0) && (rest < 0) != (self < 0) { None } else { Some(rest) }
}
fn checked_mul(self, other: Own) -> Option<Own> {
    if other == 0 { return Some(0); }
    if self == Own::MIN && other + 1 == 0 || other == Own::MIN && self + 1 == 0 { return None; }
    let product: Own = self * other;
    if product / other != self { None } else { Some(product) }
}
fn checked_neg(self) -> Option<Own> { if self == Own::MIN { None } else { Some(self.wrapping_neg()) } }
fn checked_abs(self) -> Option<Own> { if self == Own::MIN { None } else { Some(self.abs()) } }
fn checked_div(self, other: Own) -> Option<Own> {
    if other == 0 || self == Own::MIN && other + 1 == 0 { None } else { Some(self / other) }
}
fn checked_rem(self, other: Own) -> Option<Own> {
    if other == 0 || self == Own::MIN && other + 1 == 0 { None } else { Some(self % other) }
}
fn saturating_add(self, other: Own) -> Own {
    let sum: Own = self + other;
    if (self < 0) == (other < 0) && (sum < 0) != (self < 0) { if self < 0 { Own::MIN } else { Own::MAX } } else { sum }
}
fn saturating_add_unsigned(self, other: Unsigned) -> Own {
    // A nonnegative increment can only wrap past the signed maximum.
    let sum = self.wrapping_add(other as Own);
    if sum < self { Own::MAX } else { sum }
}
fn saturating_sub(self, other: Own) -> Own {
    let rest: Own = self - other;
    if (self < 0) != (other < 0) && (rest < 0) != (self < 0) { if self < 0 { Own::MIN } else { Own::MAX } } else { rest }
}
fn saturating_mul(self, other: Own) -> Own {
    if self == 0 || other == 0 { return 0; }
    let product: Own = self * other;
    let differ = (self < 0) != (other < 0);
    if product / other != self || (product < 0) != differ { if differ { Own::MIN } else { Own::MAX } } else { product }
}
