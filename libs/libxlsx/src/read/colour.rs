//! Colours: direct ones, those of the theme and the old list with numbers.
use super::{tag, text, NAMES};
use alloc::vec::Vec;
use libopc::{xml::{Event, Reader, Tag}, Error, Package};
use libsheet::style::{Colour, Theme};

pub struct Palette {
    /// In the order of the numbers in cells: light 1, dark 1, light 2, dark 2, accents, links
    theme: [u32; 12],
    indexed: Vec<u32>,
}

/// The theme of Office since 2013, for files without one.
const THEME: [u32; 12] = [
    0xFFFFFF, 0x000000, 0xE7E6E6, 0x44546A, 0x4472C4, 0xED7D31, 0xA5A5A5, 0xFFC000, 0x5B9BD5,
    0x70AD47, 0x0563C1, 0x954F72,
];

/// Numbers 8 to 63 of ECMA-376, 18.8.27. Numbers 0 to 7 are the same as 8 to 15.
pub const INDEXED: [u32; 56] = [
    0x000000, 0xFFFFFF, 0xFF0000, 0x00FF00, 0x0000FF, 0xFFFF00, 0xFF00FF, 0x00FFFF, 0x800000,
    0x008000, 0x000080, 0x808000, 0x800080, 0x008080, 0xC0C0C0, 0x808080, 0x9999FF, 0x993366,
    0xFFFFCC, 0xCCFFFF, 0x660066, 0xFF8080, 0x0066CC, 0xCCCCFF, 0x000080, 0xFF00FF, 0xFFFF00,
    0x00FFFF, 0x800080, 0x800000, 0x008080, 0x0000FF, 0x00CCFF, 0xCCFFFF, 0xCCFFCC, 0xFFFF99,
    0x99CCFF, 0xFF99CC, 0xCC99FF, 0xFFCC99, 0x3366FF, 0x33CCCC, 0x99CC00, 0xFFCC00, 0xFF9900,
    0xFF6600, 0x666699, 0x969696, 0x003366, 0x339966, 0x003300, 0x333300, 0x993300, 0x993366,
    0x333399, 0x333333,
];

impl Default for Palette {
    fn default() -> Self {
        Palette { theme: THEME, indexed: Vec::new() }
    }
}

impl Palette {
    pub fn read(package: &Package, theme: Option<&str>) -> Result<Palette, Error> {
        let mut palette = Palette::default();
        let Some(part) = theme else { return Ok(palette) };
        let text = text(package, part)?;
        let mut reader = Reader::new(&text, NAMES);
        let mut place = None;
        while let Some(event) = reader.more()? {
            let Event::Start(tag) = event else { continue };
            match tag.key() {
                ("a", "fontScheme") => break,
                ("a", "sysClr") => set(&mut palette.theme, place, tag.attr("", "lastClr")),
                ("a", "srgbClr") => set(&mut palette.theme, place, tag.attr("", "val")),
                ("a", name) => {
                    const ORDER: [&str; 12] = ["lt1", "dk1", "lt2", "dk2", "accent1", "accent2", "accent3", "accent4", "accent5", "accent6", "hlink", "folHlink"];
                    place = ORDER.iter().position(|o| *o == name).or(place);
                }
                _ => {}
            }
        }
        Ok(palette)
    }

    /// The own list of a file, `indexedColors`.
    pub fn add_indexed(&mut self, tag: &Tag) {
        if self.indexed.len() < 64 {
            self.indexed.push(tag.attr("", "rgb").and_then(argb).unwrap_or(0));
        }
    }

    /// `None` for automatic.
    pub fn colour(&self, tag: &Tag) -> Option<Colour> {
        let tint = tag::finite(tag, "tint").unwrap_or(0.0).clamp(-1.0, 1.0);
        if let Some(number) = tag::number::<u8>(tag, "theme") {
            let base = *self.theme.get(usize::from(number))?;
            let tint = (tint * 10_000.0 + if tint < 0.0 { -0.5 } else { 0.5 }) as i16;
            return Some(Colour { rgb: tinted(base, f64::from(tint) / 10_000.0), theme: Some(Theme { number, tint }) });
        }
        let rgb = match tag.attr("", "rgb") {
            Some(text) => argb(text)?,
            None => self.numbered(tag::number(tag, "indexed")?)?,
        };
        Some(Colour::rgb(tinted(rgb, tint)))
    }

    /// `a:srgbClr` or `a:schemeClr` with what makes it lighter or darker inside.
    pub fn drawn(&self, tag: &Tag, reader: &mut Reader) -> Result<Option<Colour>, Error> {
        const NAMES: [&str; 12] = ["bg1", "tx1", "bg2", "tx2", "accent1", "accent2", "accent3", "accent4", "accent5", "accent6", "hlink", "folHlink"];
        const OTHERS: [&str; 4] = ["lt1", "dk1", "lt2", "dk2"];
        let value = tag.attr("", "val").unwrap_or("");
        let base = if tag.key().1 == "srgbClr" {
            argb(value)
        } else {
            NAMES.iter().position(|name| *name == value).or_else(|| OTHERS.iter().position(|name| *name == value)).map(|place| self.theme[place])
        };
        let (mut part, mut more) = (1.0, 0.0);
        let inside = reader.depth();
        while reader.depth() >= inside {
            let Event::Start(tag) = reader.next()? else { continue };
            let value = tag::finite(&tag, "val").unwrap_or(0.0) / 100_000.0;
            match tag.key().1 {
                "lumMod" | "shade" => part = value.clamp(0.0, 1.0),
                "lumOff" => more = value.clamp(0.0, 1.0),
                "tint" => more = (1.0 - value).clamp(0.0, 1.0),
                _ => {}
            }
        }
        Ok(base.map(|base| Colour::rgb(tinted(base, if more > 0.0 { more } else { part - 1.0 }))))
    }

    fn numbered(&self, number: usize) -> Option<u32> {
        if let Some(&own) = self.indexed.get(number) {
            return Some(own);
        }
        let place = if number < 8 { number } else { number - 8 };
        // 64 and 65 are the colours of the system: automatic
        INDEXED.get(place).copied()
    }
}

fn set(theme: &mut [u32; 12], place: Option<usize>, text: Option<&str>) {
    if let (Some(place), Some(rgb)) = (place, text.and_then(argb)) {
        theme[place] = rgb;
    }
}

/// `FF112233` or `112233`. Office ignores the first two letters of the long form.
fn argb(text: &str) -> Option<u32> {
    let digits = match text.len() {
        6 => text,
        8 => text.get(2..)?,
        _ => return None,
    };
    u32::from_str_radix(digits, 16).ok()
}

/// Lighter or darker, as 18.8.19 describes it: in the lightness of HLS.
pub(crate) fn tinted(rgb: u32, tint: f64) -> u32 {
    if tint == 0.0 {
        return rgb;
    }
    let part = |shift: u32| f64::from(rgb >> shift & 255) / 255.0;
    let (r, g, b) = (part(16), part(8), part(0));
    let (high, low) = (r.max(g).max(b), r.min(g).min(b));
    let light = (high + low) / 2.0;
    let new = if tint < 0.0 { light * (1.0 + tint) } else { light * (1.0 - tint) + tint };
    // With hue and saturation unchanged, every part keeps its place around the lightness.
    let reach = |l: f64| 1.0 - (2.0 * l - 1.0).abs();
    let scale = if reach(light) > 0.0 { reach(new) / reach(light) } else { 0.0 };
    let byte = |value: f64| (((value - light) * scale + new).clamp(0.0, 1.0) * 255.0 + 0.5) as u32;
    byte(r) << 16 | byte(g) << 8 | byte(b)
}

#[cfg(test)]
mod tests {
    use super::tinted;

    /// Values that Excel shows for its usual theme.
    #[test]
    fn lighter_and_darker() {
        assert_eq!(tinted(0xFFFFFF, -0.5), 0x808080);
        assert_eq!(tinted(0x000000, 0.5), 0x808080);
        for (tint, want) in [(0.8, 0xDAE3F3), (0.4, 0x8FAADC), (-0.25, 0x2F5597)] {
            let got = tinted(0x4472C4, tint);
            for shift in [0, 8, 16] {
                assert!((got >> shift & 255).abs_diff(want >> shift & 255) <= 1, "{got:06X} {want:06X}");
            }
        }
    }
}
