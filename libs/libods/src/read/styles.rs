//! Styles: named ones with a parent, and those that belong to single cells.
use super::units::{colour, emu, points};
use crate::number::Formats;
use alloc::{borrow::ToOwned, collections::BTreeMap, string::String, sync::Arc, vec::Vec};
use libopc::{xml::{Event, Reader, Tag}, Error};
use libsheet::{sheet::Look, style::{Across, Border, Borders, Colour, Down, Font, Stroke, Style, StyleId, Underline}, Workbook};

/// Only what one style says itself.
#[derive(Clone, Default)]
pub struct Own {
    /// A picture is cut, mirrored, has a frame or the like
    pub changed: bool,
    parent: Option<String>,
    format: Option<String>,
    font: Option<Arc<str>>,
    size: Option<u32>,
    bold: Option<bool>,
    italic: Option<bool>,
    strike: Option<bool>,
    underline: Option<Underline>,
    /// `Some(None)`: automatic
    colour: Option<Option<Colour>>,
    fill: Option<Option<Colour>>,
    /// Left, right, top, bottom
    borders: [Option<Option<Border>>; 4],
    across: Option<Across>,
    /// Whether the text or the kind of the value decides
    fixed: Option<bool>,
    down: Option<Down>,
    wrap: Option<bool>,
    indent: Option<u8>,
    turn: Option<i8>,
    shrink: Option<bool>,
    protect: Option<(bool, bool)>,
    /// Width of a column or height of a row
    pub length: Option<u32>,
    /// The height follows the text
    pub automatic: bool,
    /// Tables only
    pub hidden: bool,
    pub right_to_left: bool,
    pub tab: Option<Colour>,
    pub page: Option<String>,
    /// It has conditional formats of the standard
    pub conditions: bool,
}

#[derive(Default)]
pub struct Styles {
    /// By family and name
    all: BTreeMap<(String, String), Own>,
    defaults: BTreeMap<String, Own>,
    fonts: BTreeMap<String, Arc<str>>,
    pub formats: Formats,
    /// Cells that were asked for before
    done: BTreeMap<String, StyleId>,
}

const DEEPEST: usize = 32;

impl Styles {
    /// Takes the element if it is a style.
    pub fn read(&mut self, tag: &Tag, reader: &mut Reader) -> Result<bool, Error> {
        match tag.key() {
            ("style", "font-face") => {
                if let (Some(name), Some(family)) = (tag.attr("style", "name"), tag.attr("svg", "font-family")) {
                    self.fonts.insert(name.into(), Arc::from(family.trim_matches(['\'', '"'])));
                }
                Ok(true)
            }
            ("style", "style" | "default-style") => {
                let family = tag.attr("style", "family").unwrap_or("").to_owned();
                let own = self.own(tag, reader)?;
                if self.all.len() > 200_000 {
                    return Err(Error::TooLarge);
                }
                match tag.attr("style", "name") {
                    Some(name) => {
                        // Conditional formats call a style by the name that people see.
                        if let Some(shown) = tag.attr("style", "display-name").filter(|shown| *shown != name) {
                            self.all.entry((family.clone(), shown.into())).or_insert_with(|| own.clone());
                        }
                        self.all.insert((family, name.into()), own);
                    }
                    None => drop(self.defaults.insert(family, own)),
                }
                Ok(true)
            }
            _ => self.formats.read(tag, reader),
        }
    }

    pub fn get(&self, family: &str, name: &str) -> Option<&Own> {
        self.all.get(&(family.into(), name.into()))
    }

    fn own(&self, tag: &Tag, reader: &mut Reader) -> Result<Own, Error> {
        let mut own = Own {
            parent: tag.attr("style", "parent-style-name").map(String::from),
            format: tag.attr("style", "data-style-name").map(String::from),
            page: tag.attr("style", "master-page-name").map(String::from),
            ..Own::default()
        };
        let outside = reader.depth() - 1;
        while reader.depth() > outside {
            let Event::Start(tag) = reader.next()? else { continue };
            match tag.key() {
                ("style", "text-properties") => self.text(&tag, &mut own),
                ("style", "table-cell-properties") => cell(&tag, &mut own),
                ("style", "paragraph-properties") => {
                    own.across = match tag.attr("fo", "text-align") {
                        Some("start" | "left") => Some(Across::Left),
                        Some("center") => Some(Across::Centre),
                        Some("end" | "right") => Some(Across::Right),
                        Some("justify") => Some(Across::Justify),
                        _ => own.across,
                    };
                    // One step of Excel is about 10 points.
                    own.indent = tag.attr("fo", "margin-left").and_then(points).map(|p| (p / 10.0 + 0.5).clamp(0.0, 15.0) as u8).or(own.indent);
                }
                ("style", "table-column-properties") => own.length = tag.attr("style", "column-width").and_then(emu),
                ("style", "table-row-properties") => {
                    own.length = tag.attr("style", "row-height").and_then(emu);
                    own.automatic = tag.attr("style", "use-optimal-row-height") == Some("true");
                }
                ("style", "graphic-properties") => {
                    let zero = |text: &str| !text.contains(|c: char| matches!(c, '1'..='9'));
                    // What changes a picture, and when it does not
                    own.changed = tag.attrs.iter().any(|a| match a.key {
                        ("fo", "clip") | ("draw", "luminance" | "contrast" | "red" | "green" | "blue") => !zero(&a.value),
                        ("style", "mirror") | ("draw", "stroke" | "fill") | ("fo" | "style", "border") => a.value != "none",
                        ("draw", "image-opacity" | "opacity" | "gamma") => !matches!(&*a.value, "100%" | "1"),
                        ("draw", "color-mode") => a.value != "standard",
                        ("draw", "shadow") => a.value == "visible",
                        _ => false,
                    });
                }
                ("style", "table-properties") => {
                    own.hidden = tag.attr("table", "display") == Some("false");
                    own.right_to_left = tag.attr("style", "writing-mode").is_some_and(|mode| mode.starts_with("rl"));
                    own.tab = tag.attrs.iter().find(|a| a.key.1 == "tab-color").and_then(|a| colour(&a.value)).map(Colour::rgb);
                }
                ("style", "map") => own.conditions = true,
                _ => {}
            }
        }
        Ok(own)
    }

    fn text(&self, tag: &Tag, own: &mut Own) {
        let not = |name| tag.attr("style", name).map(|value| value != "none");
        let named = tag.attr("style", "font-name").and_then(|name| self.fonts.get(name).cloned().or_else(|| Some(Arc::from(name))));
        own.font = named.or_else(|| tag.attr("fo", "font-family").map(|name| Arc::from(name.trim_matches(['\'', '"']))));
        own.size = tag.attr("fo", "font-size").and_then(points).filter(|p| *p > 0.0).map(|p| (p.min(1000.0) * 100.0 + 0.5) as u32);
        own.bold = tag.attr("fo", "font-weight").map(|w| w == "bold" || w.parse::<u32>().is_ok_and(|w| w >= 600));
        own.italic = tag.attr("fo", "font-style").map(|style| style != "normal");
        own.strike = not("text-line-through-style").or_else(|| not("text-line-through-type"));
        own.underline = not("text-underline-style").map(|on| match (on, tag.attr("style", "text-underline-type")) {
            (false, _) => Underline::None,
            (true, Some("double")) => Underline::Double,
            _ => Underline::Single,
        });
        own.colour = match tag.attr("style", "use-window-font-color") {
            Some("true") => Some(None),
            _ => tag.attr("fo", "color").map(|text| colour(text).map(Colour::rgb)),
        };
    }

    /// The style with its parents, the nearest first.
    fn chain<'a>(&'a self, family: &str, name: &str) -> Vec<&'a Own> {
        let mut chain = Vec::new();
        let mut next = self.get(family, name);
        while let Some(own) = next.filter(|_| chain.len() < DEEPEST) {
            chain.push(own);
            next = own.parent.as_ref().and_then(|name| self.get(family, name));
        }
        chain.extend(self.defaults.get(family));
        chain
    }

    /// The font of a part of a text inside a cell.
    pub fn run(&self, name: &str, cell: &Font) -> Font {
        let mut font = cell.clone();
        // From the farthest to the nearest, which counts most. The default of text is not that of cells.
        let mut chain = self.chain("text", name);
        if self.defaults.contains_key("text") {
            chain.pop();
        }
        chain.iter().rev().for_each(|own| set_font(&mut font, own));
        font
    }

    fn style(&self, name: &str) -> Style {
        let mut style = Style::default();
        let mut fixed = true;
        for own in self.chain("table-cell", name).iter().rev() {
            set_font(&mut style.font, own);
            if let Some(name) = &own.format {
                style.format = Arc::from(self.formats.code(name));
            }
            if let Some(fill) = own.fill {
                style.fill = fill;
            }
            let Borders { left, right, top, bottom } = &mut style.borders;
            for (side, own) in [left, right, top, bottom].into_iter().zip(own.borders) {
                *side = own.unwrap_or(*side);
            }
            let align = &mut style.align;
            fixed = own.fixed.unwrap_or(fixed || own.across.is_some());
            align.across = own.across.unwrap_or(align.across);
            align.down = own.down.unwrap_or(align.down);
            align.wrap = own.wrap.unwrap_or(align.wrap);
            align.indent = own.indent.unwrap_or(align.indent);
            align.turn = own.turn.unwrap_or(align.turn);
            align.shrink = own.shrink.unwrap_or(align.shrink);
            (style.locked, style.hide_formula) = own.protect.unwrap_or((style.locked, style.hide_formula));
        }
        if !fixed {
            style.align.across = Across::General;
        }
        style
    }

    pub fn set_default(&self, book: &mut Workbook) {
        book.styles.set_default(self.style("Default"));
    }

    pub fn cell(&mut self, name: &str, book: &mut Workbook) -> StyleId {
        if let Some(&id) = self.done.get(name) {
            return id;
        }
        let id = book.styles.id(self.style(name));
        self.done.insert(name.into(), id);
        id
    }

    /// What a conditional format changes: everything that differs from the usual cell.
    pub fn look(&self, name: &str) -> Look {
        let mut chain = self.chain("table-cell", name);
        // The last ones are the usual look of all cells.
        let usual = self.chain("table-cell", "Default").len();
        chain.truncate(chain.len().saturating_sub(usual).max(usize::from(name != "Default")));
        let mut look = Look::default();
        for own in chain.iter().rev() {
            look.bold = own.bold.or(look.bold);
            look.italic = own.italic.or(look.italic);
            look.strike = own.strike.or(look.strike);
            look.underline = own.underline.map(|u| u != Underline::None).or(look.underline);
            look.colour = own.colour.flatten().or(look.colour);
            look.fill = own.fill.flatten().or(look.fill);
            if let Some(name) = &own.format {
                look.format = Some(Arc::from(self.formats.code(name)));
            }
            if own.borders.iter().any(Option::is_some) {
                let [left, right, top, bottom] = own.borders.map(Option::flatten);
                look.borders = Some(Borders { left, right, top, bottom });
            }
        }
        look
    }
}

fn set_font(font: &mut Font, own: &Own) {
    if let Some(name) = &own.font {
        font.name = name.clone();
    }
    font.size = own.size.unwrap_or(font.size);
    font.bold = own.bold.unwrap_or(font.bold);
    font.italic = own.italic.unwrap_or(font.italic);
    font.strike = own.strike.unwrap_or(font.strike);
    font.underline = own.underline.unwrap_or(font.underline);
    font.colour = own.colour.unwrap_or(font.colour);
}

fn cell(tag: &Tag, own: &mut Own) {
    own.fill = tag.attr("fo", "background-color").map(|text| colour(text).map(Colour::rgb));
    if let Some(all) = tag.attr("fo", "border") {
        own.borders = [Some(border(all)); 4];
    }
    for (place, name) in ["border-left", "border-right", "border-top", "border-bottom"].into_iter().enumerate() {
        if let Some(one) = tag.attr("fo", name) {
            own.borders[place] = Some(border(one));
        }
    }
    own.fixed = tag.attr("style", "text-align-source").map(|source| source == "fix");
    own.down = match tag.attr("style", "vertical-align") {
        Some("top") => Some(Down::Top),
        Some("middle") => Some(Down::Middle),
        Some("bottom" | "automatic") => Some(Down::Bottom),
        _ => None,
    };
    own.wrap = tag.attr("fo", "wrap-option").map(|wrap| wrap == "wrap");
    own.shrink = tag.attr("style", "shrink-to-fit").map(|shrink| shrink == "true");
    own.turn = tag.attr("style", "rotation-angle").and_then(|angle| angle.trim_end_matches("deg").parse::<f64>().ok()).map(|angle| {
        let turn = angle.clamp(-360.0, 720.0) as i32 % 360;
        (if turn > 180 { turn - 360 } else { turn }).clamp(-90, 90) as i8
    });
    own.protect = tag.attr("style", "cell-protect").map(|words| {
        let has = |word| words.split_ascii_whitespace().any(|w| w == word);
        (has("protected") || has("hidden-and-protected"), has("formula-hidden") || has("hidden-and-protected"))
    });
}

/// `0.75pt solid #ff0000`
fn border(text: &str) -> Option<Border> {
    let (mut width, mut stroke, mut own) = (0.75, None, None);
    for word in text.split_ascii_whitespace() {
        match word {
            "none" | "hidden" => return None,
            "solid" => {}
            "dotted" => stroke = Some(Stroke::Dotted),
            "dashed" | "fine-dashed" | "dash-dot" | "dash-dot-dot" => stroke = Some(Stroke::Dashed),
            "double" | "double-thin" | "groove" | "ridge" => stroke = Some(Stroke::Double),
            _ if word.starts_with('#') => own = colour(word).map(Colour::rgb),
            _ => width = points(word).unwrap_or(width),
        }
    }
    let stroke = stroke.unwrap_or(match width {
        w if w < 0.3 => Stroke::Hair,
        w if w < 1.25 => Stroke::Thin,
        w if w < 2.2 => Stroke::Medium,
        _ => Stroke::Thick,
    });
    // Black is what an automatic colour becomes in this format.
    Some(Border { stroke, colour: own.filter(|c| c.rgb != 0) })
}
