//! Writes PDF files from the commands that reading gives.
//!
//! Text is written as outlines: [`Writer::shape`] keeps the outline of a letter
//! once, [`Writer::place`] shows it as often as needed. [`Writer::words`] lays the
//! text over them, unseen, so that it can be searched and copied.
use crate::{Command, Path, Picture, Rect, Segment};
use alloc::{collections::{BTreeMap, BTreeSet}, format, string::String, vec, vec::Vec};

/// Boxes of groups; their content is limited by the clip around them.
const WIDE: &str = "-100000 -100000 100000 100000";

/// First number of a surrogate, and how many there are.
const BEYOND: u16 = 0xD800;
const MOST_BEYOND: usize = 0x800;

/// What a page or a group collects until it ends.
struct Layer {
    out: String,
    /// Kind and object: `X` forms and pictures, `G` states, `S` gradients.
    uses: BTreeSet<(char, usize)>,
    /// Fill colours, one for each open `Save`.
    fills: Vec<[f64; 3]>,
}
impl Layer {
    fn new(fill: [f64; 3]) -> Self {
        Layer { out: String::new(), uses: BTreeSet::new(), fills: vec![fill] }
    }
    fn fill(&mut self) -> &mut [f64; 3] {
        self.fills.last_mut().unwrap()
    }
    fn resources(&self) -> String {
        let mut all = String::from("<<");
        for (kind, name) in [('X', "XObject"), ('G', "ExtGState"), ('S', "Shading"), ('F', "Font")] {
            let list: String = self.uses.iter().filter(|u| u.0 == kind).map(|u| format!(" /{kind}{0} {0} 0 R", u.1)).collect();
            if !list.is_empty() {
                all += &format!(" /{name} <<{list} >>");
            }
        }
        all + " >>"
    }
    fn close(&mut self) {
        while self.fills.len() > 1 {
            self.fills.pop();
            self.out += "Q\n";
        }
    }
}

pub struct Writer {
    /// Object 1 is the first; 1 and 2 are written at the end.
    objects: Vec<Vec<u8>>,
    pages: Vec<usize>,
    media: Rect,
    layers: Vec<Layer>,
    states: BTreeMap<String, usize>,
    pictures: BTreeMap<(usize, usize, u64, u64), usize>,
    /// Fonts of the unseen text by the number of the caller, and how wide their
    /// letters were first. Viewers see a space where a letter ends long before
    /// the next one.
    words: BTreeMap<u32, (usize, BTreeMap<u16, f64>)>,
    /// Letters of the unseen text that have no number of 16 bits. They get those
    /// from [`BEYOND`] on, which no letter has.
    beyond: Vec<char>,
}
impl Default for Writer {
    fn default() -> Self {
        Self::new()
    }
}
impl Writer {
    pub fn new() -> Self {
        Writer { objects: vec![Vec::new(); 2], pages: Vec::new(), media: [0.; 4], layers: Vec::new(), states: BTreeMap::new(), pictures: BTreeMap::new(), words: BTreeMap::new(), beyond: Vec::new() }
    }
    /// Starts a page and ends the one before it. The size is in points.
    pub fn begin_page(&mut self, media: Rect) {
        self.end_page();
        self.media = media;
        self.layers.push(Layer::new([0.; 3]));
    }
    pub fn end_page(&mut self) {
        while self.layers.len() > 1 {
            self.end_group();
        }
        let Some(mut page) = self.layers.pop() else { return };
        page.close();
        let contents = self.stream("", page.out.as_bytes());
        let text = format!("<< /Type /Page /Parent 2 0 R /MediaBox [{}] /Resources {} /Contents {contents} 0 R >>", list(&self.media), page.resources());
        let page = self.object(text.into_bytes());
        self.pages.push(page);
    }
    pub fn pages(&self) -> usize {
        self.pages.len() + !self.layers.is_empty() as usize
    }
    /// Keeps an outline for [`Writer::place`].
    pub fn shape(&mut self, path: &Path, even_odd: bool) -> usize {
        let mut edges = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
        for p in path.iter().flat_map(|s| match s {
            Segment::Move(p) | Segment::Line(p) => vec![*p],
            Segment::Curve(p) => p.to_vec(),
            Segment::Close => vec![],
        }) {
            edges = [edges[0].min(p[0]), edges[1].min(p[1]), edges[2].max(p[0]), edges[3].max(p[1])];
        }
        if edges[0] > edges[2] {
            edges = [0.; 4];
        }
        // A little room, as the box is also a clip.
        let edges = [edges[0] - 1., edges[1] - 1., edges[2] + 1., edges[3] + 1.];
        let data = outline(path) + if even_odd { "f*" } else { "f" };
        self.stream(&format!("/Type /XObject /Subtype /Form /BBox [{}]", list(&edges)), data.as_bytes())
    }
    /// Keeps a picture that fills `area`, for [`Writer::place`] like an outline.
    /// Letters of fonts that consist of pictures are such.
    pub fn stamp(&mut self, picture: &Picture, area: Rect) -> usize {
        let [left, bottom, right, top] = area;
        self.layers.push(Layer::new([0.; 3]));
        self.draw(&Command::Transform([right - left, 0., 0., top - bottom, left, bottom]));
        self.draw(&Command::Picture(picture.clone()));
        let layer = self.layers.pop().unwrap_or_else(|| Layer::new([0.; 3]));
        let about = format!("/Type /XObject /Subtype /Form /BBox [{}] /Resources {}", list(&area), layer.resources());
        self.stream(&about, layer.out.as_bytes())
    }
    /// Shows a kept outline in the current colour, or a kept picture, after `matrix`.
    pub fn place(&mut self, shape: usize, matrix: [f64; 6]) {
        if let Some(layer) = self.layers.last_mut() {
            layer.uses.insert(('X', shape));
            layer.out += &format!("q {} cm /X{shape} Do Q\n", list(&matrix));
        }
    }
    /// Text that is not seen but found and copied: each letter with its place on
    /// the line at `y`, and the place behind the last one. Each
    /// number of a font stands for letters of the same widths.
    pub fn words(&mut self, font: u32, letters: &[(char, f64)], end: f64, y: f64, size: f64) {
        if self.layers.is_empty() || letters.is_empty() || size.is_nan() || size <= 0. {
            return;
        }
        if !self.words.contains_key(&font) {
            let object = self.object(Vec::new());
            self.words.insert(font, (object, BTreeMap::new()));
        }
        let (Some(layer), Some((font, widths))) = (self.layers.last_mut(), self.words.get_mut(&font)) else { return };
        layer.uses.insert(('F', *font));
        let mut out = format!("BT 3 Tr /F{font} {} Tf {} {} Td [", number(size), number(letters[0].1), number(y));
        for (n, (letter, x)) in letters.iter().enumerate() {
            let code = u16::try_from(*letter as u32).unwrap_or_else(|_| {
                let known = self.beyond.iter().position(|c| c == letter).unwrap_or_else(|| {
                    self.beyond.push(*letter);
                    self.beyond.len() - 1
                });
                if known < MOST_BEYOND { BEYOND + known as u16 } else { 0xFFFD }
            });
            let next = letters.get(n + 1).map_or(end, |l| l.1);
            let width = ((next - x) / size * 1000.).clamp(-30000., 30000.);
            // The number corrects the width in the font.
            let usual = *widths.entry(code).or_insert((width + 0.5).max(0.) as i32 as f64);
            out += &format!("<{code:04X}> {} ", number(usual - width));
        }
        layer.out += &out;
        layer.out += "] TJ 0 Tr ET\n";
    }
    /// The same where the page was turned to count from the top down, which
    /// would put the text on its head.
    pub fn words_down(&mut self, font: u32, letters: &[(char, f64)], end: f64, y: f64, size: f64) {
        self.draw(&Command::Save);
        self.draw(&Command::Transform([1., 0., 0., -1., 0., y]));
        self.words(font, letters, end, 0., size);
        self.draw(&Command::Restore);
    }
    /// No viewer has to know the font, as its letters are never drawn.
    fn font(&mut self, font: usize, widths: &BTreeMap<u16, f64>) {
        let beyond = |code: &u16| self.beyond.get(code.checked_sub(BEYOND)? as usize).filter(|_| *code < BEYOND + MOST_BEYOND as u16);
        let upper: BTreeSet<u8> = widths.keys().filter(|code| beyond(code).is_none()).map(|code| (code >> 8) as u8).collect();
        let singles: Vec<String> = widths.keys().filter_map(|code| {
            let letter: String = beyond(code)?.encode_utf16(&mut [0; 2]).iter().map(|half| format!("{half:04X}")).collect();
            Some(format!("<{code:04X}> <{letter}>\n"))
        }).collect();
        let widths: String = widths.iter().map(|(code, width)| format!("{code} [{width}] ")).collect();
        let ranges: Vec<String> = upper.iter().map(|b| {
            // Not from 0, as some readers take that for no text at all.
            let low = if *b == 0 { 0x20 } else { 0 };
            format!("<{b:02X}{low:02X}> <{b:02X}FF> <{b:02X}{low:02X}>\n")
        }).collect();
        let ranges: String = ranges.chunks(100).map(|part| format!("{} beginbfrange\n{}endbfrange\n", part.len(), part.concat())).collect();
        let singles: String = singles.chunks(100).map(|part| format!("{} beginbfchar\n{}endbfchar\n", part.len(), part.concat())).collect();
        let map = format!("/CIDInit /ProcSet findresource begin 12 dict begin begincmap\n/CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def\n/CMapName /Adobe-Identity-UCS def /CMapType 2 def\n1 begincodespacerange <0000> <FFFF> endcodespacerange\n{ranges}{singles}endcmap CMapName currentdict /CMap defineresource pop end end");
        let map = self.stream("", map.as_bytes());
        let about = self.object(b"<< /Type /FontDescriptor /FontName /Unseen /Flags 4 /FontBBox [0 -200 500 800] /ItalicAngle 0 /Ascent 800 /Descent -200 /CapHeight 700 /StemV 80 >>".to_vec());
        let below = self.object(format!("<< /Type /Font /Subtype /CIDFontType2 /BaseFont /Unseen /CIDSystemInfo << /Registry (Adobe) /Ordering (Identity) /Supplement 0 >> /FontDescriptor {about} 0 R /DW 500 /W [{widths}] /CIDToGIDMap /Identity >>").into_bytes());
        self.objects[font - 1] = format!("<< /Type /Font /Subtype /Type0 /BaseFont /Unseen /Encoding /Identity-H /DescendantFonts [{below} 0 R] /ToUnicode {map} 0 R >>").into_bytes();
    }
    /// Adds to the page. Without one nothing happens.
    pub fn draw(&mut self, command: &Command) {
        let Some(layer) = self.layers.last_mut() else { return };
        let rule = |even_odd: &bool| if *even_odd { "*" } else { "" };
        let text = match command {
            Command::Save => {
                let fill = *layer.fill();
                layer.fills.push(fill);
                "q".into()
            }
            Command::Restore if layer.fills.len() < 2 => return,
            Command::Restore => {
                layer.fills.pop();
                "Q".into()
            }
            Command::Transform(m) => list(m) + " cm",
            Command::LineWidth(v) => number(*v) + " w",
            Command::LineCap(v) => format!("{v} J"),
            Command::LineJoin(v) => format!("{v} j"),
            Command::MiterLimit(v) => number(v.max(1.)) + " M",
            Command::Dash(phase, lengths) => format!("[{}] {} d", list(lengths), number(*phase)),
            Command::FillColour(c) => {
                *layer.fill() = *c;
                list(c) + " rg"
            }
            Command::StrokeColour(c) => list(c) + " RG",
            Command::FillAlpha(v) => return self.state(format!("/ca {}", number(v.clamp(0., 1.)))),
            Command::StrokeAlpha(v) => return self.state(format!("/CA {}", number(v.clamp(0., 1.)))),
            Command::Blend(v) => return self.state(format!("/BM /{}", crate::BLEND.get(*v as usize).unwrap_or(&"Normal"))),
            Command::Fill { path, even_odd } => outline(path) + "f" + rule(even_odd),
            Command::Stroke(path) => outline(path) + "S",
            Command::FillStroke { path, even_odd } => outline(path) + "B" + rule(even_odd),
            // An empty path would leave the clip as it is.
            Command::Clip { path, even_odd } if path.is_empty() => format!("0 0 0 0 re W{} n", rule(even_odd)),
            Command::Clip { path, even_odd } => outline(path) + "W" + rule(even_odd) + " n",
            Command::Linear { points, extend, colours } => return self.gradient(2, &points.concat(), *extend, colours),
            Command::Radial { circles, extend, colours } => return self.gradient(3, &circles.concat(), *extend, colours),
            Command::Picture(picture) => {
                let fill = *layer.fill();
                return self.picture(picture, fill);
            }
            Command::BeginGroup => {
                let fill = *layer.fill();
                return self.layers.push(Layer::new(fill));
            }
            // Pages of this writer have no soft masks.
            Command::Mask(_) => return,
            Command::EndGroup => return if self.layers.len() > 1 { self.end_group() },
        };
        layer.out += &text;
        layer.out.push('\n');
    }
    /// The whole file. The title is what viewers show.
    pub fn finish(mut self, title: &str) -> Vec<u8> {
        self.end_page();
        for (font, widths) in core::mem::take(&mut self.words).into_values() {
            self.font(font, &widths);
        }
        let kids: String = self.pages.iter().map(|p| format!("{p} 0 R ")).collect();
        self.objects[0] = b"<< /Type /Catalog /Pages 2 0 R >>".to_vec();
        self.objects[1] = format!("<< /Type /Pages /Kids [{kids}] /Count {} >>", self.pages.len()).into_bytes();
        let title: String = title.encode_utf16().map(|c| format!("{c:04X}")).collect();
        let info = self.object(format!("<< /Title <FEFF{title}> /Producer (anyOS) >>").into_bytes());
        // The bytes after the first line tell transports that this is no text.
        let mut out = b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n".to_vec();
        let mut table = format!("xref\n0 {}\n0000000000 65535 f \n", self.objects.len() + 1);
        for (n, object) in self.objects.iter().enumerate() {
            table += &format!("{:010} 00000 n \n", out.len());
            out.extend(format!("{} 0 obj\n", n + 1).bytes());
            out.extend(object);
            out.extend(b"\nendobj\n");
        }
        let start = out.len();
        out.extend(table.bytes());
        out.extend(format!("trailer\n<< /Size {} /Root 1 0 R /Info {info} 0 R >>\nstartxref\n{start}\n%%EOF\n", self.objects.len() + 1).bytes());
        out
    }

    fn object(&mut self, data: Vec<u8>) -> usize {
        self.objects.push(data);
        self.objects.len()
    }
    fn stream(&mut self, about: &str, data: &[u8]) -> usize {
        let packed = libzip::zlib::zlib_compress(data);
        let mut all = format!("<< {about} /Filter /FlateDecode /Length {} >>\nstream\n", packed.len()).into_bytes();
        all.extend(packed);
        all.extend(b"\nendstream");
        self.object(all)
    }
    fn add(&mut self, kind: char, object: usize, how: &str) {
        let Some(layer) = self.layers.last_mut() else { return };
        layer.uses.insert((kind, object));
        layer.out += &format!("/{kind}{object} {how}\n");
    }
    fn state(&mut self, what: String) {
        let object = match self.states.get(&what) {
            Some(object) => *object,
            None => {
                let object = self.object(format!("<< /Type /ExtGState {what} >>").into_bytes());
                self.states.insert(what, object);
                object
            }
        };
        self.add('G', object, "gs");
    }
    fn end_group(&mut self) {
        let Some(mut layer) = self.layers.pop() else { return };
        layer.close();
        let about = format!("/Type /XObject /Subtype /Form /BBox [{WIDE}] /Group << /S /Transparency >> /Resources {}", layer.resources());
        let form = self.stream(&about, layer.out.as_bytes());
        self.add('X', form, "Do");
    }
    fn gradient(&mut self, kind: u8, place: &[f64], extend: [bool; 2], colours: &[[f64; 3]]) {
        let Some(last) = colours.last() else { return };
        let mut all = colours.to_vec();
        if all.len() == 1 {
            all.push(*last);
        }
        let samples: Vec<u8> = all.iter().flatten().map(|v| byte(*v)).collect();
        let about = format!("/FunctionType 0 /Domain [0 1] /Range [0 1 0 1 0 1] /Size [{}] /BitsPerSample 8", all.len());
        let function = self.stream(&about, &samples);
        let text = format!("<< /ShadingType {kind} /ColorSpace /DeviceRGB /Coords [{}] /Extend [{} {}] /Function {function} 0 R >>", list(place), extend[0], extend[1]);
        let shading = self.object(text.into_bytes());
        self.add('S', shading, "sh");
    }
    fn picture(&mut self, p: &Picture, fill: [f64; 3]) {
        let count = p.width.saturating_mul(p.height);
        if count == 0 || p.pixels.len() / 4 < count {
            return;
        }
        let ink = fill.map(byte);
        let pixels = p.pixels.chunks_exact(4).take(count);
        let colours: Vec<u8> = pixels.clone().flat_map(|c| if p.stencil { ink } else { [c[0], c[1], c[2]] }).collect();
        let alpha: Vec<u8> = pixels.map(|c| c[3]).collect();
        let key = (p.width, p.height, hash(&colours), hash(&alpha));
        let object = match self.pictures.get(&key) {
            Some(object) => *object,
            None => {
                let about = format!("/Type /XObject /Subtype /Image /Width {} /Height {} /BitsPerComponent 8", p.width, p.height);
                let mask = if alpha.iter().all(|a| *a == 255) {
                    String::new()
                } else {
                    format!(" /SMask {} 0 R", self.stream(&format!("{about} /ColorSpace /DeviceGray"), &alpha))
                };
                let object = self.stream(&format!("{about} /ColorSpace /DeviceRGB{mask}"), &colours);
                self.pictures.insert(key, object);
                object
            }
        };
        self.add('X', object, "Do");
    }
}

fn byte(v: f64) -> u8 {
    (v.clamp(0., 1.) * 255. + 0.5) as u8
}
fn hash(data: &[u8]) -> u64 {
    data.iter().fold(0xcbf29ce484222325, |h, b| (h ^ *b as u64).wrapping_mul(0x100000001b3))
}
fn number(v: f64) -> String {
    // Readers have limits, and `inf` is no number in PDF.
    let v = if v.is_finite() { v.clamp(-1e9, 1e9) } else { 0. };
    let text = format!("{v:.5}");
    let text = text.trim_end_matches('0').trim_end_matches('.');
    if text == "-0" { "0" } else { text }.into()
}
fn list(all: &[f64]) -> String {
    all.iter().map(|v| number(*v)).collect::<Vec<_>>().join(" ")
}
fn outline(path: &Path) -> String {
    let mut out = String::new();
    for segment in path {
        let (points, name) = match segment {
            Segment::Move(p) => (list(p), "m"),
            Segment::Line(p) => (list(p), "l"),
            Segment::Curve(p) => (list(&p.concat()), "c"),
            Segment::Close => (String::new(), "h"),
        };
        out += &format!("{points} {name}\n");
    }
    out
}
