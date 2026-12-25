//! Size of a font. Pages use sizes such as 15.6px, and the width of a line of
//! text depends on the fraction.

/// Hundredths of a pixel, never negative.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct FontSize(i32);

impl FontSize {
    pub const MEDIUM: Self = Self::pixels(16);

    pub const fn pixels(px: i32) -> Self {
        Self::hundredths(px.saturating_mul(100))
    }

    pub const fn hundredths(size: i32) -> Self {
        Self(if size < 0 { 0 } else { size })
    }

    /// The nearest whole pixel.
    pub const fn px(self) -> i32 {
        (self.0 + 50) / 100
    }

    pub const fn in_hundredths(self) -> i32 {
        self.0
    }

    pub fn in_pixels(self) -> f64 {
        self.0 as f64 / 100.0
    }

    pub const fn is_zero(self) -> bool {
        self.0 == 0
    }

    /// The part `numerator / denominator` of the size.
    pub const fn part(self, numerator: i32, denominator: i32) -> Self {
        Self::hundredths(((self.0 as i64 * numerator as i64 + denominator as i64 / 2) / denominator as i64) as i32)
    }

    /// `factor` is in hundredths, as numbers in style sheets are kept. Authors
    /// write sixteenths for whole pixels, which two decimals only come close to.
    pub const fn times(self, factor: i32) -> Self {
        let size = self.part(factor, 100);
        let whole = Self::pixels(size.px());
        if (size.0 - whole.0).abs() <= self.0 / 200 { whole } else { size }
    }

    /// The size as the font library takes it.
    pub(crate) fn face(self) -> u16 {
        libfont_client::exact_size(self.0 as u32)
    }
}

#[cfg(test)]
mod tests {
    use super::FontSize;

    #[test]
    fn sixteenths_of_the_font_size_are_whole_pixels() {
        let sizes = [81, 94, 130, 106, 88].map(|factor| FontSize::MEDIUM.times(factor).in_hundredths());
        assert_eq!(sizes, [1300, 1500, 2080, 1700, 1400]);
        assert_eq!(FontSize::pixels(13).times(120).in_hundredths(), 1560);
        assert_eq!(FontSize::hundredths(-5).px(), 0);
    }
}
