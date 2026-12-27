//! The scale of a monitor nobody has set one for, from the density of its pixels.

/// Diagonal up to which a screen counts as a notebook, seen from closer
const NOTEBOOK: f32 = 18.5;

/// Steps of 25 between 100 and 300, never less than 1200x700 points on the
/// screen. Without a physical size the shape of the picture decides: nearly all
/// screens taller than 16:9 with this many pixels are in notebooks.
pub fn scale(mode: (u32, u32), millimetres: (u16, u16)) -> u16 {
    let (w, h) = (mode.0.max(mode.1) as f32, mode.0.min(mode.1) as f32);
    if h < 1.0 {
        return 100;
    }
    let pixels = diagonal(w, h);
    let mm = (f32::from(millimetres.0), f32::from(millimetres.1));
    let inches = match diagonal(mm.0, mm.1) / 25.4 {
        // Projectors and televisions often send nonsense or an aspect ratio.
        i if i >= 9.0 && mm.0 > 0.0 && mm.1 > 0.0 => i,
        _ if h >= 1440.0 && w / h < 1.7 => 14.0,
        _ if h >= 2160.0 => 27.0,
        _ => return 100,
    };
    // Dots per inch that look right at 100 %
    let usual = if inches <= NOTEBOOK { 130.0 } else { 108.0 };
    let wanted = pixels / inches / usual * 100.0;
    let room = (w / 12.0).min(h / 7.0);
    ((wanted.min(room) / 25.0) as u16 * 25).clamp(100, 300)
}

/// Square root by Newton, there is none without the standard library.
fn diagonal(w: f32, h: f32) -> f32 {
    let square = w * w + h * h;
    let mut root = w + h;
    if root <= 0.0 {
        return 0.0;
    }
    for _ in 0..6 {
        root = (root + square / root) / 2.0;
    }
    root
}

#[cfg(test)]
mod tests {
    use super::scale;

    #[test]
    fn known_size() {
        for (mode, mm, percent) in [
            ((1920, 1080), (344, 194), 100),  // 15.6" notebook
            ((1920, 1200), (302, 189), 100),  // 14" notebook
            ((2880, 1800), (302, 189), 175),  // the same with more pixels
            ((3840, 2160), (344, 194), 200),  // 15.6" notebook
            ((1920, 1080), (531, 299), 100),  // 24" monitor
            ((2560, 1440), (597, 336), 100),  // 27" monitor
            ((3840, 2160), (597, 336), 150),  // 27" monitor
            ((3840, 2160), (697, 392), 125),  // 32" monitor
            ((3840, 2160), (1439, 809), 100), // 65" television
            ((1920, 1080), (597, 336), 100),  // less than the monitor can
            ((2160, 3840), (336, 597), 150),  // upright
        ] {
            assert_eq!(scale(mode, mm), percent, "{mode:?} on {mm:?} mm");
        }
    }

    #[test]
    fn unknown_size() {
        for (mode, percent) in [
            ((1024, 768), 100), ((1600, 1200), 100), ((1920, 1080), 100), ((1920, 1200), 100),
            ((2560, 1440), 100), ((3440, 1440), 100), ((3840, 2160), 150),
            ((2560, 1600), 150), ((2880, 1800), 175), ((3840, 2400), 225), ((0, 0), 100),
        ] {
            assert_eq!(scale(mode, (0, 0)), percent, "{mode:?}");
            assert_eq!(scale(mode, (16, 9)), percent, "{mode:?} with an aspect ratio");
        }
    }

    #[test]
    fn small_screens_keep_room() {
        assert_eq!(scale((1920, 1200), (217, 136)), 150);
        assert_eq!(scale((1280, 800), (217, 136)), 100);
    }
}
