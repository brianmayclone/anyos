//! The background of a picture that a program has drawn.

/// Points looked at in each direction
const GRID: usize = 16;

/// The color that most points of an even grid have. A single point could hit
/// a symbol or a letter and say the opposite of what the eye sees. A gradient
/// has no such color, there the middle stands for the whole.
pub fn background(pixels: &[u32], width: usize, height: usize) -> Option<u32> {
    if width == 0 || height == 0 || pixels.len() < width.checked_mul(height)? {
        return None;
    }
    let mut colors = [0u32; GRID * GRID];
    for (i, color) in colors.iter_mut().enumerate() {
        let at = |part: usize, length: usize| (2 * part + 1) * length / (2 * GRID);
        *color = pixels[at(i / GRID, height) * width + at(i % GRID, width)] & 0xff_ffff;
    }
    colors.sort_unstable();
    let common = colors.chunk_by(|a, b| a == b).max_by_key(|same| same.len())?;
    let color = if common.len() >= colors.len() / 4 { common[0] } else { pixels[height / 2 * width + width / 2] };
    Some(0xff00_0000 | color)
}

#[cfg(test)]
mod tests {
    use super::background;

    #[test]
    fn a_symbol_in_the_middle_is_not_the_background() {
        let (w, h) = (100, 20);
        let mut bar = vec![0xfff0_f0f0u32; w * h];
        for y in 4..16 {
            for x in 44..56 { bar[y * w + x] = 0xff10_1010; }
        }
        assert_eq!(background(&bar, w, h), Some(0xfff0_f0f0));
    }

    #[test]
    fn a_gradient_is_as_dark_as_its_middle() {
        let (w, h) = (100, 40);
        let bar: Vec<u32> = (0..w * h).map(|i| (0x10 + (i / w * 0x90 / (h - 1)) as u32) * 0x01_0101).collect();
        let middle = background(&bar, w, h).unwrap() & 0xff;
        assert!((0x50..0x60).contains(&middle), "{middle:#x}");
    }

    #[test]
    fn small_and_incomplete_pictures() {
        assert_eq!(background(&[0x0012_3456], 1, 1), Some(0xff12_3456));
        assert_eq!(background(&[], 0, 5), None);
        assert_eq!(background(&[0; 3], 2, 2), None);
    }
}
