//! Round numbers for an axis.
use alloc::vec::Vec;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Scale {
    pub low: f64,
    pub high: f64,
    pub step: f64,
}

impl Scale {
    /// Reaches around all values. `least` and `most` are fixed by the user, `steps` is how
    /// many lines have room. `None` when there is nothing that could be drawn.
    pub fn new(low: f64, high: f64, zero: bool, least: Option<f64>, most: Option<f64>, steps: usize) -> Option<Scale> {
        let (mut low, mut high) = (low, high);
        // Far from zero, small changes would not be seen
        if zero || low > 0.0 && low < high * 5.0 / 6.0 || low == high {
            low = low.min(0.0);
        }
        if zero || high < 0.0 && high > low * 5.0 / 6.0 || low == high {
            high = high.max(0.0);
        }
        let ends = (least.filter(|n| n.is_finite()), most.filter(|n| n.is_finite()));
        (low, high) = (ends.0.unwrap_or(low), ends.1.unwrap_or(high));
        if high <= low {
            high = low + if low == 0.0 { 1.0 } else { libm::fabs(low) };
        }
        let span = high - low;
        if !span.is_finite() || span <= libm::fabs(high).max(libm::fabs(low)) * 1e-12 {
            return None;
        }
        let rough = span / steps.clamp(1, 20) as f64;
        let power = libm::pow(10.0, libm::floor(libm::log10(rough)));
        if !power.is_finite() || power <= 0.0 {
            return None;
        }
        let step = [1.0, 2.0, 5.0, 10.0].into_iter().map(|n| n * power).find(|&s| s >= rough * 0.999_999).unwrap_or(10.0 * power);
        if ends.0.is_none() {
            low = libm::floor(low / step + 1e-9) * step;
        }
        if ends.1.is_none() {
            high = libm::ceil(high / step - 1e-9) * step;
        }
        Some(Scale { low, high, step })
    }
    /// Where a value lies, from 0 to 1.
    pub fn part(&self, value: f64) -> f64 {
        ((value - self.low) / (self.high - self.low)).clamp(0.0, 1.0)
    }
    pub fn holds(&self, value: f64) -> bool {
        let little = (self.high - self.low) * 1e-9;
        (self.low - little..=self.high + little).contains(&value)
    }
    pub fn lines(&self) -> Vec<f64> {
        let first = libm::ceil(self.low / self.step - 1e-9);
        // Whole steps, so that 0.1 + 0.2 stays 0.3
        let decimals = -libm::floor(libm::log10(self.step)) as i32;
        (0..64).map(|n| libnumfmt::digits::round((first + n as f64) * self.step, decimals)).take_while(|v| self.holds(*v)).collect()
    }
}
