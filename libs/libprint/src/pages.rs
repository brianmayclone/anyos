//! Paper geometry and a bounded PDF for programs that lay out their own pages.
//! Coordinates start at the top left of the printable area, in 96 dpi pixels.
use super::{coloured, layout, outline};
use alloc::{collections::BTreeMap, vec, vec::Vec};
use libpdfwrite::{Command, Picture, Rect, Segment, Writer};

pub use layout::MOST_PAGES;
const POINTS: f64 = 72. / 96.;

pub struct Paper(layout::Sheet, usize);

impl Paper {
    #[cfg(not(feature = "host"))]
    pub fn new(options: &super::PrintOptions) -> Self {
        Self(super::sheet(options), anyos_std::printing::MAX_PDF_BYTES)
    }

    /// Paper size in points, inclusive one-based page range and byte budget.
    pub fn with_limits(size: (f64, f64), range: Option<(u32, u32)>, bytes: usize) -> Self {
        Self(layout::Sheet { size, range }, bytes)
    }

    pub fn dimensions(&self) -> (u32, u32) {
        let pixels = |points: f64| ((points - 2. * layout::MARGIN) / POINTS) as u32;
        (pixels(self.0.size.0), pixels(self.0.size.1))
    }

    /// The callback receives zero-based indices of selected pages only.
    pub fn pdf(&self, title: &str, count: usize, mut paint: impl FnMut(usize, &mut Page) -> Option<()>) -> Option<Vec<u8>> {
        let (w, h) = self.dimensions();
        if count == 0 || count > MOST_PAGES || w == 0 || h == 0 || w > 4096 || h > 4096 || title.len() > 4096 {
            return None;
        }
        let (first, last) = self.0.range.unwrap_or((1, count as u32));
        if first == 0 || first > last || first as usize > count {
            return None;
        }
        let (width, height) = self.0.size;
        let mut page = Page {
            writer: Writer::new(), glyphs: BTreeMap::new(), pictures: BTreeMap::new(), budget: self.1.checked_mul(4)?,
        };
        for number in first as usize..=(last as usize).min(count) {
            page.writer.begin_page([0., 0., width, height]);
            page.writer.draw(&Command::Transform([POINTS, 0., 0., -POINTS, layout::MARGIN, height - layout::MARGIN]));
            page.clip(w, h);
            paint(number - 1, &mut page)?;
            page.writer.end_page();
        }
        let data = page.writer.finish(title);
        (data.len() <= self.1).then_some(data)
    }
}

/// The outline or picture of a letter, in the file once it is placed.
enum Glyph {
    Checked(Vec<Segment>),
    Drawn(Picture, Rect),
    Placed(usize),
}

pub struct Page {
    writer: Writer,
    glyphs: BTreeMap<(u32, char), Glyph>,
    /// Which letters are pictures, as far as anyone asked.
    pictures: BTreeMap<(u32, char), bool>,
    // Bound the uncompressed work as well as the final PDF.
    budget: usize,
}

impl Page {
    fn charge(&mut self, amount: usize) -> Option<()> {
        self.budget = self.budget.checked_sub(amount)?;
        Some(())
    }

    fn clip(&mut self, width: u32, height: u32) {
        let (x, y) = (width as f64, height as f64);
        self.writer.draw(&Command::Clip {
            path: vec![Segment::Move([0., 0.]), Segment::Line([x, 0.]), Segment::Line([x, y]), Segment::Line([0., y]), Segment::Close],
            even_odd: false,
        });
    }

    /// Cache each glyph once. A missing outline must use the caller's own
    /// drawing path, since choosing a substitute would change the layout.
    /// Only letters that are placed get into the file: a page that turns into
    /// a picture after all must not tell what it covers.
    pub fn has_outline(&mut self, font: u32, letter: char) -> bool {
        if self.glyphs.contains_key(&(font, letter)) {
            return true;
        }
        let Some(glyph) = outline(font, letter) else { return false };
        if glyph.path.is_empty() || self.charge(glyph.path.len().saturating_mul(96)).is_none() {
            return false;
        }
        self.glyphs.insert((font, letter), Glyph::Checked(glyph.path));
        true
    }

    /// The same for a letter that this font shows as a picture, as emoji are.
    pub fn has_picture(&mut self, font: u32, letter: char) -> bool {
        if let Some(known) = self.pictures.get(&(font, letter)) {
            return *known;
        }
        self.pictures.insert((font, letter), false);
        let Some((picture, area)) = coloured(font, letter, false) else { return false };
        if self.charge(picture.pixels.len()).is_none() {
            return false;
        }
        self.glyphs.insert((font, letter), Glyph::Drawn(picture, area));
        self.pictures.insert((font, letter), true);
        true
    }

    /// Place a previously checked outline at the caller's baseline.
    pub fn letter(&mut self, font: u32, letter: char, size: f64, x: f64, baseline: f64, rgb: u32) -> Option<()> {
        self.sloped_letter(font, letter, size, 0., x, baseline, rgb)
    }

    /// `slope` is how far the top leans to the right, in parts of the height.
    #[allow(clippy::too_many_arguments)]
    pub fn sloped_letter(&mut self, font: u32, letter: char, size: f64, slope: f64, x: f64, baseline: f64, rgb: u32) -> Option<()> {
        let glyph = self.glyphs.get_mut(&(font, letter))?;
        let shape = match glyph {
            Glyph::Placed(shape) => *shape,
            Glyph::Checked(path) => self.writer.shape(path, false),
            Glyph::Drawn(picture, area) => self.writer.stamp(picture, *area),
        };
        *glyph = Glyph::Placed(shape);
        self.charge(128)?;
        self.writer.draw(&Command::FillColour([16, 8, 0].map(|shift| ((rgb >> shift) & 255u32) as f64 / 255.)));
        self.writer.place(shape, [size, 0., slope * size, -size, x, baseline]);
        Some(())
    }

    /// Text that is not seen but found and copied: each letter with its place on
    /// the line, and the place behind the last one. Letters and pictures of
    /// text do not bring it by themselves.
    pub fn words(&mut self, font: u32, letters: &[(char, f64)], end: f64, baseline: f64, size: f64) -> Option<()> {
        self.charge(letters.len().saturating_mul(16).saturating_add(128))?;
        self.writer.words_down(font, letters, end, baseline, size);
        Some(())
    }

    /// An opaque rectangle in page coordinates.
    pub fn rectangle(&mut self, x: i32, y: i32, w: i32, h: i32, rgb: u32) -> Option<()> {
        self.area(x.into(), y.into(), w.into(), h.into(), rgb)
    }

    /// The same with fractions of a pixel.
    pub fn area(&mut self, x: f64, y: f64, w: f64, h: f64, rgb: u32) -> Option<()> {
        self.charge(160)?;
        let (r, b) = (x + w, y + h);
        self.writer.draw(&Command::FillColour([16, 8, 0].map(|shift| ((rgb >> shift) & 255u32) as f64 / 255.)));
        let path = vec![Segment::Move([x,y]), Segment::Line([r,y]), Segment::Line([r,b]), Segment::Line([x,b]), Segment::Close];
        self.writer.draw(&Command::Fill { path, even_odd: false });
        Some(())
    }

    /// A picture of `0xAARRGGBB` pixels in little endian, first row on top.
    #[allow(clippy::too_many_arguments)]
    pub fn picture(&mut self, x: f64, y: f64, w: f64, h: f64, pixels: &[u8], width: usize, height: usize) -> Option<()> {
        if width == 0 || height == 0 || width.checked_mul(height)?.checked_mul(4)? != pixels.len() {
            return None;
        }
        self.charge(pixels.len())?;
        let pixels: Vec<u8> = pixels.chunks_exact(4).flat_map(|p| [p[2], p[1], p[0], p[3]]).collect();
        self.writer.draw(&Command::Save);
        self.writer.draw(&Command::Transform([w, 0., 0., -h, x, y + h]));
        self.writer.draw(&Command::Picture(Picture { width, height, pixels: pixels.into(), stencil: false }));
        self.writer.draw(&Command::Restore);
        Some(())
    }

    /// A top-down opaque fallback for a page the program must composite.
    pub fn bitmap(&mut self, pixels: &[u32], width: usize, height: usize) -> Option<()> {
        if width == 0 || height == 0 || width.checked_mul(height)? != pixels.len() {
            return None;
        }
        self.charge(pixels.len().checked_mul(4)?)?;
        let pixels = pixels.iter().flat_map(|v| {
            let [_, r, g, b] = v.to_be_bytes();
            [r, g, b, 255]
        }).collect::<Vec<u8>>().into();
        self.writer.draw(&Command::Transform([width as f64, 0., 0., -(height as f64), 0., height as f64]));
        self.writer.draw(&Command::Picture(Picture { width, height, pixels, stencil: false }));
        Some(())
    }
}
