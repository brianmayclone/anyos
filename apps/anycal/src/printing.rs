//! Printing and PDF files of the shown sheet.
use crate::{app, board::Cells, fonts::{self, Fonts}, ui};
use alloc::{collections::BTreeMap, sync::Arc, vec::Vec};
use libpdfwrite::{layout, Command, Path, Picture, Segment, Writer};
use libsheetview::{pages::{for_paper, Pages, FINE}, Bitmap, Extras, Face, Op};
use ui::PrintOptions;

pub fn print() {
    let a = app();
    let paper = &a.sheet().paper;
    let first = PrintOptions { paper: paper.size, landscape: paper.landscape, ..PrintOptions::default() };
    libprint::print_on(Some(&a.win), &a.file.name(), first, make);
}

fn make(options: &PrintOptions) -> Option<Vec<u8>> {
    while crate::pictures::step() {}
    let a = app();
    let largest = a.board.pictures.iter().flatten().map(|b| b.width.max(b.height)).max().unwrap_or(0);
    // Photos can make the file too large for a printer. Then they are printed less fine
    [usize::MAX, 1024, 512, 256].into_iter().filter(|&side| side == usize::MAX || side < largest).find_map(|side| with_pictures(options, side))
}

fn with_pictures(options: &PrintOptions, side: usize) -> Option<Vec<u8>> {
    let a = app();
    let (w, h) = options.paper;
    let size = if options.landscape { (h, w) } else { (w, h) };
    let book = a.doc.book();
    let sheet = for_paper(a.sheet());
    let pages = Pages::new(&sheet, &book.styles, size, &Fonts);
    let (first, last) = options.range.unwrap_or((1, u32::MAX));
    let chosen = first.max(1) as usize - 1..pages.count().min(last as usize);
    if chosen.is_empty() || chosen.len() > layout::MOST_PAGES {
        return None;
    }
    let time = anyos_std::timezone::now();
    let clock = (anyos_std::i18n::date(&time), alloc::format!("{:02}:{:02}", time.hour, time.minute));
    let name = a.file.name();
    let cells = Cells { book, sheet: &sheet, language: a.language, facts: &a.board.facts };
    let shown = Extras { charts: a.board.charts.clone(), pictures: a.board.pictures.clone(), ..Extras::default() };
    let mut pen = Pen { writer: Writer::new(), letters: BTreeMap::new(), pictures: Vec::new(), side };
    for page in chosen {
        pen.writer.begin_page([0.0, 0.0, size.0, size.1]);
        // From the left top corner in the pixels of the pages
        pen.writer.draw(&Command::Transform([1.0 / FINE, 0.0, 0.0, -1.0 / FINE, 0.0, size.1]));
        for block in pages.paint(page, &sheet, &book.styles, &cells, &shown, &Fonts) {
            pen.writer.draw(&Command::Save);
            pen.writer.draw(&Command::Transform([1.0, 0.0, 0.0, 1.0, block.left, block.top]));
            block.ops.iter().for_each(|op| pen.draw(op));
            pen.writer.draw(&Command::Restore);
        }
        pages.margin_texts(page, &sheet, &name, (&clock.0, &clock.1), &Fonts).iter().for_each(|op| pen.draw(op));
        pen.writer.end_page();
    }
    let file = pen.writer.finish(&name);
    (file.len() <= anyos_std::printing::MAX_PDF_BYTES).then_some(file)
}

struct Pen {
    writer: Writer,
    /// Width and outline of the letters that were used, for a height of 1
    letters: BTreeMap<(u32, char), (f64, Option<usize>)>,
    /// Those that were drawn. One on two pages is in the file once
    pictures: Vec<(Arc<Bitmap>, Picture)>,
    /// The longest side that they may have, in pixels
    side: usize,
}

fn colour(rgb: u32) -> Command {
    Command::FillColour([16, 8, 0].map(|shift| (rgb >> shift & 255) as f64 / 255.0))
}
fn rectangle(b: &libsheetview::Box2) -> Path {
    let [l, t, r, b] = [b.left, b.top, b.right, b.bottom].map(f64::from);
    Vec::from([Segment::Move([l, t]), Segment::Line([r, t]), Segment::Line([r, b]), Segment::Line([l, b]), Segment::Close])
}

impl Pen {
    fn letter(&mut self, font: u32, letter: char) -> (f64, Option<usize>) {
        if let Some(known) = self.letters.get(&(font, letter)) {
            return *known;
        }
        if let Some(c) = libfont_client::coloured(font, letter, false) {
            let picture = Picture { width: c.width, height: c.height, pixels: c.pixels.into(), stencil: false };
            let width = libfont_client::measure_fine(font, 100, letter.encode_utf8(&mut [0; 4])).0;
            let found = (width as f64 / 25600.0, Some(self.writer.stamp(&picture, c.area)));
            self.letters.insert((font, letter), found);
            return found;
        }
        // Letters that a font lacks come from one that has most of them
        let found = [font, fonts::DEJAVU, fonts::EAST].into_iter().find_map(|f| libfont_client::outline(f, letter)).map(|o| {
            let scale = 1.0 / o.units_per_em.max(1) as f64;
            let path = layout::truetype(&o.points, scale);
            (o.advance as f64 * scale, (!path.is_empty()).then(|| self.writer.shape(&path, false)))
        });
        let found = found.unwrap_or((0.5, None));
        self.letters.insert((font, letter), found);
        found
    }
    fn draw(&mut self, op: &Op) {
        match op {
            Op::Fill { area, colour: rgb, alpha } => self.fill(rectangle(area), *rgb, *alpha),
            Op::Polygon { points, clip, colour: rgb, alpha } => {
                let mut path: Path = points.iter().map(|p| Segment::Line(*p)).collect();
                path[0] = Segment::Move(points[0]);
                path.push(Segment::Close);
                let inside = points.iter().all(|p| (clip.left as f64..=clip.right as f64).contains(&p[0]) && (clip.top as f64..=clip.bottom as f64).contains(&p[1]));
                self.clipped(!inside, clip, |pen| pen.fill(path, *rgb, *alpha));
            }
            Op::Picture { whole: [x, y, width, height], clip, bitmap } => {
                let known = self.pictures.iter().find(|(known, _)| Arc::ptr_eq(known, bitmap)).map(|(_, picture)| picture.clone());
                let picture = known.unwrap_or_else(|| {
                    let small = (bitmap.width.max(bitmap.height) > self.side).then(|| Bitmap::clone(bitmap).reduced(self.side));
                    let fitting = small.as_ref().unwrap_or(bitmap);
                    let pixels = fitting.pixels.iter().flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8, (p >> 24) as u8]).collect();
                    let picture = Picture { width: fitting.width, height: fitting.height, pixels: Arc::new(pixels), stencil: false };
                    self.pictures.push((bitmap.clone(), picture.clone()));
                    picture
                });
                self.clipped(true, clip, |pen| {
                    pen.writer.draw(&Command::Save);
                    pen.writer.draw(&Command::Transform([*width, 0.0, 0.0, -*height, *x, *y + *height]));
                    pen.writer.draw(&Command::Picture(picture));
                    pen.writer.draw(&Command::Restore);
                });
            }
            Op::Text { at, clip, colour: rgb, name, size, bold, italic, width, text } => {
                let font = fonts::number(&Face { name, size: 100, bold: *bold, italic: *italic });
                let letters: Vec<(f64, Option<usize>)> = text.chars().map(|c| self.letter(font, c)).collect();
                // As wide as in the window, where the letters are fitted to each other
                let own: f64 = letters.iter().map(|l| l.0 * size).sum();
                let step = if own > 0.0 { (*width as f64 / own).clamp(0.9, 1.1) } else { 1.0 };
                let whole = at[0] >= clip.left as f64 && at[0] + *width as f64 <= clip.right as f64 && at[1] - size >= clip.top as f64 && at[1] + size * 0.3 <= clip.bottom as f64;
                self.clipped(!whole, clip, |pen| {
                    pen.writer.draw(&colour(*rgb));
                    let mut x = at[0];
                    let mut words = Vec::with_capacity(letters.len());
                    for (letter, (advance, shape)) in text.chars().zip(letters) {
                        words.push((letter, x));
                        if let Some(shape) = shape {
                            pen.writer.place(shape, [*size, 0.0, 0.0, -*size, x, at[1]]);
                        }
                        x += advance * size * step;
                    }
                    pen.writer.words_down(font, &words, x, at[1], *size);
                });
            }
        }
    }
    fn fill(&mut self, path: Path, rgb: u32, alpha: u8) {
        let clear = alpha < 255;
        if clear {
            self.writer.draw(&Command::Save);
            self.writer.draw(&Command::FillAlpha(alpha as f64 / 255.0));
        }
        self.writer.draw(&colour(rgb));
        self.writer.draw(&Command::Fill { path, even_odd: true });
        if clear {
            self.writer.draw(&Command::Restore);
        }
    }
    fn clipped(&mut self, clip: bool, b: &libsheetview::Box2, draw: impl FnOnce(&mut Pen)) {
        if clip {
            self.writer.draw(&Command::Save);
            self.writer.draw(&Command::Clip { path: rectangle(b), even_odd: false });
        }
        draw(self);
        if clip {
            self.writer.draw(&Command::Restore);
        }
    }
}
