//! Formats that follow the values, and what may be typed into cells.
use crate::{formula::{self, Names}, record::Data, styles::{stroke, underline, Styles}, text, Error};
use alloc::{string::String, sync::Arc, vec::Vec};
use libsheet::{formula::{read_or_keep, Body}, sheet::{Allow, Look, Relation, Rule, Validation, When}, style::{Border, Borders, Underline}, Area, At, Formula, Grammar, SheetId, Workbook};

pub fn areas(data: &mut Data, count: u16) -> Result<Vec<Area>, Error> {
    (0..count).map(|_| {
        let (first, last, left, right) = (data.u16()?, data.u16()?, data.u16()?, data.u16()?);
        // No sheet of this format has more columns
        Ok(Area::new(At::new(first.into(), left.min(255).into()), At::new(last.into(), right.min(255).into())))
    }).collect()
}

fn relation(number: u8) -> Option<Relation> {
    Some(match number {
        1 => Relation::Between,
        2 => Relation::Outside,
        3 => Relation::Equal,
        4 => Relation::Not,
        5 => Relation::Greater,
        6 => Relation::Less,
        7 => Relation::GreaterEqual,
        8 => Relation::LessEqual,
        _ => return None,
    })
}

/// What a formula in a condition needs to know.
pub struct Place<'a> {
    pub book: &'a Workbook,
    pub sheet: SheetId,
    pub names: &'a mut Names,
}

impl Place<'_> {
    /// `None` for formulas that would not be right.
    fn formula(&mut self, steps: &[u8], base: At) -> Result<Option<Formula>, Error> {
        let text = formula::text(steps, &mut Data::new(&[]), base, self.names)?;
        let formula = text.map(|text| read_or_keep(self.book, self.sheet, &text, Grammar::XLSX));
        Ok(formula.filter(|formula| !formula.frozen && !matches!(formula.body, Body::Raw(..))))
    }
}

/// A rule of a conditional format. `None` if it cannot be taken over.
pub fn rule(data: &mut Data, areas: &[Area], order: i32, styles: &Styles, place: &mut Place) -> Result<Option<Rule>, Error> {
    let (kind, relation, first, second) = (data.u8()?, relation(data.u8()?), data.u16()?, data.u16()?);
    let look = look(data, styles)?;
    let Some(base) = areas.first().map(|area| area.first) else { return Ok(None) };
    let one = place.formula(data.take(first.into())?, base)?;
    let two = if second > 0 { Some(place.formula(data.take(second.into())?, base)?) } else { None };
    let when = match (kind, relation, one, two) {
        (1, Some(is @ (Relation::Between | Relation::Outside)), Some(one), Some(Some(two))) => When::Is(is, Vec::from([one, two])),
        (1, Some(is), Some(one), None) if !matches!(is, Relation::Between | Relation::Outside) => When::Is(is, Vec::from([one])),
        (2, _, Some(one), _) => When::Formula(one),
        _ => return Ok(None),
    };
    // In these files the first rule that is met ends the search.
    Ok(Some(Rule { areas: areas.into(), when, look, order, stop: true }))
}

fn look(data: &mut Data, styles: &Styles) -> Result<Look, Error> {
    let (flags, more) = (data.u32()?, data.u16()?);
    let has = |bit: u32| flags & 1 << bit != 0;
    let mut look = Look::default();
    if has(25) {
        look.format = Some(if more & 1 != 0 {
            let size = usize::from(data.u16()?);
            let mut own = Data::new(data.take(size.checked_sub(2).ok_or(Error::Damaged)?)?);
            Arc::from(text::long(&mut own)?)
        } else {
            let number = data.u16()? >> 8;
            styles.format(number)
        });
    }
    if has(26) {
        let mut font = Data::new(data.take(118)?);
        font.skip(68)?;
        let (style, weight) = (font.u32()?, font.u16()?);
        font.skip(2)?;
        let line = font.u8()?;
        font.skip(3)?;
        let colour = font.u32()?;
        font.skip(4)?;
        let unset = font.u32()?;
        font.skip(4)?;
        let no_line = font.u32()?;
        if unset & 2 == 0 {
            look.italic = Some(style & 2 != 0);
            look.bold = Some(weight >= 600);
        }
        look.strike = Some(style & 0x80 != 0).filter(|_| unset & 0x80 == 0);
        look.underline = Some(underline(line) != Underline::None).filter(|_| no_line == 0);
        look.colour = u16::try_from(colour).ok().and_then(|colour| styles.colour(colour));
    }
    if has(27) {
        data.skip(8)?;
    }
    if has(28) {
        let (kinds, colours) = (u32::from(data.u16()?), data.u32()?);
        data.skip(2)?;
        let border = |place: u32, colour: u32| {
            let stroke = stroke(kinds >> (4 * place) & 15).filter(|_| !has(10 + place))?;
            Some(Border { stroke, colour: styles.colour((colours >> colour & 127) as u16) })
        };
        look.borders = Some(Borders { left: border(0, 0), right: border(1, 7), top: border(2, 16), bottom: border(3, 23) });
    }
    if has(29) {
        let (pattern, colours) = (data.u16()? >> 10, data.u16()?);
        // Here a full pattern has the colour of the back.
        let number = if has(16) || pattern <= 1 { colours >> 7 & 127 } else { colours & 127 };
        look.fill = styles.colour(number);
    }
    if has(30) {
        data.skip(2)?;
    }
    Ok(look)
}

/// What may be typed into cells. `None` if it cannot be taken over.
pub fn validation(data: &mut Data, place: &mut Place) -> Result<Option<Validation>, Error> {
    let flags = data.u32()?;
    let mut said = || Ok::<String, Error>(text::long(data)?.trim_matches('\0').into());
    let (hint_title, refusal_title, hint, refusal) = (said()?, said()?, said()?, said()?);
    let mut steps = || {
        let size = data.u16()?;
        data.skip(2)?;
        data.take(size.into())
    };
    let (one, two) = (steps()?, steps()?);
    let count = data.u16()?;
    let areas = areas(data, count)?;
    let Some(base) = areas.first().map(|area| area.first) else { return Ok(None) };
    let relation = relation((flags >> 20 & 15) as u8 + 1);
    let kind = flags & 15;
    let allow = if kind == 3 && flags & 0x80 != 0 {
        // The list is one text with a zero between its parts.
        let mut one = Data::new(one);
        if one.u8()? != 0x17 {
            return Ok(None);
        }
        Allow::List(text::short(&mut one)?.split('\0').map(|part| Arc::from(part.trim())).collect())
    } else {
        let Some(first) = place.formula(one, base)? else { return Ok(None) };
        let mut both = Vec::from([first.clone()]);
        if matches!(relation, Some(Relation::Between | Relation::Outside)) && !matches!(kind, 3 | 7) {
            let Some(second) = place.formula(two, base)? else { return Ok(None) };
            both.push(second);
        }
        match (kind, relation) {
            (3, _) => Allow::ListFrom(first),
            (7, _) => Allow::Formula(first),
            (1, Some(is)) => Allow::Whole(is, both),
            (2, Some(is)) => Allow::Decimal(is, both),
            (4, Some(is)) => Allow::Date(is, both),
            (5, Some(is)) => Allow::Time(is, both),
            (6, Some(is)) => Allow::Length(is, both),
            _ => return Ok(None),
        }
    };
    let shown = |bit: u32, title: String, text: String| (flags & 1 << bit != 0 && !(title.is_empty() && text.is_empty())).then_some((title, text));
    Ok(Some(Validation {
        areas,
        allow,
        empty_too: flags & 0x100 != 0,
        strict: flags >> 4 & 7 == 0 && flags & 1 << 19 != 0,
        hint: shown(18, hint_title, hint),
        refusal: shown(19, refusal_title, refusal),
    }))
}
