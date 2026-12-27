//! Table layout after CSS 2.2 section 17 and CSS Tables Level 3.
//!
//! Tables, row groups and rows get boxes of their own. Missing parts of a
//! table are generated, so that `display: table` works on any element.

use crate::css::deferred::percent_of;
use alloc::vec;
use alloc::vec::Vec;

use super::block::{build_block, build_block_internal, finish_position, styled_box};
use super::{edges_from, flex, layout_children, BoxType, Edges, LayoutBox};
use crate::dom::{Dom, NodeId, NodeType};
use crate::style::{
    resolve_margins, BorderSide, BorderStyleVal, BoxSizing, ComputedStyle, Display, FloatVal, Position, PseudoStyles,
    TablePart, VerticalAlign, Visibility,
};
use crate::ImageCache;

const EMPTY: usize = usize::MAX;

/// Everything that stays the same during the layout of one table.
#[derive(Clone, Copy)]
struct Context<'a> {
    dom: &'a Dom,
    styles: &'a [ComputedStyle],
    pseudo: &'a PseudoStyles,
    images: &'a ImageCache,
    viewport_w: i32,
    /// The table, or the parent of generated tables.
    node: NodeId,
}

/// The space a table is offered.
pub(super) struct Space {
    pub available_width: i32,
    pub parent_height: i32,
    pub forced_width: Option<i32>,
    pub forced_height: Option<i32>,
}

struct Cell {
    /// None for generated cells, which contain `content`.
    node: Option<NodeId>,
    content: Vec<NodeId>,
    row: usize,
    col: usize,
    colspan: usize,
    rowspan: usize,
    /// Top, right, bottom, left.
    borders: [BorderSide; 4],
}

struct Row {
    node: Option<NodeId>,
    group: Option<NodeId>,
}

#[derive(Default)]
struct Grid {
    rows: Vec<Row>,
    cells: Vec<Cell>,
    /// The `col` elements by column.
    cols: Vec<NodeId>,
    /// The cell in each slot, by row and column.
    slots: Vec<Vec<usize>>,
    columns: usize,
    caption: Option<NodeId>,
}

#[derive(Clone, Copy, Default)]
struct Column {
    min: i32,
    max: i32,
    /// Hundredths of a percent.
    percent: i32,
    /// A length was specified.
    constrained: bool,
}

/// The role of a node inside a table. Rows and cells that float or are
/// positioned become blocks, tables stay tables (CSS 2, section 9.7).
pub(super) fn part(style: &ComputedStyle) -> TablePart {
    if style.table_part == TablePart::Table {
        TablePart::Table
    } else if style.float != FloatVal::None || matches!(style.position, Position::Absolute | Position::Fixed) {
        TablePart::None
    } else {
        style.table_part
    }
}

/// Boxes that need a table around them.
pub(super) fn is_internal(style: &ComputedStyle) -> bool {
    !matches!(part(style), TablePart::None | TablePart::Table)
}

fn span(dom: &Dom, node: NodeId, name: &str) -> Option<usize> {
    dom.attr(node, name)?.trim().parse().ok()
}

impl<'a> Context<'a> {
    /// The children that take part in the table, with `display: contents`
    /// replaced by its children.
    fn in_flow(&self, nodes: &[NodeId], out: &mut Vec<NodeId>) {
        for &id in nodes {
            let style = &self.styles[id];
            match &self.dom.get(id).node_type {
                NodeType::Comment(_) => continue,
                NodeType::Element { .. } if style.display == Display::Contents => {
                    self.in_flow(self.pseudo.children(self.dom, id), out);
                    continue;
                }
                _ => {}
            }
            let column = matches!(style.table_part, TablePart::Column | TablePart::ColumnGroup);
            if (style.display == Display::None && !column)
                || matches!(style.position, Position::Absolute | Position::Fixed)
            {
                continue;
            }
            out.push(id);
        }
    }

    fn is_space(&self, id: NodeId) -> bool {
        matches!(&self.dom.get(id).node_type, NodeType::Text(text) if text.trim().is_empty())
    }

    /// Cells of a row; anything else is wrapped into generated ones.
    fn cells_of(&self, nodes: &[NodeId]) -> Vec<(Option<NodeId>, Vec<NodeId>)> {
        let mut cells: Vec<(Option<NodeId>, Vec<NodeId>)> = Vec::new();
        for &id in nodes {
            if part(&self.styles[id]) == TablePart::Cell {
                cells.push((Some(id), Vec::new()));
            } else if let Some((None, content)) = cells.last_mut() {
                content.push(id);
            } else if !self.is_space(id) {
                cells.push((None, vec![id]));
            }
        }
        cells
    }

    fn add_row(&self, grid: &mut Grid, node: Option<NodeId>, group: Option<NodeId>, nodes: &[NodeId], from: usize) {
        let row = grid.rows.len();
        grid.rows.push(Row { node, group });
        grid.slots.resize_with(row + 1, Vec::new);
        // Cells of earlier rows of the group may reach into this one.
        for index in 0..grid.cells.len() {
            let cell = &grid.cells[index];
            if cell.row >= from && cell.row < row && cell.row + cell.rowspan > row {
                let (from, to) = (cell.col, cell.col + cell.colspan);
                occupy(&mut grid.slots[row], from, to, index);
            }
        }
        let mut col = 0;
        for (node, content) in self.cells_of(nodes) {
            while grid.slots[row].get(col).is_some_and(|&slot| slot != EMPTY) {
                col += 1;
            }
            let spans = |name| node.and_then(|id| span(self.dom, id, name)).unwrap_or(1);
            let colspan = spans("colspan").clamp(1, 1000);
            // Zero reaches to the end of the group.
            let rowspan = match spans("rowspan") {
                0 => 65534,
                rows => rows.min(65534),
            };
            occupy(&mut grid.slots[row], col, col + colspan, grid.cells.len());
            grid.columns = grid.columns.max(col + colspan);
            grid.cells.push(Cell {
                node, content, row, col, colspan, rowspan, borders: [BorderSide::none(); 4],
            });
            col += colspan;
        }
    }

    fn add_group(&self, grid: &mut Grid, group: Option<NodeId>, nodes: &[NodeId]) {
        let from = grid.rows.len();
        let mut loose = Vec::new();
        for &id in nodes {
            if part(&self.styles[id]) == TablePart::Row {
                self.add_loose(grid, group, &mut loose, from);
                let mut children = Vec::new();
                self.in_flow(self.pseudo.children(self.dom, id), &mut children);
                self.add_row(grid, Some(id), group, &children, from);
            } else {
                loose.push(id);
            }
        }
        self.add_loose(grid, group, &mut loose, from);
        let end = grid.rows.len();
        for cell in grid.cells.iter_mut().filter(|cell| cell.row >= from) {
            cell.rowspan = cell.rowspan.min(end - cell.row);
        }
    }

    fn add_loose(&self, grid: &mut Grid, group: Option<NodeId>, loose: &mut Vec<NodeId>, from: usize) {
        if loose.iter().any(|&id| !self.is_space(id)) {
            self.add_row(grid, None, group, loose, from);
        }
        loose.clear();
    }

    fn grid(&self, nodes: &[NodeId], collapse: bool, anonymous: bool) -> Grid {
        let mut children = Vec::new();
        self.in_flow(nodes, &mut children);
        let mut grid = Grid::default();
        let (mut header, mut footer) = (None, None);
        let mut bodies: Vec<(Option<NodeId>, Vec<NodeId>)> = Vec::new();
        for id in children {
            match part(&self.styles[id]) {
                TablePart::Caption => grid.caption = grid.caption.or(Some(id)),
                TablePart::Column => self.add_columns(&mut grid, id),
                TablePart::ColumnGroup => {
                    let mut columns = Vec::new();
                    self.in_flow(self.pseudo.children(self.dom, id), &mut columns);
                    columns.retain(|&column| part(&self.styles[column]) == TablePart::Column);
                    if columns.is_empty() {
                        self.add_columns(&mut grid, id);
                    }
                    for column in columns {
                        self.add_columns(&mut grid, column);
                    }
                }
                TablePart::HeaderGroup if header.is_none() => header = Some(id),
                TablePart::FooterGroup if footer.is_none() => footer = Some(id),
                TablePart::HeaderGroup | TablePart::FooterGroup | TablePart::RowGroup => {
                    bodies.push((Some(id), Vec::new()));
                }
                _ => match bodies.last_mut() {
                    Some((None, loose)) => loose.push(id),
                    _ if self.is_space(id) => {}
                    _ => bodies.push((None, vec![id])),
                },
            }
        }
        if let Some(id) = header {
            bodies.insert(0, (Some(id), Vec::new()));
        }
        if let Some(id) = footer {
            bodies.push((Some(id), Vec::new()));
        }
        for (group, loose) in bodies {
            let mut rows = loose;
            if let Some(id) = group {
                self.in_flow(self.pseudo.children(self.dom, id), &mut rows);
            }
            self.add_group(&mut grid, group, &rows);
        }
        grid.columns = grid.columns.max(grid.cols.len());
        for index in 0..grid.cells.len() {
            grid.cells[index].borders = if collapse {
                self.collapsed_borders(&grid, index, anonymous)
            } else {
                grid.cells[index].node.map_or([BorderSide::none(); 4], |id| sides(&self.styles[id]))
            };
        }
        grid
    }

    fn add_columns(&self, grid: &mut Grid, id: NodeId) {
        let count = span(self.dom, id, "span").unwrap_or(1).clamp(1, 1000);
        grid.cols.extend(core::iter::repeat_n(id, count));
    }

    /// Resolve the borders shared with the neighbours. The cell at the right
    /// or below draws the common line, the last ones also the outer edges.
    fn collapsed_borders(&self, grid: &Grid, index: usize, anonymous: bool) -> [BorderSide; 4] {
        let cell = &grid.cells[index];
        let style = |id: Option<NodeId>| id.map(|id| sides(&self.styles[id]));
        let slot = |row: usize, col: usize| {
            grid.slots.get(row).and_then(|slots| slots.get(col)).copied().filter(|&slot| slot != EMPTY)
        };
        let own = style(cell.node);
        let last_row = cell.row + cell.rowspan - 1;
        let last_col = cell.col + cell.colspan - 1;
        let table = (!anonymous).then(|| sides(&self.styles[self.node]));
        // Candidates in the order of preference for equal borders.
        let resolve = |side: usize, beside: Option<Option<NodeId>>, rows: [Option<&Row>; 2], outer: bool| {
            let opposite = (side + 2) % 4;
            let mut winner = own.map_or(BorderSide::none(), |own| own[side]);
            let mut consider = |other: Option<BorderSide>| {
                if let Some(other) = other.filter(|other| wins(other, &winner)) {
                    winner = other;
                }
            };
            consider(style(beside.flatten()).map(|sides| sides[opposite]));
            let [inside, outside] = rows;
            for (row, side) in [(inside, side), (outside, opposite)] {
                consider(style(row.and_then(|row| row.node)).map(|sides| sides[side]));
            }
            let groups = rows.map(|row| row.and_then(|row| row.group));
            if side % 2 == 1 || groups[0] != groups[1] {
                consider(style(groups[0]).map(|sides| sides[side]));
                consider(style(groups[1]).map(|sides| sides[opposite]));
            }
            if outer {
                consider(table.map(|sides| sides[side]));
            }
            if winner.style == BorderStyleVal::Hidden { BorderSide::none() } else { winner }
        };
        let neighbour = |at: Option<usize>| at.map(|at| grid.cells[at].node);
        let row = |at: usize| grid.rows.get(at);
        let (first_row, end_row) = (cell.row == 0, last_row + 1 >= grid.rows.len());
        let (first_col, end_col) = (cell.col == 0, last_col + 1 >= grid.columns);
        let above = if first_row { None } else { slot(cell.row - 1, cell.col) };
        let left = if first_col { None } else { slot(cell.row, cell.col - 1) };
        let right = slot(cell.row, last_col + 1);
        let below = slot(last_row + 1, cell.col);
        let top_rows = [row(cell.row), if first_row { None } else { row(cell.row - 1) }];
        [
            resolve(0, neighbour(above), top_rows, first_row),
            // Without a neighbour nobody else would draw this line.
            if right.is_some() { BorderSide::none() } else {
                resolve(1, None, [row(cell.row).filter(|_| end_col), None], end_col)
            },
            if below.is_some() { BorderSide::none() } else {
                resolve(2, None, [row(last_row), row(last_row + 1)], end_row)
            },
            resolve(3, neighbour(left), [row(cell.row).filter(|_| first_col), None], first_col),
        ]
    }

    /// The outer min-content and max-content width of a cell, and its
    /// specified width as length and percentage.
    fn measure(&self, cell: &Cell) -> (i32, i32, Option<i32>, i32) {
        let borders = cell.borders[1].width + cell.borders[3].width;
        let Some(id) = cell.node else {
            let mut widths = (0, 0, true);
            for &id in &cell.content {
                let max = flex::measure_max_content(self.dom, self.styles, self.pseudo, id, self.images, self.viewport_w);
                let min = super::measure_min_content(self.dom, self.styles, self.pseudo, id, self.images, self.viewport_w);
                let inline = matches!(self.dom.get(id).node_type, NodeType::Text(_))
                    || flex::inline_fragment(self.styles[id].display);
                widths.0 = widths.0.max(min);
                widths.1 = if inline && widths.2 { widths.1 + max } else { widths.1.max(max) };
                widths.2 = inline;
            }
            return (widths.0 + borders, widths.1.max(widths.0) + borders, None, 0);
        };
        let style = &self.styles[id];
        let own = style.border_left.width + style.border_right.width;
        let max = flex::measure_max_content(self.dom, self.styles, self.pseudo, id, self.images, self.viewport_w);
        let min = super::measure_min_content(self.dom, self.styles, self.pseudo, id, self.images, self.viewport_w);
        let edges = style.padding_left + style.padding_right + borders;
        let outer = |width: i32| if style.box_sizing == BoxSizing::BorderBox { width.max(edges) } else { width + edges };
        let (mut min, mut max) = (min - own + borders, max - own + borders);
        if let Some(limit) = style.max_width.filter(|&limit| limit >= 0) {
            (min, max) = (min.min(outer(limit)), max.min(outer(limit)));
        }
        if style.min_width > 0 {
            min = min.max(outer(style.min_width));
        }
        let (width, percent) = specified(style);
        (min, max.max(min), width.map(outer), percent)
    }

    /// https://www.w3.org/TR/css-tables-3/#computing-column-measures
    fn columns(&self, grid: &Grid, spacing: i32, fixed: bool) -> Vec<Column> {
        let mut columns = vec![Column::default(); grid.columns];
        for (column, &id) in columns.iter_mut().zip(&grid.cols) {
            let (width, percent) = specified(&self.styles[id]);
            if let Some(width) = width {
                (column.min, column.max, column.constrained) = (0, width, true);
            }
            column.percent = percent;
        }
        let mut wide = Vec::new();
        for cell in grid.cells.iter().filter(|cell| !fixed || cell.row == 0) {
            if cell.colspan > 1 {
                wide.push(cell);
                continue;
            }
            let column = &mut columns[cell.col];
            let (min, max, width, percent) = self.measure(cell);
            if fixed {
                // The first row counts where no column element does.
                if !column.constrained && column.percent == 0 {
                    column.constrained = width.is_some();
                    (column.max, column.percent) = (width.unwrap_or(0), percent);
                }
                continue;
            }
            column.min = column.min.max(min);
            column.max = column.max.max(width.map_or(max, |width| width.max(min)));
            column.constrained |= width.is_some();
            column.percent = column.percent.max(percent);
        }
        wide.sort_by_key(|cell| cell.colspan);
        for cell in wide {
            let (min, max, width, percent) = self.measure(cell);
            let spanned = &mut columns[cell.col..cell.col + cell.colspan];
            let gaps = spacing * (cell.colspan as i32 - 1);
            if fixed {
                let count = cell.colspan as i32;
                for column in spanned.iter_mut().filter(|column| !column.constrained && column.percent == 0) {
                    column.constrained = width.is_some();
                    column.max = width.map_or(0, |width| (width - gaps).max(0) / count);
                    column.percent = percent / count;
                }
                continue;
            }
            // Percentages go to the columns that have none.
            let missing = percent - spanned.iter().map(|column| column.percent).sum::<i32>();
            if missing > 0 {
                let open: Vec<i64> = spanned.iter()
                    .map(|column| if column.percent == 0 { column.max.max(1) as i64 } else { 0 }).collect();
                for (column, share) in spanned.iter_mut().zip(shares(missing, &open)) {
                    column.percent += share;
                }
            }
            let max = width.map_or(max, |width| width.max(min));
            let grow = |spanned: &mut [Column], wanted: i32, max: bool| {
                let size = |column: &Column| if max { column.max } else { column.min };
                let excess = wanted - gaps - spanned.iter().map(size).sum::<i32>();
                if excess <= 0 {
                    return;
                }
                let weigh = |choose: &dyn Fn(&Column) -> bool| -> Vec<i64> {
                    spanned.iter().map(|column| if choose(column) { column.max.max(0) as i64 } else { 0 }).collect()
                };
                let weights = [
                    weigh(&|column| !column.constrained && column.percent == 0),
                    weigh(&|column| column.percent == 0),
                    weigh(&|_| true),
                    vec![1; spanned.len()],
                ].into_iter().find(|weights| weights.iter().any(|&weight| weight > 0)).unwrap();
                for (column, share) in spanned.iter_mut().zip(shares(excess, &weights)) {
                    if max { column.max += share } else { column.min += share }
                }
            };
            grow(spanned, min, false);
            grow(spanned, max, true);
        }
        for column in &mut columns {
            column.max = column.max.max(column.min);
        }
        columns
    }
}

fn occupy(slots: &mut Vec<usize>, from: usize, to: usize, cell: usize) {
    if slots.len() < to {
        slots.resize(to, EMPTY);
    }
    for slot in &mut slots[from..to] {
        if *slot == EMPTY {
            *slot = cell;
        }
    }
}

fn sides(style: &ComputedStyle) -> [BorderSide; 4] {
    [style.border_top, style.border_right, style.border_bottom, style.border_left]
}

/// https://www.w3.org/TR/css-tables-3/#border-specificity
fn wins(other: &BorderSide, current: &BorderSide) -> bool {
    let rank = |style| match style {
        BorderStyleVal::None => 0,
        BorderStyleVal::Inset => 1,
        BorderStyleVal::Groove => 2,
        BorderStyleVal::Outset => 3,
        BorderStyleVal::Ridge => 4,
        BorderStyleVal::Dotted => 5,
        BorderStyleVal::Dashed => 6,
        BorderStyleVal::Solid => 7,
        BorderStyleVal::Double => 8,
        BorderStyleVal::Hidden => 9,
    };
    if current.style == BorderStyleVal::Hidden || other.style == BorderStyleVal::Hidden {
        return current.style != BorderStyleVal::Hidden;
    }
    (other.width, rank(other.style)) > (current.width, rank(current.style))
}

/// The length and the percentage of a specified width.
fn specified(style: &ComputedStyle) -> (Option<i32>, i32) {
    match (style.width, style.width_pct, style.mixed.width_calc) {
        (Some(width), ..) if width > 0 => (Some(width), 0),
        (_, Some(percent), _) => (None, percent.clamp(0, 10000)),
        (.., Some((px, 0))) => (Some((px / 100).max(0)), 0),
        _ => (None, 0),
    }
}

/// Divide a length by weight without losing a pixel.
fn shares(total: i32, weights: &[i64]) -> Vec<i32> {
    let sum: i64 = weights.iter().sum::<i64>().max(1);
    let (mut passed, mut given) = (0, 0);
    weights.iter().map(|weight| {
        passed += weight;
        let until = (total as i128 * passed as i128 / sum as i128) as i64;
        let share = until - given;
        given = until;
        share as i32
    }).collect()
}

/// https://www.w3.org/TR/css-tables-3/#width-distribution-algorithm
fn distribute(columns: &[Column], width: i32) -> Vec<i32> {
    let by_percent = |column: &Column| percent_of(width, column.percent).max(column.min);
    let guesses: [Vec<i32>; 4] = [
        columns.iter().map(|column| column.min).collect(),
        columns.iter().map(|column| if column.percent > 0 { by_percent(column) } else { column.min }).collect(),
        columns.iter().map(|column| match column {
            column if column.percent > 0 => by_percent(column),
            column if column.constrained => column.max,
            column => column.min,
        }).collect(),
        columns.iter().map(|column| if column.percent > 0 { by_percent(column) } else { column.max }).collect(),
    ];
    let sum = |sizes: &[i32]| sizes.iter().map(|&size| size as i64).sum::<i64>();
    if width as i64 <= sum(&guesses[0]) {
        return guesses.into_iter().next().unwrap();
    }
    for pair in guesses.windows(2) {
        if width as i64 <= sum(&pair[1]) {
            let growth: Vec<i64> = pair[0].iter().zip(&pair[1]).map(|(a, b)| (b - a) as i64).collect();
            let missing = (width as i64 - sum(&pair[0])) as i32;
            return pair[0].iter().zip(shares(missing, &growth)).map(|(size, share)| size + share).collect();
        }
    }
    let excess = (width as i64 - sum(&guesses[3])) as i32;
    let weigh = |choose: &dyn Fn(&Column) -> i32| columns.iter().map(|column| choose(column) as i64).collect::<Vec<_>>();
    let weights = [
        weigh(&|column| if column.constrained || column.percent > 0 { 0 } else { column.max }),
        weigh(&|column| (!column.constrained && column.percent == 0) as i32),
        weigh(&|column| if column.percent > 0 { 0 } else { column.max }),
        weigh(&|column| column.percent),
        weigh(&|_| 1),
    ].into_iter().find(|weights| weights.iter().any(|&weight| weight > 0)).unwrap_or_default();
    guesses[3].iter().zip(shares(excess, &weights)).map(|(size, share)| size + share).collect()
}

/// Column widths of `table-layout: fixed`.
fn distribute_fixed(columns: &[Column], width: i32) -> Vec<i32> {
    let open = |column: &Column| !column.constrained && column.percent == 0;
    let mut sizes: Vec<i32> = columns.iter()
        .map(|column| if column.percent > 0 { percent_of(width, column.percent) } else { column.max }).collect();
    let excess = width - sizes.iter().sum::<i32>();
    if excess > 0 {
        let weights: Vec<i64> = if columns.iter().any(open) {
            columns.iter().map(|column| open(column) as i64).collect()
        } else if sizes.iter().any(|&size| size > 0) {
            sizes.iter().map(|&size| size as i64).collect()
        } else {
            vec![1; sizes.len()]
        };
        for (size, share) in sizes.iter_mut().zip(shares(excess, &weights)) {
            *size += share;
        }
    }
    sizes
}

/// The width at which percentages leave every column its content.
fn preferred(columns: &[Column]) -> i32 {
    let mut width: i64 = columns.iter().map(|column| column.max as i64).sum();
    let (mut rest, mut used) = (0i64, 0i64);
    for column in columns {
        if column.percent > 0 {
            used += column.percent as i64;
            width = width.max(column.max as i64 * 10000 / column.percent as i64);
        } else {
            rest += column.max as i64;
        }
    }
    if rest > 0 && used > 0 {
        width = width.max(if used >= 10000 { i32::MAX as i64 / 4 } else { rest * 10000 / (10000 - used) });
    }
    width.min(i32::MAX as i64 / 4) as i32
}

/// What a table needs around its columns.
struct Frame {
    padding: Edges,
    borders: [i32; 4],
    spacing: (i32, i32),
}

impl Frame {
    fn new(style: &ComputedStyle, available_width: i32, anonymous: bool) -> Self {
        let spacing = if style.border_collapse { (0, 0) } else { (style.border_spacing_x, style.border_spacing_y) };
        let (padding, borders) = if anonymous || style.border_collapse {
            (Edges::default(), [0; 4])
        } else {
            (super::block::resolve_box_padding(style, available_width), sides(style).map(|side| side.width))
        };
        Self { padding, borders, spacing }
    }

    /// Everything but the columns themselves.
    fn width(&self, columns: usize) -> i32 {
        let gaps = if columns == 0 { 0 } else { self.spacing.0 * (columns as i32 + 1) };
        self.padding.left + self.padding.right + self.borders[1] + self.borders[3] + gaps
    }
}

/// The outer min-content or max-content width of a table.
pub(super) fn intrinsic_width(
    dom: &Dom,
    styles: &[ComputedStyle],
    pseudo: &PseudoStyles,
    node: NodeId,
    images: &ImageCache,
    viewport_w: i32,
    least: bool,
) -> i32 {
    let context = Context { dom, styles, pseudo, images, viewport_w, node };
    let style = &styles[node];
    let grid = context.grid(pseudo.children(dom, node), style.border_collapse, false);
    let frame = Frame::new(style, 0, false);
    let fixed = style.table_layout_fixed && style.width.is_some();
    let columns = context.columns(&grid, frame.spacing.0, fixed);
    let edges = frame.width(columns.len());
    let min = columns.iter().map(|column| column.min).sum::<i32>() + edges;
    let caption = grid.caption.map_or(0, |id| super::measure_min_content(dom, styles, pseudo, id, images, viewport_w));
    match specified(style).0 {
        Some(width) if style.box_sizing == BoxSizing::BorderBox => width.max(min),
        Some(width) => (width + edges).max(min),
        None if least => min,
        None => preferred(&columns).saturating_add(edges).max(min),
    }.max(style.min_width).max(caption)
}

/// Lay out a table element.
pub(super) fn layout_table(
    dom: &Dom,
    styles: &[ComputedStyle],
    pseudo: &PseudoStyles,
    node: NodeId,
    space: Space,
    images: &ImageCache,
    viewport_w: i32,
) -> LayoutBox {
    let context = Context { dom, styles, pseudo, images, viewport_w, node };
    context.layout(pseudo.children(dom, node), space, false)
}

/// Lay out rows or cells without a table around them.
pub(super) fn layout_anonymous_table(
    dom: &Dom,
    styles: &[ComputedStyle],
    pseudo: &PseudoStyles,
    parent: NodeId,
    nodes: &[NodeId],
    space: Space,
    images: &ImageCache,
    viewport_w: i32,
) -> LayoutBox {
    let context = Context { dom, styles, pseudo, images, viewport_w, node: parent };
    context.layout(nodes, space, true)
}

impl Context<'_> {
    fn layout(&self, nodes: &[NodeId], space: Space, anonymous: bool) -> LayoutBox {
        let Self { dom, styles, pseudo, images, viewport_w, node } = *self;
        let style = &styles[node];
        let available = space.available_width;
        let grid = self.grid(nodes, style.border_collapse, anonymous);
        let frame = Frame::new(style, available, anonymous);
        let (spacing_x, spacing_y) = frame.spacing;
        let mut bx = if anonymous {
            let mut bx = LayoutBox::new(None, BoxType::Block);
            bx.color = style.color;
            bx
        } else {
            let mut bx = styled_box(dom, node, style, None);
            let (top, right, bottom, left) = resolve_margins(style, available);
            bx.margin = edges_from(top, right, bottom, left);
            if style.border_collapse {
                clear_borders(&mut bx);
            }
            bx
        };
        bx.padding = frame.padding;

        // ---- Widths ----
        let edges = frame.width(grid.columns);
        let border_box = style.box_sizing == BoxSizing::BorderBox;
        let outer = |width: i32| if border_box { width } else {
            width + frame.padding.left + frame.padding.right + frame.borders[1] + frame.borders[3]
        };
        let resolve = |raw: i32, calc: Option<(i32, i32)>| match calc {
            Some((px, percent)) => px / 100 + percent_of(available, percent),
            None if raw < 0 => percent_of(available, -raw),
            None => raw,
        };
        let width = space.forced_width.or_else(|| {
            if anonymous {
                return None;
            }
            style.width.filter(|&width| width > 0)
                .or(style.width_pct.map(|percent| percent_of(available, percent)))
                .or(style.mixed.width_calc.map(|calc| resolve(0, Some(calc))))
                .map(outer)
        });
        let fixed = !anonymous && style.table_layout_fixed && width.is_some();
        let columns = self.columns(&grid, spacing_x, fixed);
        let least = columns.iter().map(|column| column.min).sum::<i32>().saturating_add(edges);
        let mut used = width.unwrap_or_else(|| {
            let room = available - bx.margin.left - bx.margin.right;
            preferred(&columns).saturating_add(edges).min(room)
        });
        if !anonymous && space.forced_width.is_none() {
            if style.max_width.is_some() || style.mixed.max_width_calc.is_some() {
                used = used.min(outer(resolve(style.max_width.unwrap_or(0), style.mixed.max_width_calc)));
            }
            used = used.max(outer(resolve(style.min_width, style.mixed.min_width_calc)));
        }
        if !fixed {
            used = used.max(least);
        }
        if let Some(caption) = grid.caption {
            used = used.max(super::measure_min_content(dom, styles, pseudo, caption, images, viewport_w));
        }
        let assignable = (used - edges).max(0);
        let widths = if fixed { distribute_fixed(&columns, assignable) } else { distribute(&columns, assignable) };
        used = used.max(widths.iter().sum::<i32>() + edges);
        bx.width = used;

        // ---- Cells ----
        let mut starts = Vec::with_capacity(widths.len());
        let mut x = 0;
        for width in &widths {
            starts.push(x);
            x += width + spacing_x;
        }
        let content_width = (x - spacing_x).max(0);
        let cell_width = |cell: &Cell| {
            let last = cell.col + cell.colspan - 1;
            starts[last] + widths[last] - starts[cell.col]
        };
        let mut boxes: Vec<LayoutBox> = grid.cells.iter().map(|cell| self.cell_box(cell, cell_width(cell), None)).collect();

        // ---- Heights ----
        let collapsed = |row: &Row| [row.node, row.group].iter().flatten()
            .any(|&id| styles[id].visibility == Visibility::Collapse);
        let aligns: Vec<VerticalAlign> = grid.cells.iter().map(|cell| self.alignment(cell, &grid.rows[cell.row])).collect();
        let baselines: Vec<i32> = boxes.iter()
            .map(|bx| super::inline::first_baseline(bx).unwrap_or(bx.height).clamp(0, bx.height.max(0))).collect();
        let on_baseline = |index: usize| !matches!(
            aligns[index], VerticalAlign::Top | VerticalAlign::Middle | VerticalAlign::Bottom
        );
        let mut heights: Vec<i32> = grid.rows.iter()
            .map(|row| row.node.and_then(|id| styles[id].height).unwrap_or(0).max(0)).collect();
        let mut row_baselines = vec![0; grid.rows.len()];
        for (index, cell) in grid.cells.iter().enumerate().filter(|(index, _)| on_baseline(*index)) {
            row_baselines[cell.row] = row_baselines[cell.row].max(baselines[index]);
        }
        for (index, cell) in grid.cells.iter().enumerate().filter(|(_, cell)| cell.rowspan == 1) {
            let shift = if on_baseline(index) { row_baselines[cell.row] - baselines[index] } else { 0 };
            heights[cell.row] = heights[cell.row].max(boxes[index].height + shift);
        }
        let mut tall: Vec<usize> = (0..grid.cells.len()).filter(|&index| grid.cells[index].rowspan > 1).collect();
        tall.sort_by_key(|&index| grid.cells[index].rowspan);
        for index in tall {
            let cell = &grid.cells[index];
            let rows = cell.row..cell.row + cell.rowspan;
            let have = heights[rows.clone()].iter().sum::<i32>() + spacing_y * (cell.rowspan as i32 - 1);
            grow_rows(&mut heights[rows], boxes[index].height - have, |_| true);
        }
        for (height, row) in heights.iter_mut().zip(&grid.rows) {
            if collapsed(row) {
                *height = 0;
            }
        }
        let gaps = if grid.rows.is_empty() { 0 } else { spacing_y * (grid.rows.len() as i32 + 1) };
        let around = frame.padding.top + frame.padding.bottom + frame.borders[0] + frame.borders[2];
        let wanted = space.forced_height.or_else(|| {
            let calc = |calc| super::block::resolve_definite_block_calc(calc, space.parent_height);
            let height = style.height
                .or(style.height_pct.and_then(|percent| calc((0, percent))))
                .or(style.mixed.height_calc.and_then(calc))
                .unwrap_or(0).max(style.min_height).max(0);
            (!anonymous && height > 0).then(|| if border_box { height } else { height + around })
        });
        if let Some(wanted) = wanted {
            let missing = wanted - around - gaps - heights.iter().sum::<i32>();
            // Rows with a height of their own only grow if all have one.
            let auto = |row: &Row| !collapsed(row) && row.node.is_none_or(|id| styles[id].height.is_none());
            let any = grid.rows.iter().any(auto);
            grow_rows(&mut heights, missing, |at| if any { auto(&grid.rows[at]) } else { !collapsed(&grid.rows[at]) });
        }

        // ---- Placement ----
        let left = frame.borders[3] + frame.padding.left + if grid.columns > 0 { spacing_x } else { 0 };
        let mut tops = Vec::with_capacity(heights.len());
        let mut y = frame.borders[0] + frame.padding.top + if heights.is_empty() { 0 } else { spacing_y };
        for (height, row) in heights.iter().zip(&grid.rows) {
            tops.push(y);
            y += if collapsed(row) { 0 } else { height + spacing_y };
        }
        for (index, cell) in grid.cells.iter().enumerate() {
            let last = cell.row + cell.rowspan - 1;
            let height = (tops[last] + heights[last] - tops[cell.row]).max(0);
            let made = &mut boxes[index];
            let relative = cell.node.is_some_and(|id| pseudo.children(dom, id).iter()
                .any(|&child| styles[child].height_pct.is_some() || styles[child].mixed.height_calc.is_some()));
            if relative && height != made.height {
                // Percentages refer to the final height of the cell.
                *made = self.cell_box(cell, cell_width(cell), Some(height));
            } else {
                let content = content_height(made, styles, 0);
                let shift = match aligns[index] {
                    VerticalAlign::Top => 0,
                    VerticalAlign::Middle => (height - content).max(0) / 2,
                    VerticalAlign::Bottom => (height - content).max(0),
                    _ => row_baselines[cell.row] - baselines[index],
                };
                if shift > 0 {
                    for child in &mut made.children {
                        child.y += shift;
                    }
                }
                made.height = height;
            }
            made.x += starts[cell.col];
        }

        let mut by_row: Vec<Vec<LayoutBox>> = Vec::new();
        by_row.resize_with(grid.rows.len(), Vec::new);
        for (cell, made) in grid.cells.iter().zip(boxes) {
            by_row[cell.row].push(made);
        }
        let mut row = 0;
        while row < grid.rows.len() {
            let group = grid.rows[row].group;
            let end = (row..grid.rows.len()).find(|&at| grid.rows[at].group != group).unwrap_or(grid.rows.len());
            let mut parts = Vec::new();
            let top = if group.is_some() { tops[row] } else { 0 };
            let inset = if group.is_some() { 0 } else { left };
            for at in row..end {
                if collapsed(&grid.rows[at]) {
                    continue;
                }
                let cells = core::mem::take(&mut by_row[at]);
                parts.push(self.part_box(grid.rows[at].node, inset, tops[at] - top, content_width, heights[at], cells));
            }
            // A cell that spans rows lies above the backgrounds of all of them.
            if grid.cells.iter().any(|cell| cell.rowspan > 1 && (row..end).contains(&cell.row)) {
                parts.reverse();
            }
            if let Some(group) = group {
                let bottom = tops[end - 1] + heights[end - 1];
                bx.children.push(self.part_box(Some(group), left, top, content_width, bottom - top, parts));
            } else {
                bx.children.extend(parts);
            }
            row = end;
        }
        bx.height = (y + frame.padding.bottom + frame.borders[2]).max(wanted.unwrap_or(0));

        // The first row gives a table its baseline. Without cells on a
        // baseline that is the lowest end of their content (CSS 2, 17.5.3).
        if let (Some(top), Some(height)) = (tops.first(), heights.first()) {
            let first = |(index, cell): &(usize, &Cell)| cell.row == 0 && on_baseline(*index);
            bx.baseline = top + if grid.cells.iter().enumerate().any(|cell| first(&cell)) {
                row_baselines[0]
            } else {
                let below = |cell: &Cell| cell.node.map_or(0, |id| styles[id].padding_bottom) + cell.borders[2].width;
                height - grid.cells.iter().filter(|cell| cell.row == 0).map(below).min().unwrap_or(0)
            };
        }

        if !anonymous {
            let rows = bx.children.len();
            super::block::append_out_of_flow_children(dom, styles, pseudo, node, used, &mut bx, images, viewport_w);
            // Without a place of its own, a child stands below the rows before it.
            let children = pseudo.children(dom, node);
            let last_row = children.iter().rposition(|&id| is_internal(&styles[id]));
            let end = bx.height - bx.padding.bottom - bx.border_bottom_width;
            for child in &mut bx.children[rows..] {
                let place = child.node_id.and_then(|id| children.iter().position(|&own| own == id));
                if last_row.is_some() && place > last_row {
                    child.static_position_y = Some(end);
                }
            }
        }

        // ---- Caption and position ----
        if let Some(id) = grid.caption {
            let mut caption = build_block(dom, styles, pseudo, id, used, images, viewport_w, 0);
            caption.x += caption.margin.left;
            let below = styles[id].caption_below;
            caption.y += caption.margin.top + if below { bx.height } else { 0 };
            let height = caption.height + caption.margin.top + caption.margin.bottom;
            let mut wrapper = LayoutBox::new(None, BoxType::Block);
            wrapper.width = used;
            wrapper.height = height + bx.height;
            wrapper.color = style.color;
            wrapper.margin = core::mem::take(&mut bx.margin);
            bx.y = if below { 0 } else { height };
            wrapper.baseline = bx.y + bx.baseline;
            wrapper.children.push(caption);
            wrapper.children.push(bx);
            bx = wrapper;
        }
        if !anonymous {
            let free = available - bx.width - bx.margin.left - bx.margin.right;
            match (style.margin_left_auto, style.margin_right_auto) {
                (true, true) if free > 0 => {
                    bx.margin.left = free / 2;
                    bx.margin.right = free - free / 2;
                }
                (true, false) if free > 0 => bx.margin.left = free,
                _ => {}
            }
            finish_position(&mut bx, style, available, space.parent_height);
        }
        bx
    }

    fn cell_box(&self, cell: &Cell, width: i32, height: Option<i32>) -> LayoutBox {
        let Self { dom, styles, pseudo, images, viewport_w, node } = *self;
        let mut bx = if let Some(id) = cell.node {
            build_block_internal(
                dom, styles, pseudo, id, width, images, viewport_w, 0, 0, None, Some(width), height, None,
                Some(cell.borders),
            )
        } else {
            let mut bx = LayoutBox::new(None, BoxType::Block);
            bx.color = styles[node].color;
            bx.width = width;
            bx.height = layout_children(
                dom, styles, pseudo, &cell.content, width, &mut bx, node, images, viewport_w, 0, 0, 0, None,
            );
            bx
        };
        bx.margin = Edges::default();
        bx
    }

    /// `vertical-align` of a cell, which HTML cells take from their row.
    fn alignment(&self, cell: &Cell, row: &Row) -> VerticalAlign {
        for id in [cell.node, row.node, row.group].into_iter().flatten() {
            let align = self.styles[id].vertical_align;
            if align != VerticalAlign::FromRow {
                return align;
            }
        }
        if cell.node.is_some() { VerticalAlign::Middle } else { VerticalAlign::Baseline }
    }

    /// The box of a row or a row group. Its borders belong to the cells.
    fn part_box(&self, id: Option<NodeId>, x: i32, y: i32, width: i32, height: i32, children: Vec<LayoutBox>) -> LayoutBox {
        let mut bx = match id {
            Some(id) => styled_box(self.dom, id, &self.styles[id], None),
            None => LayoutBox::new(None, BoxType::Block),
        };
        clear_borders(&mut bx);
        bx.is_table_row = true;
        if let Some(id) = id {
            super::block::set_sticky(&mut bx, &self.styles[id]);
        }
        (bx.width, bx.height) = (width, height);
        for child in children {
            bx.children.push(child);
        }
        if let Some(id) = id {
            super::block::append_out_of_flow_children(
                self.dom, self.styles, self.pseudo, id, width, &mut bx, self.images, self.viewport_w,
            );
            finish_position(&mut bx, &self.styles[id], width, 0);
        }
        bx.x += x;
        bx.y += y;
        bx
    }
}

fn clear_borders(bx: &mut LayoutBox) {
    bx.border_width = 0;
    (bx.border_top_width, bx.border_right_width) = (0, 0);
    (bx.border_bottom_width, bx.border_left_width) = (0, 0);
}

/// The height a cell needs for its content alone. Relative positions and
/// transforms move content without changing the space it takes.
fn content_height(bx: &LayoutBox, styles: &[ComputedStyle], row_height: i32) -> i32 {
    let moved = |child: &LayoutBox| {
        let Some(style) = child.node_id.and_then(|id| styles.get(id)) else { return 0 };
        let shift = child.shift.map_or(0, |shift| shift[1]);
        if style.position != Position::Relative {
            return shift;
        }
        let mut probe = LayoutBox::new(None, BoxType::Block);
        super::block::apply_relative_offset(&mut probe, style, bx.width, row_height);
        shift + probe.y
    };
    bx.children.iter().filter(|child| !child.is_out_of_flow)
        .map(|child| child.y - moved(child) + child.height + child.margin.bottom).max()
        .map_or(bx.height, |bottom| (bottom + bx.padding.bottom + bx.border_bottom_width).min(bx.height))
}

/// Give rows more height in proportion to what they have.
fn grow_rows(heights: &mut [i32], missing: i32, open: impl Fn(usize) -> bool) {
    if missing <= 0 || heights.is_empty() {
        return;
    }
    let mut weights: Vec<i64> = heights.iter().enumerate()
        .map(|(at, &height)| if open(at) { height as i64 } else { 0 }).collect();
    if weights.iter().all(|&weight| weight == 0) {
        weights = (0..heights.len()).map(|at| open(at) as i64).collect();
    }
    if weights.iter().all(|&weight| weight == 0) {
        return;
    }
    for (height, share) in heights.iter_mut().zip(shares(missing, &weights)) {
        *height += share;
    }
}
