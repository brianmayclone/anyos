// Methods of every kind of integer. Own is the type, Unsigned and Signed are
// the types of the same width, WIDTH is the number of bits.
fn wrapping_add(self, other: Own) -> Own { self + other }
fn wrapping_sub(self, other: Own) -> Own { self - other }
fn wrapping_mul(self, other: Own) -> Own { self * other }
fn wrapping_div(self, other: Own) -> Own { self / other }
fn wrapping_rem(self, other: Own) -> Own { self % other }
fn wrapping_neg(self) -> Own { let zero: Own = 0; zero - self }
fn checked_shl(self, by: u32) -> Option<Own> {
    if by < WIDTH { Some(self << by) } else { None }
}
fn checked_shr(self, by: u32) -> Option<Own> {
    if by < WIDTH { Some(self >> by) } else { None }
}
fn wrapping_shl(self, by: u32) -> Own { self << (by % WIDTH) }
fn wrapping_shr(self, by: u32) -> Own { self >> (by % WIDTH) }
unsafe fn unchecked_add(self, other: Own) -> Own { self + other }
unsafe fn unchecked_sub(self, other: Own) -> Own { self - other }
unsafe fn unchecked_mul(self, other: Own) -> Own { self * other }
fn min(self, other: Own) -> Own { if other < self { other } else { self } }
fn max(self, other: Own) -> Own { if other < self { self } else { other } }
fn clamp(self, low: Own, high: Own) -> Own { if self < low { low } else if self > high { high } else { self } }
fn pow(self, exponent: u32) -> Own {
    let mut result: Own = 1;
    let mut left = exponent;
    while left > 0 { result = result * self; left = left - 1; }
    result
}
fn wrapping_pow(self, exponent: u32) -> Own { self.pow(exponent) }
fn count_ones(self) -> u32 {
    let mut left = self as Unsigned;
    let mut count: u32 = 0;
    while left != 0 { count = count + (left & 1) as u32; left = left >> 1; }
    count
}
fn count_zeros(self) -> u32 { WIDTH - self.count_ones() }
fn leading_zeros(self) -> u32 {
    let mut left = self as Unsigned;
    let mut count: u32 = WIDTH;
    while left != 0 { count = count - 1; left = left >> 1; }
    count
}
fn trailing_zeros(self) -> u32 {
    let mut left = self as Unsigned;
    if left == 0 { return WIDTH; }
    let mut count: u32 = 0;
    while left & 1 == 0 { count = count + 1; left = left >> 1; }
    count
}
fn rotate_left(self, by: u32) -> Own {
    let by = by % WIDTH;
    let bits = self as Unsigned;
    if by == 0 { self } else { ((bits << by) | (bits >> (WIDTH - by))) as Own }
}
fn rotate_right(self, by: u32) -> Own { self.rotate_left(WIDTH - by % WIDTH) }
fn to_le_bytes(self) -> [u8; BYTES] {
    let mut bytes = [0u8; BYTES];
    let mut index = 0usize;
    while index < BYTES {
        bytes[index] = ((self as Unsigned) >> (index * 8)) as u8;
        index = index + 1;
    }
    bytes
}
fn swap_bytes(self) -> Own {
    let mut left = self as Unsigned;
    let mut result: Unsigned = 0;
    let mut step: u32 = 0;
    while step < WIDTH {
        result = (result << (step.min(1) * 8)) | (left & 255);
        left = left >> (WIDTH.min(16) / 2);
        step = step + 8;
    }
    result as Own
}
fn to_be(self) -> Own { self.swap_bytes() }
fn to_le(self) -> Own { self }
fn isqrt(self) -> Own {
    // These methods are injected after macro expansion, so panic! would be ignored.
    if self < 0 { unsafe { asm!("ud2"); } }
    if self < 2 { return self; }
    // Start above the root without adding one to a potentially maximal input.
    let mut root: Own = self / 2 + 1;
    let mut next: Own = (root + self / root) / 2;
    while next < root {
        root = next;
        next = (root + self / root) / 2;
    }
    root
}
fn ilog10(self) -> u32 {
    let mut left = self;
    let mut result: u32 = 0;
    while left >= 10 { left = left / 10; result = result + 1; }
    result
}
fn ilog2(self) -> u32 { WIDTH - 1 - self.leading_zeros() }
