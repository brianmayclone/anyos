//! Fonts, colours and looks of cells.
use crate::{record::Data, text, Error};
use alloc::{collections::BTreeMap, sync::Arc, vec::Vec};
use libsheet::{style::*, Workbook};
use libxlsx::common::{built_in, INDEXED};

pub struct Styles {
    fonts: Vec<Font>,
    font_colours: Vec<u16>,
    pub formats: BTreeMap<u16, Arc<str>>,
    looks: Vec<Vec<u8>>,
    colours: [u32; 56],
    /// Numbers of the finished looks
    pub ids: Vec<StyleId>,
    /// A pattern became one colour, or something like it.
    pub simplified: bool,
}

impl Default for Styles {
    fn default() -> Self {
        Styles { fonts: Vec::new(), font_colours: Vec::new(), formats: BTreeMap::new(), looks: Vec::new(), colours: INDEXED, ids: Vec::new(), simplified: false }
    }
}

impl Styles {
    pub fn add_font(&mut self, data: &mut Data) -> Result<(), Error> {
        let (height, flags, colour, weight) = (data.u16()?, data.u16()?, data.u16()?, data.u16()?);
        data.skip(2)?;
        let underline = underline(data.u8()?);
        data.skip(3)?;
        let name = text::short(data)?;
        self.fonts.push(Font {
            name: Arc::from(name),
            size: u32::from(height) * 5,
            bold: weight >= 600,
            italic: flags & 2 != 0,
            strike: flags & 8 != 0,
            underline,
            colour: None,
        });
        self.font_colours.push(colour);
        Ok(())
    }

    pub fn add_format(&mut self, data: &mut Data) -> Result<(), Error> {
        let number = data.u16()?;
        self.formats.insert(number, Arc::from(text::long(data)?));
        Ok(())
    }

    pub fn add_look(&mut self, data: &mut Data) -> Result<(), Error> {
        self.looks.push(data.take(20)?.into());
        Ok(())
    }

    pub fn set_colours(&mut self, data: &mut Data) -> Result<(), Error> {
        for place in 0..usize::from(data.u16()?).min(self.colours.len()) {
            let rgb = data.take(4)?;
            self.colours[place] = u32::from_be_bytes([0, rgb[0], rgb[1], rgb[2]]);
        }
        Ok(())
    }

    /// `None` is the colour that the program takes by itself.
    pub fn colour(&self, number: u16) -> Option<Colour> {
        let place = match number {
            0..=7 => return Some(Colour::rgb(INDEXED[usize::from(number)])),
            8..=63 => usize::from(number) - 8,
            _ => return None,
        };
        Some(Colour::rgb(self.colours[place]))
    }

    /// Font number 4 does not exist.
    pub fn font(&self, number: u16) -> Font {
        let place = usize::from(if number > 4 { number - 1 } else { number });
        let mut font = self.fonts.get(place).cloned().unwrap_or_default();
        font.colour = self.font_colours.get(place).and_then(|colour| self.colour(*colour));
        font
    }

    pub fn format(&self, number: u16) -> Arc<str> {
        self.formats.get(&number).cloned().unwrap_or_else(|| Arc::from(built_in(number.into()).unwrap_or("General")))
    }

    /// When all parts are there. Look number 15 is that of cells without one.
    pub fn finish(&mut self, book: &mut Workbook) -> Result<(), Error> {
        if let Some(usual) = self.looks.get(15).cloned() {
            let usual = self.look(&usual)?;
            book.styles.set_default(usual);
        }
        for look in core::mem::take(&mut self.looks) {
            let look = self.look(&look)?;
            self.ids.push(book.styles.id(look));
        }
        Ok(())
    }

    pub fn id(&self, number: u16) -> StyleId {
        self.ids.get(usize::from(number)).copied().unwrap_or_default()
    }

    fn look(&mut self, bytes: &[u8]) -> Result<Style, Error> {
        let mut data = Data::new(bytes);
        let (font, format, flags) = (data.u16()?, data.u16()?, data.u16()?);
        let (align, turn, indent) = (data.u8()?, data.u8()?, data.u8()?);
        data.skip(1)?;
        let (lines, colours, fill) = (data.u32()?, data.u32()?, data.u16()?);
        let across = match align & 7 {
            0 => Across::General,
            2 | 6 => Across::Centre,
            3 => Across::Right,
            5 | 7 => Across::Justify,
            _ => Across::Left,
        };
        let down = match align >> 4 & 7 {
            0 => Down::Top,
            2 => Down::Bottom,
            _ => Down::Middle,
        };
        self.simplified |= matches!(align & 7, 4 | 6) || turn == 255 || colours >> 21 & 15 != 0 && lines >> 30 != 0;
        let border = |kind: u32, colour: u32| Some(Border { stroke: stroke(kind & 15)?, colour: self.colour((colour & 127) as u16) });
        let borders = Borders {
            left: border(lines, lines >> 16),
            right: border(lines >> 4, lines >> 23),
            top: border(lines >> 8, colours),
            bottom: border(lines >> 12, colours >> 7),
        };
        Ok(Style {
            font: self.font(font),
            fill: self.fill(colours >> 26, fill & 127, fill >> 7 & 127),
            borders,
            align: Align {
                across,
                down,
                wrap: align & 8 != 0,
                indent: indent & 15,
                turn: match turn {
                    0..=90 => turn as i8,
                    91..=180 => (90 - i16::from(turn)) as i8,
                    _ => 0,
                },
                shrink: indent & 16 != 0,
            },
            format: self.format(format),
            locked: flags & 1 != 0,
            hide_formula: flags & 2 != 0,
        })
    }

    /// A pattern of two colours becomes the one between them.
    fn fill(&mut self, pattern: u32, front: u16, back: u16) -> Option<Colour> {
        let own = |number: u16, usual| self.colour(number).map_or(usual, |colour| colour.rgb);
        let (front, back) = (own(front, 0), own(back, 0xFF_FFFF));
        /// How much of the front colour shows, in sixteenths
        const SHARE: [u32; 19] = [0, 16, 8, 12, 4, 8, 8, 8, 8, 8, 12, 4, 4, 4, 4, 7, 7, 2, 1];
        let share = *SHARE.get(pattern as usize)?;
        self.simplified |= pattern > 1;
        let mix = |shift: u32| ((front >> shift & 255) * share + (back >> shift & 255) * (16 - share)) / 16 << shift;
        (pattern > 0).then(|| Colour::rgb(mix(16) | mix(8) | mix(0)))
    }
}

pub fn underline(number: u8) -> Underline {
    match number {
        0 => Underline::None,
        2 | 0x22 => Underline::Double,
        _ => Underline::Single,
    }
}

pub fn stroke(number: u32) -> Option<Stroke> {
    Some(match number {
        0 => return None,
        2 => Stroke::Medium,
        3 | 9 | 11 => Stroke::Dashed,
        4 => Stroke::Dotted,
        5 => Stroke::Thick,
        6 => Stroke::Double,
        7 => Stroke::Hair,
        8 | 10 | 12 | 13 => Stroke::Medium,
        _ => Stroke::Thin,
    })
}

