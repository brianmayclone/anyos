// Methods of integers without a sign.
fn abs_diff(self, other: Own) -> Own { if self < other { other - self } else { self - other } }
fn is_power_of_two(self) -> bool { self != 0 && (self & (self - 1)) == 0 }
fn next_power_of_two(self) -> Own {
    let mut result: Own = 1;
    while result < self { result = result << 1; }
    result
}
fn div_ceil(self, other: Own) -> Own { if self % other == 0 { self / other } else { self / other + 1 } }
fn next_multiple_of(self, other: Own) -> Own { self.div_ceil(other) * other }
fn rem_euclid(self, other: Own) -> Own { self % other }
fn div_euclid(self, other: Own) -> Own { self / other }
fn checked_add(self, other: Own) -> Option<Own> {
    let sum: Own = self + other;
    if sum < self { None } else { Some(sum) }
}
fn checked_sub(self, other: Own) -> Option<Own> { if other > self { None } else { Some(self - other) } }
fn checked_mul(self, other: Own) -> Option<Own> {
    if other == 0 { return Some(0); }
    let product: Own = self * other;
    if product / other != self { None } else { Some(product) }
}
fn checked_div(self, other: Own) -> Option<Own> { if other == 0 { None } else { Some(self / other) } }
fn checked_rem(self, other: Own) -> Option<Own> { if other == 0 { None } else { Some(self % other) } }
fn saturating_add(self, other: Own) -> Own {
    let sum: Own = self + other;
    if sum < self { Own::MAX } else { sum }
}
fn saturating_sub(self, other: Own) -> Own { if other > self { 0 } else { self - other } }
fn saturating_mul(self, other: Own) -> Own {
    if other == 0 { return 0; }
    let product: Own = self * other;
    if product / other != self { Own::MAX } else { product }
}
