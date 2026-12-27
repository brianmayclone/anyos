//! JavaScript runtime value types.
//!
//! Uses Rc<RefCell<>> for Object/Array/Function to provide proper
//! reference semantics — mutations are visible to all holders.

/// Host-only marker for the legacy HTML document.all exotic object (Annex B).
pub const HTML_DDA_TAG: &str = "HTMLAllCollection";

use alloc::boxed::Box;
use alloc::collections::BTreeMap;
use alloc::format;
use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use core::cell::RefCell;
use core::fmt;

use crate::bytecode::Chunk;
pub use crate::text::JsStr;

/// A JavaScript value.
///
/// Objects, Arrays, and Functions use Rc for reference semantics:
/// cloning a JsValue only bumps the reference count, so mutations
/// through one handle are visible through all others.
///
/// The tag has the size of the payload. Values are copied constantly, and a
/// processor can hand a value just stored to the next read only if the parts
/// read match the parts stored.
#[repr(u64)]
pub enum JsValue {
    Empty,
    Undefined,
    Null,
    Bool(bool),
    Number(f64),
    String(JsStr),
    Object(Rc<RefCell<JsObject>>),
    Array(Rc<RefCell<JsArray>>),
    Function(Rc<RefCell<JsFunction>>),
    BigInt(Box<JsBigInt>),
}

type Halves = [core::mem::MaybeUninit<u64>; 2];
const _: () = assert!(size_of::<JsValue>() == size_of::<Halves>());

impl JsValue {
    /// Numbers, booleans and the like own nothing.
    #[inline(always)]
    pub(crate) fn is_plain(&self) -> bool {
        matches!(
            self,
            JsValue::Empty | JsValue::Undefined | JsValue::Null | JsValue::Bool(_) | JsValue::Number(_)
        )
    }

    /// The representation, read as tag and payload.
    #[inline(always)]
    fn halves(&self) -> Halves {
        let parts = self as *const Self as *const core::mem::MaybeUninit<u64>;
        // SAFETY: `JsValue` has the size and alignment of both halves, and
        // `MaybeUninit` permits the unused bytes of a payload. The volatile
        // reads keep the compiler from joining them, see `JsValue`.
        unsafe { [parts.read_volatile(), parts.add(1).read_volatile()] }
    }

    /// Write tag and payload to a place without a valid value.
    ///
    /// # Safety
    /// As for `core::ptr::write`.
    #[inline(always)]
    pub(crate) unsafe fn store(self, target: *mut JsValue) {
        let [tag, payload] = core::mem::transmute::<JsValue, Halves>(self);
        let target = target as *mut core::mem::MaybeUninit<u64>;
        target.write_volatile(tag);
        target.add(1).write_volatile(payload);
    }

    /// Append to an operand stack, storing tag and payload in place.
    #[inline(always)]
    pub(crate) fn push_to(self, stack: &mut Vec<JsValue>) {
        if stack.len() == stack.capacity() {
            stack.reserve(16);
        }
        let len = stack.len();
        // SAFETY: There is room for one more value. The stack becomes the
        // owner of what `self` owned.
        unsafe {
            self.store(stack.as_mut_ptr().add(len));
            stack.set_len(len + 1);
        }
    }

    /// Append a copy, see `push_to`.
    #[inline(always)]
    pub(crate) fn push_copy(&self, stack: &mut Vec<JsValue>) {
        if let JsValue::BigInt(_) = self {
            stack.push(self.clone());
            return;
        }
        self.retain();
        if stack.len() == stack.capacity() {
            stack.reserve(16);
        }
        let len = stack.len();
        // SAFETY: As in `push_to`; `retain` counted the new reference.
        unsafe {
            let [tag, payload] = self.halves();
            let slot = stack.as_mut_ptr().add(len) as *mut core::mem::MaybeUninit<u64>;
            slot.write_volatile(tag);
            slot.add(1).write_volatile(payload);
            stack.set_len(len + 1);
        }
    }

    /// Count one more owner of shared data.
    #[inline(always)]
    fn retain(&self) {
        match self {
            JsValue::String(text) => core::mem::forget(text.clone()),
            JsValue::Object(object) => core::mem::forget(object.clone()),
            JsValue::Array(array) => core::mem::forget(array.clone()),
            JsValue::Function(function) => core::mem::forget(function.clone()),
            _ => {}
        }
    }
}

impl Clone for JsValue {
    #[inline(always)]
    fn clone(&self) -> Self {
        if let JsValue::BigInt(number) = self {
            return JsValue::BigInt(number.clone());
        }
        self.retain();
        // SAFETY: The copy owns the reference counted above, if there is one.
        unsafe { core::mem::transmute::<Halves, JsValue>(self.halves()) }
    }
}

/// Arbitrary-precision integer (ES2020 BigInt).
///
/// Uses a sign + magnitude representation with base-2^32 digits.
/// Sufficient for all practical BigInt use cases (crypto, IDs, bitfields).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JsBigInt {
    /// True if the value is negative.
    pub negative: bool,
    /// Magnitude in base 2^32 (little-endian: digits[0] is least significant).
    /// Empty vec represents zero.
    pub digits: Vec<u32>,
}

impl JsBigInt {
    pub fn zero() -> Self {
        JsBigInt {
            negative: false,
            digits: Vec::new(),
        }
    }

    pub fn from_i64(val: i64) -> Self {
        if val == 0 {
            return Self::zero();
        }
        let negative = val < 0;
        let abs = if val == i64::MIN {
            val as u64
        } else if negative {
            (-val) as u64
        } else {
            val as u64
        };
        let lo = abs as u32;
        let hi = (abs >> 32) as u32;
        let mut digits = vec![lo];
        if hi != 0 {
            digits.push(hi);
        }
        JsBigInt { negative, digits }
    }

    pub fn is_zero(&self) -> bool {
        self.digits.is_empty() || self.digits.iter().all(|&d| d == 0)
    }

    /// Convert to string in given radix (2-36).
    pub fn to_string_radix(&self, radix: u32) -> String {
        if self.is_zero() {
            return String::from("0");
        }
        // Simple conversion: repeated division by radix.
        let mut result = Vec::new();
        let mut tmp = self.digits.clone();
        while !tmp.is_empty() && !tmp.iter().all(|&d| d == 0) {
            let rem = div_by_u32(&mut tmp, radix);
            result.push(digit_char(rem));
            // Remove leading zeros.
            while tmp.last() == Some(&0) {
                tmp.pop();
            }
        }
        if result.is_empty() {
            return String::from("0");
        }
        result.reverse();
        let mut s = String::new();
        if self.negative {
            s.push('-');
        }
        for c in result {
            s.push(c);
        }
        s
    }

    /// Parse a BigInt from a decimal string (no trailing 'n').
    pub fn from_str(s: &str) -> Option<Self> {
        if s.is_empty() {
            return None;
        }
        let (negative, digits_str) = if s.starts_with('-') {
            (true, &s[1..])
        } else {
            (false, s)
        };
        if digits_str.is_empty() || !digits_str.chars().all(|c| c.is_ascii_digit()) {
            return None;
        }
        // Build magnitude by multiplying by 10 and adding each digit.
        let mut mag: Vec<u32> = Vec::new();
        for ch in digits_str.chars() {
            let d = ch as u32 - '0' as u32;
            mul_by_u32(&mut mag, 10);
            add_u32(&mut mag, d);
        }
        // Remove leading zeros.
        while mag.last() == Some(&0) {
            mag.pop();
        }
        Some(JsBigInt {
            negative: negative && !mag.is_empty(),
            digits: mag,
        })
    }

    pub fn add(&self, other: &JsBigInt) -> JsBigInt {
        if self.negative == other.negative {
            // Same sign: add magnitudes.
            JsBigInt {
                negative: self.negative,
                digits: add_mag(&self.digits, &other.digits),
            }
        } else {
            // Different signs: subtract smaller from larger.
            match cmp_mag(&self.digits, &other.digits) {
                core::cmp::Ordering::Equal => JsBigInt::zero(),
                core::cmp::Ordering::Greater => JsBigInt {
                    negative: self.negative,
                    digits: sub_mag(&self.digits, &other.digits),
                },
                core::cmp::Ordering::Less => JsBigInt {
                    negative: other.negative,
                    digits: sub_mag(&other.digits, &self.digits),
                },
            }
        }
    }

    pub fn sub(&self, other: &JsBigInt) -> JsBigInt {
        let neg_other = JsBigInt {
            negative: !other.negative && !other.is_zero(),
            digits: other.digits.clone(),
        };
        self.add(&neg_other)
    }

    pub fn mul(&self, other: &JsBigInt) -> JsBigInt {
        if self.is_zero() || other.is_zero() {
            return JsBigInt::zero();
        }
        let mut result = vec![0u32; self.digits.len() + other.digits.len()];
        for (i, &a) in self.digits.iter().enumerate() {
            let mut carry = 0u64;
            for (j, &b) in other.digits.iter().enumerate() {
                let prod = a as u64 * b as u64 + result[i + j] as u64 + carry;
                result[i + j] = prod as u32;
                carry = prod >> 32;
            }
            if carry > 0 {
                result[i + other.digits.len()] += carry as u32;
            }
        }
        while result.last() == Some(&0) {
            result.pop();
        }
        JsBigInt {
            negative: self.negative != other.negative && !result.is_empty(),
            digits: result,
        }
    }

    pub fn div(&self, other: &JsBigInt) -> JsBigInt {
        if other.is_zero() {
            return JsBigInt::zero(); // Division by zero → handled by caller
        }
        let (q, _) = div_rem(self, other);
        q
    }

    pub fn rem(&self, other: &JsBigInt) -> JsBigInt {
        if other.is_zero() {
            return JsBigInt::zero();
        }
        let (_, r) = div_rem(self, other);
        r
    }

    /// None when the result would exceed the supported size.
    pub fn pow(&self, exponent: &JsBigInt) -> Option<JsBigInt> {
        let one = JsBigInt { negative: false, digits: alloc::vec![1] };
        let mut left = match exponent.digits[..] {
            [] => return Some(one),
            [count] => count,
            // Only 0, 1 and -1 stay small.
            _ if self.digits.is_empty() || self.digits == [1] => 2 + (exponent.digits[0] & 1),
            _ => return None,
        };
        if self.digits.len() as u64 * left as u64 > 1 << 16 && self.digits != [1] {
            return None;
        }
        let (mut base, mut result) = (self.clone(), one);
        while left > 0 {
            if left & 1 == 1 {
                result = result.mul(&base);
            }
            left >>= 1;
            if left > 0 {
                base = base.mul(&base);
            }
        }
        Some(result)
    }

    /// Two's complement words, sign-extended to `count` words.
    fn words(&self, count: usize) -> Vec<u32> {
        let mut carry = self.negative;
        (0..count).map(|index| {
            let digit = self.digits.get(index).copied().unwrap_or(0);
            if !self.negative {
                return digit;
            }
            let (word, overflow) = (!digit).overflowing_add(carry as u32);
            carry = overflow;
            word
        }).collect()
    }

    fn from_words(mut words: Vec<u32>) -> JsBigInt {
        let negative = words.last().is_some_and(|word| word >> 31 == 1);
        if negative {
            let mut carry = true;
            for word in &mut words {
                let (value, overflow) = (!*word).overflowing_add(carry as u32);
                *word = value;
                carry = overflow;
            }
        }
        while words.last() == Some(&0) {
            words.pop();
        }
        JsBigInt { negative: negative && !words.is_empty(), digits: words }
    }

    pub fn bitwise(&self, other: &JsBigInt, op: fn(u32, u32) -> u32) -> JsBigInt {
        let count = self.digits.len().max(other.digits.len()) + 1;
        Self::from_words(
            self.words(count).into_iter().zip(other.words(count)).map(|(a, b)| op(a, b)).collect(),
        )
    }

    /// Shift left, or right when `left` is false, rounding towards -infinity.
    pub fn shift(&self, by: &JsBigInt, left: bool) -> Option<JsBigInt> {
        let left = left != by.negative;
        let bits = match by.digits[..] {
            [] => return Some(self.clone()),
            [bits] => bits as usize,
            _ => usize::MAX,
        };
        let (skip, bits) = (bits / 32, bits % 32);
        if left {
            if self.digits.is_empty() {
                return Some(self.clone());
            }
            if skip > 1 << 16 {
                return None;
            }
            let mut words = alloc::vec![0; skip];
            let mut carry = 0u64;
            for word in self.words(self.digits.len() + 2) {
                carry |= (word as u64) << bits;
                words.push(carry as u32);
                carry >>= 32;
            }
            return Some(Self::from_words(words));
        }
        let words = self.words(self.digits.len() + 1);
        let fill = if self.negative { u32::MAX } else { 0 };
        let at = |index: usize| words.get(index).copied().unwrap_or(fill) as u64;
        Some(Self::from_words((0..words.len()).map(|index| {
            let index = index.saturating_add(skip);
            ((at(index) | at(index.saturating_add(1)) << 32) >> bits) as u32
        }).collect()))
    }

    pub fn neg(&self) -> JsBigInt {
        JsBigInt {
            negative: !self.negative && !self.is_zero(),
            digits: self.digits.clone(),
        }
    }

    pub fn cmp_val(&self, other: &JsBigInt) -> core::cmp::Ordering {
        use core::cmp::Ordering::*;
        if self.negative != other.negative {
            return if self.negative { Less } else { Greater };
        }
        let mag = cmp_mag(&self.digits, &other.digits);
        if self.negative {
            mag.reverse()
        } else {
            mag
        }
    }

    pub fn to_f64(&self) -> f64 {
        if self.is_zero() {
            return 0.0;
        }
        let mut val = 0.0f64;
        let base = (1u64 << 32) as f64;
        for &d in self.digits.iter().rev() {
            val = val * base + d as f64;
        }
        if self.negative {
            -val
        } else {
            val
        }
    }
}

// ── BigInt arithmetic helpers ──

fn add_mag(a: &[u32], b: &[u32]) -> Vec<u32> {
    let len = a.len().max(b.len());
    let mut result = Vec::with_capacity(len + 1);
    let mut carry = 0u64;
    for i in 0..len {
        let av = *a.get(i).unwrap_or(&0) as u64;
        let bv = *b.get(i).unwrap_or(&0) as u64;
        let sum = av + bv + carry;
        result.push(sum as u32);
        carry = sum >> 32;
    }
    if carry > 0 {
        result.push(carry as u32);
    }
    result
}

fn sub_mag(a: &[u32], b: &[u32]) -> Vec<u32> {
    // Assumes a >= b.
    let mut result = Vec::with_capacity(a.len());
    let mut borrow = 0i64;
    for i in 0..a.len() {
        let av = *a.get(i).unwrap_or(&0) as i64;
        let bv = *b.get(i).unwrap_or(&0) as i64;
        let diff = av - bv - borrow;
        if diff < 0 {
            result.push((diff + (1i64 << 32)) as u32);
            borrow = 1;
        } else {
            result.push(diff as u32);
            borrow = 0;
        }
    }
    while result.last() == Some(&0) {
        result.pop();
    }
    result
}

fn cmp_mag(a: &[u32], b: &[u32]) -> core::cmp::Ordering {
    let al = a.len();
    let bl = b.len();
    if al != bl {
        return al.cmp(&bl);
    }
    for i in (0..al).rev() {
        if a[i] != b[i] {
            return a[i].cmp(&b[i]);
        }
    }
    core::cmp::Ordering::Equal
}

pub(crate) fn mul_by_u32(mag: &mut Vec<u32>, factor: u32) {
    let mut carry = 0u64;
    for d in mag.iter_mut() {
        let prod = *d as u64 * factor as u64 + carry;
        *d = prod as u32;
        carry = prod >> 32;
    }
    if carry > 0 {
        mag.push(carry as u32);
    }
}

pub(crate) fn add_u32(mag: &mut Vec<u32>, val: u32) {
    if mag.is_empty() {
        if val != 0 {
            mag.push(val);
        }
        return;
    }
    let mut carry = val as u64;
    for d in mag.iter_mut() {
        let sum = *d as u64 + carry;
        *d = sum as u32;
        carry = sum >> 32;
        if carry == 0 {
            return;
        }
    }
    if carry > 0 {
        mag.push(carry as u32);
    }
}

fn div_by_u32(mag: &mut Vec<u32>, divisor: u32) -> u32 {
    let mut rem = 0u64;
    for d in mag.iter_mut().rev() {
        let val = (rem << 32) | (*d as u64);
        *d = (val / divisor as u64) as u32;
        rem = val % divisor as u64;
    }
    rem as u32
}

/// Quotient rounded towards zero, and the remainder with the sign of `a`.
fn div_rem(a: &JsBigInt, b: &JsBigInt) -> (JsBigInt, JsBigInt) {
    let trim = |digits: &[u32]| {
        let len = digits.iter().rposition(|&digit| digit != 0).map_or(0, |index| index + 1);
        digits[..len].to_vec()
    };
    let (dividend, divisor) = (trim(&a.digits), trim(&b.digits));
    let (quotient, remainder) = if divisor.is_empty() || cmp_mag(&dividend, &divisor).is_lt() {
        (Vec::new(), dividend)
    } else if let [divisor] = divisor[..] {
        let mut quotient = dividend;
        let remainder = div_by_u32(&mut quotient, divisor);
        (quotient, vec![remainder])
    } else {
        long_division(&dividend, &divisor)
    };
    let signed = |digits: Vec<u32>, negative: bool| {
        let digits = trim(&digits);
        JsBigInt { negative: negative && !digits.is_empty(), digits }
    };
    (signed(quotient, a.negative != b.negative), signed(remainder, a.negative))
}

/// Knuth, The Art of Computer Programming, volume 2, 4.3.1, algorithm D.
/// Needs a divisor of at least two words that is not above the dividend.
fn long_division(dividend: &[u32], divisor: &[u32]) -> (Vec<u32>, Vec<u32>) {
    let shift = divisor[divisor.len() - 1].leading_zeros();
    let shifted = |digits: &[u32]| {
        let mut carry = 0u64;
        let mut words: Vec<u32> = digits.iter().map(|&digit| {
            carry |= (digit as u64) << shift;
            let word = carry as u32;
            carry >>= 32;
            word
        }).collect();
        words.push(carry as u32);
        words
    };
    let mut rest = shifted(dividend);
    let mut by = shifted(divisor);
    by.pop();
    let count = by.len();
    let (high, next) = (by[count - 1] as u64, by[count - 2] as u64);
    let mut quotient = vec![0u32; rest.len() - count];
    for at in (0..quotient.len()).rev() {
        let top = (rest[at + count] as u64) << 32 | rest[at + count - 1] as u64;
        // The estimate is at most two too large, one after this correction.
        let (mut guess, mut left) = (top / high, top % high);
        while guess >> 32 != 0 || guess * next > (left << 32 | rest[at + count - 2] as u64) {
            guess -= 1;
            left += high;
            if left >> 32 != 0 {
                break;
            }
        }
        let (mut carry, mut borrow) = (0u64, false);
        for index in 0..=count {
            carry += guess * by.get(index).copied().unwrap_or(0) as u64;
            let (word, first) = rest[at + index].overflowing_sub(carry as u32);
            let (word, second) = word.overflowing_sub(borrow as u32);
            rest[at + index] = word;
            borrow = first || second;
            carry >>= 32;
        }
        if borrow {
            guess -= 1;
            let mut carry = 0u64;
            for index in 0..=count {
                carry += rest[at + index] as u64 + by.get(index).copied().unwrap_or(0) as u64;
                rest[at + index] = carry as u32;
                carry >>= 32;
            }
        }
        quotient[at] = guess as u32;
    }
    let remainder = (0..count).map(|index| {
        ((rest[index] as u64 | (rest[index + 1] as u64) << 32) >> shift) as u32
    }).collect();
    (quotient, remainder)
}

fn digit_char(d: u32) -> char {
    if d < 10 {
        (b'0' + d as u8) as char
    } else {
        (b'a' + (d - 10) as u8) as char
    }
}

impl fmt::Debug for JsValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            JsValue::Empty => write!(f, "<empty>"),
            JsValue::Undefined => write!(f, "undefined"),
            JsValue::Null => write!(f, "null"),
            JsValue::Bool(b) => write!(f, "{}", b),
            JsValue::Number(n) => write!(f, "{}", format_number(*n)),
            JsValue::String(s) => write!(f, "\"{}\"", s),
            JsValue::Object(_) => write!(f, "[object Object]"),
            JsValue::Array(a) => {
                let arr = a.borrow();
                write!(f, "[Array({})]", arr.length)
            }
            JsValue::BigInt(bi) => write!(f, "{}n", bi.to_string_radix(10)),
            JsValue::Function(func) => {
                let fun = func.borrow();
                if let Some(ref name) = fun.name {
                    write!(f, "function {}()", name)
                } else {
                    write!(f, "function()")
                }
            }
        }
    }
}

/// Global counter used to allocate unique [`JsObject::shape_id`] values.
///
/// This is the foundation of the inline cache system: every JsObject starts
/// with a fresh `shape_id`, and any *structural* change (adding or removing
/// a property, swapping the prototype) re-allocates a new id from this
/// counter.  Sites that read the same property repeatedly can cache the
/// previously observed `shape_id` and skip re-doing the prototype walk on
/// subsequent matching reads.
///
/// Value updates preserve the shape. Cache hits read the current value
/// directly from the holder.
fn next_shape_id() -> u32 {
    use core::sync::atomic::{AtomicU32, Ordering};
    // Start at 1 — `0` is reserved as the "invalid / empty cache" sentinel.
    static NEXT: AtomicU32 = AtomicU32::new(1);
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    if id == 0 {
        // Wrapped around — skip the sentinel.
        NEXT.fetch_add(1, Ordering::Relaxed)
    } else {
        id
    }
}

/// A JavaScript object (property map).
#[derive(Clone, Debug)]
pub struct JsObject {
    pub properties: crate::table::Table<Property>,
    pub prototype: Option<Rc<RefCell<JsObject>>>,
    pub internal_tag: Option<String>,
    /// The `[[PrimitiveValue]]` for wrapper objects (Boolean, Number, String).
    /// Used in abstract equality (`==`) and ToPrimitive coercion so that e.g.
    /// `new Boolean(false) == false` evaluates to `true`.
    pub primitive_value: Option<Box<JsValue>>,
    /// Inline-cache shape identifier.
    ///
    /// Bumped to a fresh value whenever the object's structural layout
    /// *might* change in a way that affects property resolution: a new
    /// own key is observed via [`JsObject::set`]/[`JsObject::set_hidden`],
    /// a key is removed via [`JsObject::delete`], or a property
    /// descriptor is rewritten.  Stays stable across pure value updates
    /// of an existing key.
    ///
    /// Inline caches at `GetPropNamed` sites compare this against a
    /// previously observed value to skip the prototype walk on hit.
    /// Caches that bypass `set`/`delete` and mutate `properties`
    /// directly do **not** invalidate the shape_id; safety in that case
    /// is preserved by the IC re-fetching the value from the cached
    /// holder via a fresh `BTreeMap::get` lookup on every hit, rather
    /// than trusting a snapshotted value clone.
    ///
    /// Zero until somebody asks: most objects are never cached, and drawing
    /// a number for each new property costs more than storing it.
    shape_id: core::cell::Cell<u32>,
    next_property_order: u32,
    extras: Extras<ObjectExtras>,
}

/// Places in an object and its properties for machine code.
pub(crate) const PROPERTIES: usize = core::mem::offset_of!(JsObject, properties);
pub(crate) const PRIMITIVE: usize = core::mem::offset_of!(JsObject, primitive_value);
pub(crate) const VALUE: usize = core::mem::offset_of!(Property, value);
/// Zero for plain data.
pub(crate) const ACCESSORS: usize = core::mem::offset_of!(Property, accessors);

/// A property descriptor.
///
/// Can be either a *data* descriptor (has `value` + `writable`) or an
/// *accessor* descriptor (has `getter` and/or `setter`).  When `getter`
/// or `setter` is `Some`, the property is an accessor — `value` and
/// `writable` are ignored.
#[derive(Clone, Debug)]
pub struct Property {
    /// Creation order for ordinary objects. An integer fits into descriptor
    /// padding, avoiding storage of another copy of every property name.
    pub(crate) order: u32,
    pub value: JsValue,
    pub writable: bool,
    pub enumerable: bool,
    pub configurable: bool,
    /// Getter and setter of an accessor property. Few properties have them,
    /// and scripts create properties all the time.
    pub accessors: Option<Box<Accessors>>,
}

#[derive(Clone, Debug)]
pub struct Accessors {
    pub getter: Option<JsValue>,
    pub setter: Option<JsValue>,
}

impl Property {
    pub fn data(value: JsValue) -> Self {
        Property {
            order: 0,
            value,
            writable: true,
            enumerable: true,
            configurable: true,
            accessors: None,
        }
    }

    pub fn readonly(value: JsValue) -> Self {
        Property {
            order: 0,
            value,
            writable: false,
            enumerable: true,
            configurable: false,
            accessors: None,
        }
    }

    /// `Symbol.toStringTag` of a class: scripts may only define it anew.
    pub fn class_name(name: &str) -> Self {
        Property { writable: false, ..Property::hidden(JsValue::String(name.into())) }
    }

    pub fn hidden(value: JsValue) -> Self {
        Property {
            order: 0,
            value,
            writable: true,
            enumerable: false,
            configurable: true,
            accessors: None,
        }
    }

    /// The accessors with these functions, or none for a data property.
    pub fn pair(getter: Option<JsValue>, setter: Option<JsValue>) -> Option<Box<Accessors>> {
        (getter.is_some() || setter.is_some()).then(|| Box::new(Accessors { getter, setter }))
    }

    pub fn getter(&self) -> Option<&JsValue> {
        self.accessors.as_ref()?.getter.as_ref()
    }

    pub fn setter(&self) -> Option<&JsValue> {
        self.accessors.as_ref()?.setter.as_ref()
    }

    /// Create an accessor property with a getter and/or setter.
    pub fn accessor(getter: Option<JsValue>, setter: Option<JsValue>) -> Self {
        Property {
            order: 0,
            value: JsValue::Undefined,
            writable: false,
            enumerable: true,
            configurable: true,
            accessors: Self::pair(getter, setter),
        }
    }

    /// True if this is an accessor descriptor (has getter or setter).
    pub fn is_accessor(&self) -> bool {
        self.accessors.is_some()
    }
}

impl JsObject {
    pub fn new() -> Self {
        JsObject {
            properties: crate::table::Table::new(),
            prototype: None,
            internal_tag: None,
            primitive_value: None,
            extras: Extras::default(),
            shape_id: core::cell::Cell::new(0),
            next_property_order: 1,
        }
    }

    /// Store native binary payloads outside the JavaScript property table.
    pub fn with_tagged_bytes(tag: &str, bytes: Vec<u8>) -> Self {
        let mut object = Self::with_tag(tag);
        object.buffer_data = Some(Rc::new(RefCell::new(bytes)));
        object
    }

    pub fn tagged_bytes(&self, tag: &str) -> Option<Rc<RefCell<Vec<u8>>>> {
        if self.internal_tag.as_deref() == Some(tag) {
            self.buffer_data.clone()
        } else {
            None
        }
    }

    pub fn with_tag(tag: &str) -> Self {
        JsObject {
            properties: crate::table::Table::new(),
            prototype: None,
            internal_tag: Some(String::from(tag)),
            primitive_value: None,
            extras: Extras::default(),
            shape_id: core::cell::Cell::new(0),
            next_property_order: 1,
        }
    }

    pub fn get(&self, key: &str) -> JsValue {
        self.get_hashed(key, crate::table::hash(key))
    }

    /// `get` with the hash of the name, which is the same for all prototypes.
    fn get_hashed(&self, key: &str, hash: u32) -> JsValue {
        if let Some(prop) = self.properties.get_hashed(key, hash) {
            // Accessor descriptors: getter must be invoked by the VM (not here)
            // because calling a JsFunction requires the VM. We return a sentinel.
            // The VM's get_property_with_proto handles getter invocation.
            if prop.is_accessor() {
                // Return Undefined for accessor without getter
                if prop.getter().is_none() {
                    return JsValue::Undefined;
                }
            }
            return prop.value.clone();
        }
        if let Some(ref proto) = self.prototype {
            return proto.borrow().get_hashed(key, hash);
        }
        JsValue::Undefined
    }

    /// Get the raw property descriptor (for getter/setter detection by the VM).
    pub fn get_property_descriptor(&self, key: &str) -> Option<&Property> {
        if let Some(prop) = self.properties.get(key) {
            return Some(prop);
        }
        None
    }

    /// Walk the prototype chain looking for a property descriptor.
    pub fn find_property_descriptor(&self, key: &str) -> Option<Property> {
        if let Some(prop) = self.properties.get(key) {
            return Some(prop.clone());
        }
        if let Some(ref proto) = self.prototype {
            return proto.borrow().find_property_descriptor(key);
        }
        None
    }

    /// An existing writable data property requires no property-name copy,
    /// prototype search, shape invalidation or descriptor replacement.
    /// Host objects with write hooks and exotic objects still need [[Set]].
    #[inline]
    pub(crate) fn update_own_data(&mut self, key: &str, value: &JsValue) -> bool {
        if self.set_hook.is_some() || self.internal_tag.is_some() {
            return false;
        }
        let Some(prop) = self.properties.get_mut(key) else { return false };
        if !prop.writable || prop.is_accessor() {
            return false;
        }
        prop.value = value.clone();
        true
    }

    pub fn set(&mut self, key: String, value: JsValue) {
        self.set_key(key.into(), value);
    }

    /// `set` with a name whose hash may already be known.
    pub fn set_key(&mut self, key: JsStr, mut value: JsValue) {
        if let Some(hook) = self.set_hook {
            if let Some(filter) = self.filter {
                match filter(self, &key, &value) {
                    Some(accepted) => value = accepted,
                    None => return,
                }
            }
            hook(self.set_hook_data, &key, &value);
        }
        // If the property already exists and is non-writable, reject the write
        // (ES2023 §10.1.2.1 OrdinarySet step 3).  Skip for accessor properties.
        if let Some(existing) = self.properties.get_key_mut(&key) {
            if !existing.writable && existing.getter().is_none() {
                return;
            }
            // Preserve the existing descriptor flags, only update the value.
            // Pure value update on an existing key — does NOT change the
            // structural shape, so inline caches that match on `shape_id`
            // stay valid.  The IC re-reads the value from the holder on
            // every hit, so the new value is observed automatically.
            existing.value = value;
            return;
        }
        self.add_key(key, value);
    }

    /// A new object on the heap, written in place.
    pub(crate) fn allocate(prototype: Option<Rc<RefCell<JsObject>>>) -> Rc<RefCell<JsObject>> {
        let mut slot = Rc::<RefCell<JsObject>>::new_uninit();
        Rc::get_mut(&mut slot).unwrap().write(RefCell::new(JsObject {
            prototype,
            ..JsObject::new()
        }));
        // SAFETY: Written just before.
        unsafe { slot.assume_init() }
    }

    /// Append a data property known to be missing.
    pub(crate) fn add_key(&mut self, key: JsStr, value: JsValue) {
        // New own key — structural change.  Invalidate inline caches.
        self.properties.push_data(key, value, self.next_property_order);
        self.next_property_order = self.next_property_order.saturating_add(1);
        self.shape_id.set(0);
    }

    pub fn set_hidden(&mut self, key: String, value: JsValue) {
        self.define_descriptor(key, Property::hidden(value));
    }

    pub(crate) fn define_descriptor(&mut self, key: String, mut property: Property) {
        property.order = if let Some(old) = self.properties.get(&key) {
            old.order
        } else {
            let order = self.next_property_order;
            self.next_property_order = order.saturating_add(1);
            order
        };
        self.properties.insert(key, property);
        self.invalidate_shape();
    }

    pub fn has(&self, key: &str) -> bool {
        fn search(object: &JsObject, key: &str, hash: u32) -> bool {
            object.properties.get_hashed(key, hash).is_some()
                || object.prototype.as_ref().is_some_and(|proto| search(&proto.borrow(), key, hash))
        }
        search(self, key, crate::table::hash(key))
    }

    pub fn has_own(&self, key: &str) -> bool {
        self.properties.contains_key(key)
            || self.view.as_ref().is_some_and(|view| parse_index(key).is_some_and(|index| index < view.count()))
    }

    /// Number of the present structure, to be remembered by a cache.
    pub(crate) fn shape(&self) -> u32 {
        if self.shape_id.get() == 0 {
            self.shape_id.set(next_shape_id());
        }
        self.shape_id.get()
    }

    /// Whether the structure still is the one with this number.
    #[inline]
    pub(crate) fn has_shape(&self, shape: u32) -> bool {
        shape != 0 && self.shape_id.get() == shape
    }

    /// Invalidate inline caches that may have observed this object's
    /// previous structural shape.
    ///
    /// Internal helpers that mutate `properties` directly (rather than
    /// going through `set` / `delete`) must call this after the
    /// mutation so that `GetPropNamed` inline caches stop returning
    /// stale prototype-walk results.
    #[inline]
    pub fn invalidate_shape(&mut self) {
        self.shape_id.set(0);
    }

    pub fn delete(&mut self, key: &str) -> bool {
        if let Some(prop) = self.properties.get(key) {
            if !prop.configurable {
                return false;
            }
        }
        if self.properties.remove(key).is_some() {
            // Structural change — invalidate inline caches.
            self.shape_id.set(0);
        }
        true
    }

    /// Whether the properties already lie in the order in which they are
    /// listed, under names without a meaning of their own.
    fn lists_as_stored(&self) -> bool {
        let mut last = 0;
        self.view.is_none() && self.properties.iter().all(|(key, property)| {
            let ordinary = match *key.as_bytes() {
                [b'0'..=b'9' | b'+' | 0, ..] | [b'_', b'_', ..] => false,
                _ => true,
            };
            ordinary && property.order >= core::mem::replace(&mut last, property.order.saturating_add(1))
        })
    }

    /// Whether listing and reading the properties only finds plain data and
    /// runs no code.
    pub(crate) fn is_record(&self) -> bool {
        self.internal_tag.is_none() && self.primitive_value.is_none() && self.set_hook.is_none()
            && self.lists_as_stored() && self.properties.iter().all(|(_, property)| !property.is_accessor())
    }

    /// Take over the enumerable properties of a record, except some.
    pub(crate) fn copy_record(&mut self, source: &JsObject, excluded: &[JsStr]) {
        if self.properties.is_empty() {
            self.properties.expect(source.properties.len());
        }
        for (key, property) in source.properties.iter() {
            if !property.enumerable || excluded.contains(key) {
                continue;
            }
            match self.properties.get_key_mut(key) {
                Some(old) => *old = Property { order: old.order, ..Property::data(property.value.clone()) },
                None => self.add_key(key.clone(), property.value.clone()),
            }
        }
    }

    /// ECMAScript OrdinaryOwnPropertyKeys enumerates integer indices in
    /// numeric order before the remaining strings in creation order.
    fn ordered_keys(&self, enumerable: bool, symbols: bool) -> Vec<JsStr> {
        if self.properties.is_empty() && self.view.is_none() {
            return Vec::new();
        }
        if self.lists_as_stored() {
            if symbols {
                return Vec::new();
            }
            let mut keys = Vec::with_capacity(self.properties.len());
            keys.extend(self.properties.iter().filter(|(_, p)| !enumerable || p.enumerable).map(|(key, _)| key.clone()));
            return keys;
        }
        let mut keys: Vec<_> = self.properties.iter()
            .filter(|(k, p)| (!enumerable || p.enumerable) && k.starts_with("__symbol_") == symbols && !k.starts_with(PRIVATE_SLOT))
            .map(|(key, property)| {
                let index = if key.starts_with('0') && key.len() > 1 || key.starts_with('+') {
                    u32::MAX
                } else {
                    key.parse::<u32>().unwrap_or(u32::MAX)
                };
                (index, property.order, key)
            }).collect();
        keys.sort_unstable_by_key(|&(index, order, key)| (index, order, key));
        let elements = self.view.as_ref().filter(|_| !symbols).map_or(0, |view| view.count());
        (0..elements).map(|index| alloc::format!("{index}").into())
            .chain(keys.into_iter().map(|(_, _, key)| key.clone()))
            .collect()
    }

    pub fn keys(&self) -> Vec<JsStr> {
        self.ordered_keys(true, false)
    }

    pub fn own_property_names(&self) -> Vec<JsStr> {
        let mut names = self.ordered_keys(false, false);
        // The slots of the host, see `set_hidden_property`.
        names.retain(|name| {
            !is_mark(name) && (!name.starts_with('\0') || self.properties.get(name.as_str()).is_some_and(|slot| slot.enumerable))
        });
        names
    }

    pub fn own_symbol_keys(&self) -> Vec<JsStr> {
        self.ordered_keys(false, true)
    }
}

/// Whether the engine keeps a state of the object under this name. A script
/// that copies all properties of a frozen object must not copy that. Private
/// fields are no properties for a script either.
pub(crate) fn is_mark(name: &str) -> bool {
    matches!(name, "__non_extensible__" | "__null_proto__") || name.starts_with(PRIVATE_SLOT)
}

/// Begins the name under which an object keeps a private field.
pub(crate) const PRIVATE_SLOT: &str = "__private_slot_";

pub(crate) mod elements;
mod extras;
mod function_props;
pub use elements::Elements;
pub use function_props::FunctionProps;
pub use extras::{Extras, FunctionExtras, ObjectExtras};

/// A JavaScript array with packed and sparse storage.
///
/// Only indices that have actually been written consume memory.
/// `length` is a separate logical value; unset indices return `undefined`
/// without ever being materialised.
#[derive(Clone, Debug)]
pub struct JsArray {
    /// Ordered storage for explicitly set indices.
    pub elements: Elements,
    /// Logical array length (ES2023 §10.4.2).
    pub length: usize,
    pub properties: crate::table::Table<Property>,
    /// Set for subclasses of Array and for the browser's node lists. All
    /// others inherit from the VM's `Array.prototype`.
    pub prototype: Option<Rc<RefCell<JsObject>>>,
}

/// Maximum valid ES array index (2^32 − 2).  Index 2^32 − 1 is a regular
/// property, not an array element (ES2023 §6.1.7).
pub const MAX_ARRAY_INDEX: usize = 0xFFFF_FFFE; // 4294967294

impl JsArray {
    pub fn new() -> Self {
        JsArray {
            elements: Elements::default(),
            length: 0,
            properties: crate::table::Table::new(),
            prototype: None,
        }
    }

    /// Take the last value of an array without holes.
    pub(crate) fn pop_dense(&mut self) -> Option<JsValue> {
        let (_, value) = self.elements.dense(self.length)?.pop_back()?;
        self.length -= 1;
        Some(value)
    }

    /// Take the first value of an array without holes.
    pub(crate) fn shift_dense(&mut self) -> Option<JsValue> {
        let run = self.elements.dense(self.length)?;
        let (_, value) = run.pop_front()?;
        for (index, _) in run.iter_mut() {
            *index -= 1;
        }
        self.length -= 1;
        Some(value)
    }

    /// Create from a dense Vec (e.g. array literal `[1, 2, 3]`).
    /// Exchange all elements; properties and prototype stay.
    pub fn replace_all(&mut self, values: Vec<JsValue>) {
        let new = Self::from_vec(values);
        self.elements = new.elements;
        self.length = new.length;
    }

    pub fn from_vec(v: Vec<JsValue>) -> Self {
        let len = v.len();
        let packed = v.iter().position(|v| matches!(v, JsValue::Empty)).unwrap_or(len);
        let mut map = Elements::with_capacity(packed);
        for (i, val) in v.into_iter().enumerate() {
            if !matches!(val, JsValue::Empty) {
                map.insert(i, val);
            }
        }
        JsArray {
            elements: map,
            length: len,
            properties: crate::table::Table::new(),
            prototype: None,
        }
    }

    /// Get element at `index`.  Returns `Undefined` for unset indices.
    pub fn get(&self, index: usize) -> JsValue {
        self.elements
            .get(&index)
            .cloned()
            .unwrap_or(JsValue::Undefined)
    }

    /// Set element at `index`.  Updates `length` if needed.
    /// No memory is allocated for intervening unset indices.
    pub fn set(&mut self, index: usize, value: JsValue) {
        self.elements.insert(index, value);
        if index >= self.length {
            self.length = index + 1;
        }
    }

    /// Returns true if `index` has been explicitly set (distinguishes
    /// a hole from an explicit `undefined` value).
    pub fn has(&self, index: usize) -> bool {
        self.elements.contains_key(&index)
    }

    /// Delete element at `index` (creates a hole).  Does NOT change `length`.
    pub fn delete(&mut self, index: usize) -> bool {
        self.elements.remove(&index);
        true
    }

    /// Append a value at the end (at the current `length`).
    pub fn push(&mut self, value: JsValue) {
        let idx = self.length;
        self.elements.insert(idx, value);
        self.length = idx + 1;
    }

    /// Remove and return the last element.
    pub fn pop(&mut self) -> JsValue {
        if self.length == 0 {
            return JsValue::Undefined;
        }
        self.length -= 1;
        self.elements
            .remove(&self.length)
            .unwrap_or(JsValue::Undefined)
    }

    /// Logical length.
    pub fn len(&self) -> usize {
        self.length
    }

    /// Set the logical length.  Removes entries >= `new_len`.
    pub fn set_length(&mut self, new_len: usize) {
        if new_len < self.length {
            // Truncate while honoring non-configurable numeric properties.
            let mut effective_new_len = new_len;
            for (key, prop) in self.properties.iter().filter(|(_, prop)| !prop.configurable) {
                if let Some(index) = parse_index(key) {
                    effective_new_len = effective_new_len.max(index + 1);
                }
            }

            self.elements.truncate(effective_new_len);

            let prop_keys_to_remove: Vec<JsStr> = self
                .properties
                .iter()
                .filter_map(|(k, prop)| {
                    parse_index(k).and_then(|idx| {
                        if idx >= effective_new_len && prop.configurable {
                            Some(k.clone())
                        } else {
                            None
                        }
                    })
                })
                .collect();
            for key in prop_keys_to_remove {
                self.properties.remove(&key);
            }
            self.length = effective_new_len;
            return;
        }
        self.length = new_len;
    }

    /// Number of actually stored elements (not the logical length).
    pub fn count(&self) -> usize {
        self.elements.len()
    }

    /// Iterate over all (index, &value) pairs that actually exist,
    /// in ascending index order.  Holes are skipped.
    pub fn iter_entries(&self) -> impl Iterator<Item = (usize, &JsValue)> {
        self.elements.iter().map(|(&k, v)| (k, v))
    }

    /// Collect all values in index order as a dense Vec (for interop with
    /// code that needs a contiguous slice, e.g. function call args).
    /// Holes are filled with Undefined.
    pub fn to_dense_vec(&self) -> Vec<JsValue> {
        if self.length == 0 {
            return Vec::new();
        }
        let mut v = Vec::with_capacity(self.length.min(4096));
        for i in 0..self.length {
            v.push(self.elements.get(&i).cloned().unwrap_or(JsValue::Undefined));
        }
        v
    }

    /// Move all elements to the end of `out`, holes as undefined.
    pub(crate) fn move_to(mut self, out: &mut Vec<JsValue>) {
        out.reserve(self.length.min(4096));
        for i in 0..self.length {
            out.push(self.elements.get_mut(&i).map_or(JsValue::Undefined, |value| {
                core::mem::replace(value, JsValue::Undefined)
            }));
        }
    }

    /// Append all elements of another array, holes as undefined.
    pub(crate) fn extend_from(&mut self, other: &JsArray) {
        for i in 0..other.length {
            self.push(other.elements.get(&i).cloned().unwrap_or(JsValue::Undefined));
        }
    }

    /// Collect only the actually-set values in index order (no holes).
    pub fn values_vec(&self) -> Vec<JsValue> {
        self.elements.values().cloned().collect()
    }

    /// Retain values in index order and compact the array to a dense layout.
    pub fn retain_values_dense<F>(&mut self, mut keep: F)
    where
        F: FnMut(&JsValue) -> bool,
    {
        let kept: Vec<JsValue> = self
            .elements
            .values()
            .filter(|value| keep(value))
            .cloned()
            .collect();
        self.elements.clear();
        self.length = 0;
        for value in kept {
            self.push(value);
        }
    }

    /// Remove element at index and shift higher indices down by 1
    /// (used by `shift`, `splice`).
    pub fn remove_and_shift(&mut self, index: usize) -> JsValue {
        if let Some(run) = self.elements.dense(self.length) {
            if let Some((_, removed)) = run.remove(index) {
                for (key, _) in run.range_mut(index..) {
                    *key -= 1;
                }
                self.length -= 1;
                return removed;
            }
        }
        let removed = self.elements.remove(&index).unwrap_or(JsValue::Undefined);
        // Collect keys > index and shift them down.
        let to_shift: Vec<(usize, JsValue)> = self
            .elements
            .range((index + 1)..)
            .map(|(&k, v)| (k, v.clone()))
            .collect();
        for (k, v) in to_shift {
            self.elements.remove(&k);
            self.elements.insert(k - 1, v);
        }
        if self.length > 0 {
            self.length -= 1;
        }
        removed
    }

    /// Insert value at index and shift higher indices up by 1
    /// (used by `unshift`, `splice`).
    pub fn insert_and_shift(&mut self, index: usize, value: JsValue) {
        if let Some(run) = self.elements.dense(self.length) {
            if index <= run.len() {
                run.insert(index, (index, value));
                for (key, _) in run.range_mut(index + 1..) {
                    *key += 1;
                }
                self.length += 1;
                return;
            }
        }
        // Shift existing entries at index..length up by 1.
        let to_shift: Vec<(usize, JsValue)> = self
            .elements
            .range(index..)
            .map(|(&k, v)| (k, v.clone()))
            .rev()
            .collect();
        for (k, v) in to_shift {
            self.elements.remove(&k);
            self.elements.insert(k + 1, v);
        }
        self.elements.insert(index, value);
        self.length += 1;
    }

    /// Clear all elements and set length to 0.
    pub fn clear(&mut self) {
        self.elements.clear();
        self.length = 0;
    }

    /// Reverse elements in place.
    pub fn reverse(&mut self) {
        if let Some(run) = self.elements.dense(self.length) {
            run.make_contiguous().reverse();
            for (index, entry) in run.iter_mut().enumerate() {
                entry.0 = index;
            }
            return;
        }
        let entries: Vec<(usize, JsValue)> =
            self.elements.iter().map(|(&k, v)| (k, v.clone())).collect();
        self.elements.clear();
        for (k, v) in entries {
            self.elements.insert(self.length - 1 - k, v);
        }
    }
}

/// A captured binding shared by all closures over the same variable.
pub type CapturedCell = RefCell<JsValue>;

/// Variables a function captured. All of its calls share the list.
pub type Captures = Rc<Vec<Rc<CapturedCell>>>;

/// Compiled or native JavaScript function.
#[derive(Clone)]
pub struct JsFunction {
    pub name: Option<JsStr>,
    pub kind: FnKind,
    /// The function object's own `[[Prototype]]` for static inheritance
    /// (`Object.setPrototypeOf(SubClass, SuperClass)`).
    pub object_proto: Option<JsValue>,
    pub this_binding: Option<JsValue>,
    /// Captured upvalue cells — shared `Rc<CapturedCell>` for each closed-over variable.
    pub upvalues: Captures,
    /// The function's `.prototype` object (instance methods for classes, shared across `new` calls).
    pub prototype: Option<Rc<RefCell<JsObject>>>,
    /// Own properties stored directly on the function (e.g. static class methods).
    pub own_props: FunctionProps,
    /// Explicit arity for native functions (overrides params.len() for Function.length).
    pub arity: Option<u32>,
    /// Bound arguments and other parts that few functions have.
    pub extras: Extras<FunctionExtras>,
}

impl fmt::Debug for JsFunction {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "JsFunction({:?})", self.name)
    }
}

/// Function implementation: either bytecode or a native Rust function.
#[derive(Clone)]
pub enum FnKind {
    Bytecode(Rc<Chunk>),
    Native(fn(&mut crate::vm::Vm, &[JsValue]) -> JsValue),
}

impl FnKind {
    /// Returns true if this is an arrow function (no own `prototype`).
    pub fn is_arrow(&self) -> bool {
        match self {
            FnKind::Bytecode(ch) => ch.is_arrow,
            FnKind::Native(_) => false,
        }
    }
}

// ── Constructors ──

impl JsValue {
    /// A string value from owned, borrowed or already shared text.
    #[inline]
    pub fn string(text: impl Into<JsStr>) -> Self {
        JsValue::String(text.into())
    }

    /// Like `to_js_string`, sharing the text of a string value.
    pub fn to_js_text(&self) -> JsStr {
        match self {
            JsValue::String(text) => text.clone(),
            other => other.to_js_string().into(),
        }
    }

    /// Create a new empty JS object wrapped in Rc<RefCell>.
    pub fn new_object() -> JsValue {
        JsValue::Object(Rc::new(RefCell::new(JsObject::new())))
    }

    /// Create a new JS array from elements.
    pub fn new_array(elements: Vec<JsValue>) -> JsValue {
        JsValue::Array(Rc::new(RefCell::new(JsArray::from_vec(elements))))
    }

    /// Create a new JS function.
    pub fn new_function(func: JsFunction) -> JsValue {
        JsValue::Function(Rc::new(RefCell::new(func)))
    }
}

// ── Type checks ──

impl JsValue {
    pub fn is_undefined(&self) -> bool {
        matches!(self, JsValue::Undefined)
    }

    pub fn is_null(&self) -> bool {
        matches!(self, JsValue::Null)
    }

    pub fn is_nullish(&self) -> bool {
        matches!(self, JsValue::Undefined | JsValue::Null)
    }

    pub fn is_number(&self) -> bool {
        matches!(self, JsValue::Number(_))
    }

    pub fn is_string(&self) -> bool {
        matches!(self, JsValue::String(_))
    }

    pub fn is_bool(&self) -> bool {
        matches!(self, JsValue::Bool(_))
    }

    pub fn is_object(&self) -> bool {
        matches!(self, JsValue::Object(_))
    }

    pub fn is_array(&self) -> bool {
        matches!(self, JsValue::Array(_))
    }

    /// Something that can be called, also a proxy of a function.
    pub fn is_function(&self) -> bool {
        match self {
            JsValue::Function(_) => true,
            JsValue::Object(object) => proxies_function(&object.borrow()),
            _ => false,
        }
    }

    // ── Type conversions (ECMAScript abstract operations) ──

    /// ToBoolean
    pub fn to_boolean(&self) -> bool {
        match self {
            JsValue::Empty => false,
            JsValue::Undefined | JsValue::Null => false,
            JsValue::Bool(b) => *b,
            JsValue::Number(n) => *n != 0.0 && !n.is_nan(),
            JsValue::String(s) => !s.is_empty(),
            JsValue::Object(o) => !o.try_borrow().is_ok_and(|o| o.internal_tag.as_deref() == Some(HTML_DDA_TAG)),
            JsValue::Array(_) | JsValue::Function(_) => true,
            JsValue::BigInt(bi) => !bi.is_zero(),
        }
    }

    /// ToNumber
    pub fn to_number(&self) -> f64 {
        match self {
            JsValue::Empty => f64::NAN,
            JsValue::Undefined => f64::NAN,
            JsValue::Null => 0.0,
            JsValue::Bool(true) => 1.0,
            JsValue::Bool(false) => 0.0,
            JsValue::Number(n) => *n,
            JsValue::String(s) => parse_js_float(s),
            JsValue::Object(obj) => {
                // Wrapper objects (new Number/String/Boolean) — unwrap primitive value.
                if let Some(prim) = &obj.borrow().primitive_value {
                    return prim.to_number();
                }
                f64::NAN
            }
            JsValue::Array(_) | JsValue::Function(_) => f64::NAN,
            JsValue::BigInt(bi) => bi.to_f64(),
        }
    }

    /// ToString
    pub fn to_js_string(&self) -> String {
        match self {
            JsValue::Empty => String::new(),
            JsValue::Undefined => String::from("undefined"),
            JsValue::Null => String::from("null"),
            JsValue::Bool(true) => String::from("true"),
            JsValue::Bool(false) => String::from("false"),
            JsValue::Number(n) => format_number(*n),
            JsValue::String(s) => s.clone().into(),
            JsValue::Object(obj) => {
                if let Some(prim) = &obj.borrow().primitive_value {
                    return prim.to_js_string();
                }
                String::from("[object Object]")
            }
            JsValue::Array(a) => {
                let arr = a.borrow();
                let mut out = String::new();
                for i in 0..arr.length {
                    if i > 0 {
                        out.push(',');
                    }
                    if let Some(v) = arr.elements.get(&i) {
                        match v {
                            JsValue::Undefined | JsValue::Null => {}
                            _ => out.push_str(&v.to_js_string()),
                        }
                    }
                }
                out
            }
            JsValue::Function(f) => {
                let fun = f.borrow();
                if let Some(ref name) = fun.name {
                    format!("function {}() {{ [native code] }}", name)
                } else {
                    String::from("function() { [native code] }")
                }
            }
            // The literal suffix belongs only to source and Debug output.
            JsValue::BigInt(bi) => bi.to_string_radix(10),
        }
    }

    /// typeof operator result
    pub fn type_of(&self) -> &'static str {
        match self {
            JsValue::Empty => "undefined",
            JsValue::Undefined => "undefined",
            JsValue::Null => "object", // historical JS quirk
            JsValue::Bool(_) => "boolean",
            JsValue::Number(_) => "number",
            JsValue::BigInt(_) => "bigint",
            JsValue::String(s) => {
                // Symbols are represented as strings with "__symbol__" or
                // "__symbol_global__" prefix (for Symbol.for() values).
                if s.starts_with("__symbol_") {
                    "symbol"
                } else {
                    "string"
                }
            }
            JsValue::Object(obj) => {
                let o = obj.borrow();
                match o.internal_tag.as_deref() {
                    Some("__symbol__") => "symbol",
                    Some(HTML_DDA_TAG) => "undefined",
                    Some(crate::vm::native_proxy::PROXY_TAG) if proxies_function(&o) => "function",
                    _ => "object",
                }
            }
            JsValue::Array(_) => "object",
            JsValue::Function(_) => "function",
        }
    }

    /// Abstract equality (==)
    pub fn abstract_eq(&self, other: &JsValue) -> bool {
        match (self, other) {
            (JsValue::Empty, JsValue::Empty) => true,
            (JsValue::Undefined, JsValue::Undefined) => true,
            (JsValue::Null, JsValue::Null) => true,
            (JsValue::Undefined, JsValue::Null) | (JsValue::Null, JsValue::Undefined) => true,
            (JsValue::Number(a), JsValue::Number(b)) => *a == *b,
            (JsValue::String(a), JsValue::String(b)) => *a == *b,
            (JsValue::Bool(a), JsValue::Bool(b)) => *a == *b,
            (JsValue::BigInt(a), JsValue::BigInt(b)) => a == b,
            (JsValue::BigInt(_), JsValue::Number(_) | JsValue::String(_))
            | (JsValue::Number(_) | JsValue::String(_), JsValue::BigInt(_)) => {
                self.to_number() == other.to_number()
            }
            (JsValue::Number(_), JsValue::String(_)) => self.to_number() == other.to_number(),
            (JsValue::String(_), JsValue::Number(_)) => self.to_number() == other.to_number(),
            (JsValue::Bool(_), _) => JsValue::Number(self.to_number()).abstract_eq(other),
            (_, JsValue::Bool(_)) => self.abstract_eq(&JsValue::Number(other.to_number())),
            // Object identity via Rc pointer equality (same-type)
            (JsValue::Object(a), JsValue::Object(b)) => Rc::ptr_eq(a, b),
            (JsValue::Array(a), JsValue::Array(b)) => Rc::ptr_eq(a, b),
            (JsValue::Function(a), JsValue::Function(b)) => Rc::ptr_eq(a, b),
            (JsValue::Object(o), JsValue::Undefined | JsValue::Null)
            | (JsValue::Undefined | JsValue::Null, JsValue::Object(o)) => {
                o.borrow().internal_tag.as_deref() == Some(HTML_DDA_TAG)
            }
            // Object vs primitive: apply ToPrimitive via [[PrimitiveValue]] if present.
            (JsValue::Object(obj), _) => {
                if let Some(prim) = &obj.borrow().primitive_value {
                    let prim_clone = (**prim).clone();
                    prim_clone.abstract_eq(other)
                } else {
                    false
                }
            }
            (_, JsValue::Object(obj)) => {
                if let Some(prim) = &obj.borrow().primitive_value {
                    let prim_clone = (**prim).clone();
                    self.abstract_eq(&prim_clone)
                } else {
                    false
                }
            }
            _ => false,
        }
    }

    /// Strict equality (===)
    pub fn strict_eq(&self, other: &JsValue) -> bool {
        match (self, other) {
            (JsValue::Empty, JsValue::Empty) => true,
            (JsValue::Undefined, JsValue::Undefined) => true,
            (JsValue::Null, JsValue::Null) => true,
            (JsValue::Number(a), JsValue::Number(b)) => *a == *b,
            (JsValue::String(a), JsValue::String(b)) => *a == *b,
            (JsValue::Bool(a), JsValue::Bool(b)) => *a == *b,
            (JsValue::BigInt(a), JsValue::BigInt(b)) => a == b,
            (JsValue::Object(a), JsValue::Object(b)) => Rc::ptr_eq(a, b),
            (JsValue::Array(a), JsValue::Array(b)) => Rc::ptr_eq(a, b),
            (JsValue::Function(a), JsValue::Function(b)) => Rc::ptr_eq(a, b),
            _ => false,
        }
    }

    /// Get a property (works on objects, arrays, strings).
    pub fn get_property(&self, key: &str) -> JsValue {
        match self {
            JsValue::Object(obj) => {
                let o = obj.borrow();
                let hash = crate::table::hash(key);
                if let Some(prop) = o.properties.get_hashed(key, hash) {
                    return prop.value.clone();
                }
                if let Some(prim) = &o.primitive_value {
                    if let JsValue::String(s) = prim.as_ref() {
                        if key == "length" {
                            return JsValue::Number(s.unit_len() as f64);
                        }
                        if let Some(idx) = parse_index(key) {
                            if let Some(unit) = s.char_at(idx) {
                                return JsValue::String(unit.into());
                            }
                        }
                    }
                }
                if let Some(ref proto) = o.prototype {
                    return proto.borrow().get_hashed(key, hash);
                }
                JsValue::Undefined
            }
            JsValue::Array(arr) => {
                let a = arr.borrow();
                if key == "length" {
                    return JsValue::Number(a.len() as f64);
                }
                if let Some(idx) = parse_index(key) {
                    if idx <= MAX_ARRAY_INDEX {
                        return a.get(idx);
                    }
                    // Indices > MAX_ARRAY_INDEX are regular properties.
                    if let Some(prop) = a.properties.get(key) {
                        return prop.value.clone();
                    }
                    return JsValue::Undefined;
                }
                if let Some(prop) = a.properties.get(key) {
                    return prop.value.clone();
                }
                JsValue::Undefined
            }
            JsValue::String(s) => {
                if key == "length" {
                    return JsValue::Number(s.unit_len() as f64);
                }
                if let Some(idx) = parse_index(key) {
                    if let Some(unit) = s.char_at(idx) {
                                return JsValue::String(unit.into());
                            }
                }
                JsValue::Undefined
            }
            JsValue::Bool(_) => {
                if key == "toString" {
                    return JsValue::Function(Rc::new(RefCell::new(JsFunction {
                        name: Some(String::from("toString").into()),
                        kind: FnKind::Native(crate::vm::native_globals::boolean_to_string),
                        object_proto: None,
                        this_binding: Some(self.clone()),
                        upvalues: Captures::default(),
                        prototype: None,
                        own_props: Default::default(),
                        arity: None,
                        extras: Default::default(),
                    })));
                }
                if key == "valueOf" {
                    return JsValue::Function(Rc::new(RefCell::new(JsFunction {
                        name: Some(String::from("valueOf").into()),
                        kind: FnKind::Native(crate::vm::native_globals::boolean_value_of),
                        object_proto: None,
                        this_binding: Some(self.clone()),
                        upvalues: Captures::default(),
                        prototype: None,
                        own_props: Default::default(),
                        arity: None,
                        extras: Default::default(),
                    })));
                }
                JsValue::Undefined
            }
            JsValue::BigInt(_) => {
                // BigInt primitive auto-boxing: provide toString/valueOf.
                if key == "toString" {
                    return JsValue::Function(Rc::new(RefCell::new(JsFunction {
                        name: Some(String::from("toString").into()),
                        kind: FnKind::Native(bigint_to_string_native),
                        object_proto: None,
                        this_binding: Some(self.clone()),
                        upvalues: Captures::default(),
                        prototype: None,
                        own_props: Default::default(),
                        arity: None,
                        extras: Default::default(),
                    })));
                }
                if key == "valueOf" {
                    return JsValue::Function(Rc::new(RefCell::new(JsFunction {
                        name: Some(String::from("valueOf").into()),
                        kind: FnKind::Native(bigint_value_of_native),
                        object_proto: None,
                        this_binding: Some(self.clone()),
                        upvalues: Captures::default(),
                        prototype: None,
                        own_props: Default::default(),
                        arity: None,
                        extras: Default::default(),
                    })));
                }
                JsValue::Undefined
            }
            _ => JsValue::Undefined,
        }
    }

    /// Set a property.
    pub fn set_property(&self, key: String, value: JsValue) {
        match self {
            JsValue::Object(obj) => {
                let mut borrowed = obj.borrow_mut();
                if borrowed.internal_tag.as_deref()
                    == Some(crate::vm::native_typed_array::TYPED_ARRAY_TAG)
                {
                    if let Some(idx) = parse_index(&key) {
                        let _ = crate::vm::native_typed_array::typed_array_set_index(
                            &borrowed,
                            idx,
                            &value,
                        );
                        return;
                    }
                }
                borrowed.set(key, value);
            }
            JsValue::Array(arr) => {
                let mut a = arr.borrow_mut();
                if let Some(idx) = parse_index(&key) {
                    if idx <= MAX_ARRAY_INDEX {
                        a.set(idx, value);
                    } else {
                        a.properties.insert(key, Property::data(value));
                    }
                } else if key == "length" {
                    if let JsValue::Number(n) = &value {
                        let new_len = *n as usize;
                        a.set_length(new_len);
                    }
                } else {
                    // Private fields are in no list of keys.
                    let enumerable = !key.starts_with(PRIVATE_SLOT);
                    a.properties.insert(key, Property { enumerable, ..Property::data(value) });
                }
            }
            JsValue::Function(f) => {
                let deleted_key = alloc::format!("__deleted_builtin_{}", key);
                f.borrow_mut().own_props.remove(&deleted_key);
                // ES2023 §10.2.4: name and length are non-writable, configurable.
                // Reject writes to these built-in properties (silent in sloppy mode).
                if key == "name" || key == "length" {
                    // Only allow if explicitly set via own_props already (defineProperty path)
                    if !f.borrow().own_props.contains_key(&key) {
                        return;
                    }
                }
                if key == "prototype" {
                    let mut func = f.borrow_mut();
                    match &value {
                        JsValue::Object(obj) => func.prototype = Some(obj.clone()),
                        _ => func.prototype = None,
                    }
                    func.own_props.insert(key, value);
                    return;
                }
                f.borrow_mut().own_props.insert(key, value);
            }
            _ => {} // silently ignore
        }
    }

    /// Set a non-enumerable own property.
    pub fn set_hidden_property(&self, key: String, value: JsValue) {
        match self {
            JsValue::Object(obj) => obj.borrow_mut().set_hidden(key, value),
            JsValue::Array(arr) => {
                arr.borrow_mut()
                    .properties
                    .insert(key, Property::hidden(value));
            }
            JsValue::Function(func) => {
                let mut f = func.borrow_mut();
                f.own_props.insert(key.clone(), value);
                f.own_props.insert(
                    alloc::format!("__desc_enumerable_{}", key),
                    JsValue::Bool(false),
                );
            }
            _ => {}
        }
    }

    /// Delete a property.
    pub fn delete_property(&self, key: &str) -> bool {
        match self {
            JsValue::Object(obj) => obj.borrow_mut().delete(key),
            JsValue::Array(arr) => {
                if let Some(idx) = parse_index(key) {
                    if idx <= MAX_ARRAY_INDEX {
                        let mut a = arr.borrow_mut();
                        if let Some(prop) = a.properties.get(key) {
                            if !prop.configurable {
                                return false;
                            }
                        }
                        a.properties.remove(key);
                        return a.delete(idx);
                    }
                }
                arr.borrow_mut().properties.remove(key);
                true
            }
            JsValue::Function(f) => {
                let mut func = f.borrow_mut();
                if key == "name" || key == "length" || key == "prototype" {
                    if func.own_props.contains_key(key) {
                        func.own_props.remove(key);
                    } else {
                        func.own_props.insert(
                            alloc::format!("__deleted_builtin_{}", key),
                            JsValue::Bool(true),
                        );
                    }
                    return true;
                }
                func.own_props.remove(key);
                true
            }
            _ => true,
        }
    }
}

fn parse_index(s: &str) -> Option<usize> {
    if s.is_empty() {
        return None;
    }
    let mut n: usize = 0;
    for b in s.bytes() {
        if b < b'0' || b > b'9' {
            return None;
        }
        n = n.checked_mul(10)?.checked_add((b - b'0') as usize)?;
    }
    Some(n)
}

/// Parse a string to f64 (no_std compatible).
pub fn parse_js_float(s: &str) -> f64 {
    let s = s.trim_matches(crate::regexp::is_whitespace);
    if s.is_empty() {
        return 0.0;
    }
    if s == "Infinity" || s == "+Infinity" {
        return f64::INFINITY;
    }
    if s == "-Infinity" {
        return f64::NEG_INFINITY;
    }
    if s == "NaN" {
        return f64::NAN;
    }

    if let [b'0', base, _, ..] = s.as_bytes() {
        let radix = match base {
            b'x' | b'X' => 16,
            b'o' | b'O' => 8,
            b'b' | b'B' => 2,
            _ => 0,
        };
        if radix != 0 {
            return parse_digits(&s[2..], radix);
        }
    }

    // Rust core converts the entire decimal in one rounding step. Summing
    // individual fractional digits can shift a literal by one ULP and make
    // a computed numeric property key differ from its literal counterpart.
    // Reject the additional spellings of infinity accepted by FromStr.
    if s.bytes().any(|b| b.is_ascii_alphabetic() && b != b'e' && b != b'E') {
        return f64::NAN;
    }
    s.parse::<f64>().unwrap_or(f64::NAN)
}

fn parse_digits(s: &str, radix: u32) -> f64 {
    s.chars().try_fold(0.0, |value, c| Some(value * f64::from(radix) + f64::from(c.to_digit(radix)?))).unwrap_or(f64::NAN)
}

/// Format a number for JavaScript string output.
pub fn format_number(n: f64) -> String {
    if n.is_nan() {
        return String::from("NaN");
    }
    if n.is_infinite() {
        return if n > 0.0 {
            String::from("Infinity")
        } else {
            String::from("-Infinity")
        };
    }
    if n == 0.0 {
        return String::from("0");
    }

    // Integer check
    if n == (n as i64) as f64 && n.abs() < 1e15 {
        return format_i64(n as i64);
    }

    // Float formatting
    format_float(n)
}

fn format_i64(n: i64) -> String {
    let mut out = String::new();
    push_i64(&mut out, n);
    out
}

/// Append a whole number.
fn push_i64(out: &mut String, n: i64) {
    let mut buffer = [0; 20];
    let (mut at, mut rest) = (buffer.len(), n.unsigned_abs());
    loop {
        at -= 1;
        buffer[at] = b'0' + (rest % 10) as u8;
        rest /= 10;
        if rest == 0 {
            break;
        }
    }
    if n < 0 {
        out.push('-');
    }
    out.push_str(core::str::from_utf8(&buffer[at..]).unwrap_or_default());
}

/// Append a number as `format_number` writes it.
pub(crate) fn push_number(out: &mut String, n: f64) {
    if n == (n as i64) as f64 && n.abs() < 1e15 {
        push_i64(out, n as i64);
    } else {
        out.push_str(&format_number(n));
    }
}

pub(crate) mod decimal;

fn format_float(n: f64) -> String {
    if !(1e-6..1e21).contains(&n.abs()) {
        return decimal::scientific(n, None, false);
    }

    decimal::shortest(n)
}

// ── BigInt primitive method natives ──

fn bigint_to_string_native(vm: &mut crate::vm::Vm, args: &[JsValue]) -> JsValue {
    let this = vm.current_this.clone();
    let radix = args.first().map(|v| v.to_number() as u32).unwrap_or(10);
    if let JsValue::BigInt(bi) = &this {
        JsValue::String(bi.to_string_radix(if radix >= 2 && radix <= 36 { radix } else { 10 }).into())
    } else {
        JsValue::String(String::from("0").into())
    }
}

fn bigint_value_of_native(vm: &mut crate::vm::Vm, _args: &[JsValue]) -> JsValue {
    vm.current_this.clone()
}

#[cfg(test)]
mod big_int_tests {
    use super::*;

    #[test]
    fn division_matches_128_bit_arithmetic() {
        let big = |value: i128| JsBigInt::from_str(&alloc::format!("{value}")).unwrap();
        let mut state = 0x9e37_79b9_7f4a_7c15u64;
        let mut random = || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            // Words of all zeros and all ones reach the rare corrections.
            match state >> 61 {
                0 => 0,
                1 => u64::MAX,
                2 => 0xffff_ffff,
                3 => 0xffff_ffff_0000_0000,
                4 => 0x8000_0000_0000_0000,
                _ => state.rotate_left(23),
            }
        };
        for round in 0..200_000u32 {
            let wide = |high: u64, low: u64| ((high as u128) << 64 | low as u128) as i128;
            let a = wide(random(), random()) >> (round % 90);
            let b = wide(random(), random()) >> (round / 90 % 120);
            if b == 0 || (a == i128::MIN && b == -1) {
                continue;
            }
            assert_eq!(big(a).div(&big(b)).to_string_radix(10), alloc::format!("{}", a / b), "{a} / {b}");
            assert_eq!(big(a).rem(&big(b)).to_string_radix(10), alloc::format!("{}", a % b), "{a} % {b}");
        }
    }

    #[test]
    fn long_division_restores_the_dividend() {
        let base = JsBigInt::from_str("987654321098765432109876543210987654321").unwrap();
        let a = base.pow(&JsBigInt::from_i64(40)).unwrap();
        for exponent in 1..40 {
            let b = base.pow(&JsBigInt::from_i64(exponent)).unwrap().add(&JsBigInt::from_i64(7));
            let (quotient, remainder) = (a.div(&b), a.rem(&b));
            assert!(remainder.cmp_val(&b).is_lt());
            assert!(quotient.mul(&b).add(&remainder).cmp_val(&a).is_eq());
        }
    }
}

/// A proxy keeps being callable when it is revoked, but then has no target.
fn proxies_function(object: &JsObject) -> bool {
    object.internal_tag.as_deref() == Some(crate::vm::native_proxy::PROXY_TAG)
        && object.properties.get("__target").is_some_and(|target| target.value.is_function())
}
