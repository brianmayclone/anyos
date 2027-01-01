//! How cells look: styles of cells and of the text in them, each based on another one.
use alloc::{collections::BTreeMap, sync::Arc, vec::Vec};
use libdocument::Colour as Shade;
use libiwork::{chain, grid::Grid, letters::{border, fill, Glyphs}, proto::Message, Store};
use libsheet::style::{Across, Border, Borders, Colour, Down, Font, Stroke, Style, Underline};

/// Styles in the order in which they count, the last one first
type Chain<'a> = Vec<(u64, Message<'a>)>;

fn field<'a, T>(chain: &Chain<'a>, get: impl Fn(Message<'a>) -> Option<T>) -> Option<T> {
    chain.iter().rev().find_map(|(_, style)| get(style.message(11)?))
}

fn colour(from: Shade) -> Option<Colour> {
    match from {
        Shade::Rgb(rgb) => Some(Colour::rgb(rgb)),
        _ => None,
    }
}

/// `TSD.StrokeArchive`
fn line(from: Message) -> Option<Border> {
    let width = border(from).width as f64 / libdocument::length::POINT as f64;
    if width <= 0.0 {
        return None;
    }
    let stroke = match width {
        _ if from.message(6).is_some_and(|pattern| pattern.number(1) == Some(0)) => Stroke::Dashed,
        w if w < 0.5 => Stroke::Hair,
        w if w < 1.25 => Stroke::Thin,
        w if w < 2.2 => Stroke::Medium,
        _ => Stroke::Thick,
    };
    // Black is what an automatic colour is.
    Some(Border { stroke, colour: colour(border(from).colour).filter(|colour| colour.rgb != 0) })
}

/// Pieces of lines that were set by hand: start, end and look
type Pieces = Vec<(i64, i64, Option<Border>)>;

/// The looks of one table
pub struct Looks<'a> {
    store: &'a Store,
    ready: BTreeMap<(Option<u64>, Option<u64>), Arc<Style>>,
    band: Option<Colour>,
    across: Option<Border>,
    down: Option<Border>,
    between_rows: Option<Border>,
    between_columns: Option<Border>,
    below_head: Option<Border>,
    /// Left, right, top and bottom of cells, by column or row
    own: [BTreeMap<u32, Pieces>; 4],
}

impl<'a> Looks<'a> {
    pub fn new(store: &'a Store, grid: &Grid<'a>) -> Looks<'a> {
        let style = grid.model.reference(3).map(|id| chain(store, id)).unwrap_or_default();
        let is_on = |id: u32| field(&style, |table| table.flag(id)).unwrap_or(true);
        let stroke = |on: u32, id: u32| field(&style, |table| table.message(id)).filter(|_| is_on(on)).and_then(line);
        Looks {
            store,
            ready: BTreeMap::new(),
            band: field(&style, |table| table.message(2)).and_then(fill).and_then(colour).filter(|_| is_on(1)),
            across: stroke(38, 58),
            down: stroke(38, 59),
            between_rows: stroke(34, 60),
            between_columns: stroke(33, 61),
            below_head: field(&style, |table| table.message(46)).and_then(line),
            own: own(store, grid.model),
        }
    }

    /// The look of a cell, without its number format
    pub fn at(&mut self, grid: &Grid, row: usize, column: usize) -> Style {
        let cell = grid.cells.get(&(row as u32, column as u32));
        let (text, face) = grid.region(row, column);
        let ids = (cell.and_then(|cell| cell.text_style).or(text), cell.and_then(|cell| cell.style).or(face));
        let store = self.store;
        let mut style = Style::clone(self.ready.entry(ids).or_insert_with(|| Arc::new(read(store, ids))));
        let is_body = row >= grid.header_rows && row < grid.rows.len() - grid.footer_rows && column >= grid.header_columns;
        if is_body && (row - grid.header_rows) % 2 == 1 && style.fill.is_none_or(|fill| fill.rgb == 0xFF_FFFF) {
            style.fill = self.band.or(style.fill);
        }
        let (last_row, last_column) = (row + 1 == grid.rows.len(), column + 1 == grid.columns.len());
        let own = |side: usize, line: usize, place: usize| {
            let (pieces, place) = (self.own[side].get(&(line as u32))?, place as i64);
            let before = pieces.partition_point(|(start, ..)| *start <= place);
            pieces[..before].last().filter(|(_, end, _)| place < *end).map(|(.., line)| *line)
        };
        style.borders = Borders {
            left: own(0, column, row).unwrap_or(if column == 0 { self.down } else { self.between_columns }),
            right: own(1, column, row).unwrap_or(if last_column { self.down } else { self.between_columns }),
            top: own(2, row, column).unwrap_or(match row {
                0 => self.across,
                _ if row == grid.header_rows => self.below_head.or(self.between_rows),
                _ => self.between_rows,
            }),
            bottom: own(3, row, column).unwrap_or(match row + 1 {
                _ if last_row => self.across,
                next if next == grid.header_rows => self.below_head.or(self.between_rows),
                _ => self.between_rows,
            }),
        };
        style
    }
}

fn own(store: &Store, model: Message) -> [BTreeMap<u32, Pieces>; 4] {
    let mut found: [BTreeMap<u32, Pieces>; 4] = Default::default();
    let Some(sidecar) = model.reference(49).and_then(|id| store.object(id)) else { return found };
    for (side, lines) in found.iter_mut().enumerate() {
        for layer in sidecar.message.references(side as u32 + 4).filter_map(|id| store.object(id)) {
            let Some(at) = layer.message.number(1) else { continue };
            let pieces = layer.message.messages(2).filter_map(|run| {
                let start = run.signed(1).unwrap_or(0);
                Some((start, start.checked_add(i64::try_from(run.number(2)?).ok()?)?, line(run.message(3)?)))
            });
            let mut pieces: Pieces = pieces.collect();
            pieces.sort_by_key(|(start, ..)| *start);
            lines.entry(at as u32).or_insert(pieces);
        }
    }
    found
}

/// The styles of a text and of a cell together
fn read(store: &Store, (text, cell): (Option<u64>, Option<u64>)) -> Style {
    let mut style = Style::default();
    if let Some(id) = text {
        let mut glyphs = Glyphs::default();
        for (_, message) in chain(store, id) {
            if let Some(letters) = message.message(11) {
                glyphs.put(letters);
            }
            if let Some(side) = message.message(12).and_then(|para| para.number(1)) {
                style.align.across = [Across::Left, Across::Right, Across::Centre, Across::Justify, Across::General][(side as usize).min(4)];
            }
        }
        let own = glyphs.own;
        style.font = Font {
            name: Arc::from(own.font.as_deref().unwrap_or("")),
            size: own.size.map_or(1100, |half| u32::from(half) * 50),
            bold: own.bold.unwrap_or(false),
            italic: own.italic.unwrap_or(false),
            strike: own.strike.unwrap_or(false),
            underline: match own.underline {
                None | Some(libdocument::Underline::None) => Underline::None,
                Some(libdocument::Underline::Double) => Underline::Double,
                _ => Underline::Single,
            },
            colour: own.colour.and_then(colour).filter(|colour| colour.rgb != 0),
        };
    }
    let cell = cell.map(|id| chain(store, id)).unwrap_or_default();
    style.fill = field(&cell, |cell| cell.message(1)).and_then(fill).and_then(colour);
    style.align.down = match field(&cell, |cell| cell.number(8)) {
        Some(1) => Down::Middle,
        Some(2) => Down::Bottom,
        _ => Down::Top,
    };
    style.align.wrap = field(&cell, |cell| cell.flag(3)).unwrap_or(false);
    style
}
