//! CSS Grid layout, https://www.w3.org/TR/css-grid-2/
//!
//! Placement of the items, sizes of the columns, layout of the items at their
//! width, sizes of the rows, alignment. Track sizes come from `tracks`.
//!
//! Not implemented: baselines only align within one row.

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use crate::dom::{Dom, NodeId, NodeType, Tag};
use crate::style::{
    AlignContent, AlignItems, ComputedStyle, Display, GridArea, GridLine, JustifyContent, OverflowVal, Position,
    PseudoStyles, TrackBreadth, TrackList, TrackSize,
};
use crate::ImageCache;

use super::block::{build_block, build_block_with_forced_outer_height, build_generated_item, generated_outer_width};
use super::tracks::{length, size_tracks, total, Contribution, Space, Span};
use super::LayoutBox;

/// Lines beyond this number are clamped, as the specification allows.
const MAX_LINE: i32 = 10_000;

/// Room for the content of a grid container.
#[derive(Default)]
pub(super) struct GridSpace<'a> {
    pub width: i32,
    /// None if the height depends on the content.
    pub height: Option<i32>,
    pub min_height: i32,
    pub max_height: Option<i32>,
    /// Tracks of the parent grid for a subgrid.
    pub columns: Option<Tracks<'a>>,
    pub rows: Option<Tracks<'a>>,
}

/// The tracks of a grid that a subgrid spans.
#[derive(Clone, Copy)]
pub(super) struct Tracks<'a> {
    sizes: &'a [i32],
    gap: i32,
    /// Names of the lines around the tracks, one more than there are tracks.
    lines: &'a [Vec<String>],
}

enum Source {
    Element(NodeId),
    /// Consecutive text forms one anonymous item.
    Text(Vec<NodeId>),
    Before,
    After,
}

/// Lines of an item along one axis, counted from zero.
#[derive(Clone, Copy, Default)]
struct Place {
    start: Option<i32>,
    span: usize,
}

struct Item<'a> {
    source: Source,
    style: &'a ComputedStyle,
    column: Place,
    row: Place,
    columns: Span,
    rows: Span,
    minimum: Option<i32>,
    maximum: Option<i32>,
    layout: Option<LayoutBox>,
}

struct Context<'a> {
    dom: &'a Dom,
    styles: &'a [ComputedStyle],
    pseudo: &'a PseudoStyles,
    images: &'a ImageCache,
    viewport_w: i32,
}

/// The explicit tracks and line names of one axis.
struct Axis {
    tracks: Vec<TrackSize>,
    lines: Vec<Vec<String>>,
    /// Tracks of `repeat(auto-fit)`, which vanish while they are empty.
    fitted: core::ops::Range<usize>,
    auto: Vec<TrackSize>,
    gap: i32,
    /// Items cannot leave the tracks of a subgrid.
    limited: bool,
}

const AUTO_TRACK: TrackSize = TrackSize { min: TrackBreadth::Auto, max: TrackBreadth::Auto, fit: None };

impl Axis {
    fn new(
        list: Option<&TrackList>,
        auto: &[TrackSize],
        gap: i32,
        inherited: Option<Tracks>,
        size: Option<i32>,
        area_tracks: usize,
    ) -> Self {
        let auto = if auto.is_empty() { vec![AUTO_TRACK] } else { auto.to_vec() };
        let mut axis = Self { tracks: Vec::new(), lines: vec![Vec::new()], fitted: 0..0, auto, gap, limited: false };
        if let Some(list) = list {
            if let (true, Some(outer)) = (list.subgrid, inherited) {
                axis.tracks = outer.sizes.iter().map(|&px| fixed_track(px)).collect();
                axis.lines = list.lines.clone();
                axis.lines.resize(outer.sizes.len() + 1, Vec::new());
                // The names of the parent grid apply too (section 9).
                for (own, names) in axis.lines.iter_mut().zip(outer.lines) {
                    own.extend_from_slice(names);
                }
                axis.gap = outer.gap;
                axis.limited = true;
                return axis;
            }
            axis.expand(list, size);
        }
        while axis.tracks.len() < area_tracks {
            axis.tracks.push(axis.auto[axis.tracks.len() % axis.auto.len()]);
            axis.lines.push(Vec::new());
        }
        axis
    }

    /// Insert the repetitions of `repeat(auto-fill | auto-fit)`.
    fn expand(&mut self, list: &TrackList, size: Option<i32>) {
        self.tracks = list.tracks.clone();
        self.lines = list.lines.clone();
        let Some(repeat) = &list.repeat else { return };
        let extent = |tracks: &[TrackSize]| {
            tracks.iter().fold(0i32, |sum, track| {
                let px = length(track.max, size).or(length(track.min, size)).unwrap_or(0);
                sum.saturating_add(px.max(length(track.min, size).unwrap_or(0)).max(1)).saturating_add(self.gap)
            })
        };
        let count = size.map_or(1, |size| {
            let left = size.saturating_add(self.gap).saturating_sub(extent(&list.tracks));
            (left / extent(&repeat.tracks).max(1)).clamp(1, 1000)
        }) as usize;
        let mut tracks = Vec::new();
        let mut lines = vec![repeat.before.clone()];
        for _ in 0..count {
            tracks.extend_from_slice(&repeat.tracks);
            if let (Some(last), Some(first)) = (lines.last_mut(), repeat.lines.first()) {
                last.extend_from_slice(first);
            }
            lines.extend_from_slice(repeat.lines.get(1..).unwrap_or(&[]));
        }
        if let Some(last) = lines.last_mut() {
            last.extend_from_slice(&self.lines[repeat.at]);
        }
        if repeat.fit {
            self.fitted = repeat.at..repeat.at + tracks.len();
        }
        self.tracks.splice(repeat.at..repeat.at, tracks);
        self.lines.splice(repeat.at..=repeat.at, lines);
    }

    /// The tracks of an item that is a subgrid. `sizes` are those of all tracks.
    fn part<'a>(&'a self, sizes: &'a [i32], (start, span): Span) -> Tracks<'a> {
        Tracks { sizes: &sizes[start..start + span], gap: self.gap, lines: &self.lines[start..=start + span] }
    }

    fn name_lines(&mut self, areas: &[GridArea], edges: impl Fn(&GridArea) -> (i32, i32)) {
        for area in areas {
            let (start, end) = edges(area);
            for (line, suffix) in [(start, "-start"), (end, "-end")] {
                if let Some(names) = self.lines.get_mut((line - 1).max(0) as usize) {
                    let mut name = area.name.clone();
                    name.push_str(suffix);
                    names.push(name);
                }
            }
        }
    }

    /// Index of the `nth` line with a name, from the end if it is negative.
    fn named(&self, name: &str, nth: i32) -> i32 {
        let mut hits = self.lines.iter().enumerate()
            .filter(|(_, names)| names.iter().any(|other| other == name))
            .map(|(line, _)| line as i32);
        let count = nth.unsigned_abs().max(1) as usize;
        // All implicit lines are assumed to have the name.
        if nth < 0 {
            let known = hits.clone().count();
            hits.rev().nth(count - 1).unwrap_or(-((count - known) as i32))
        } else {
            let known = hits.clone().count();
            hits.nth(count - 1).unwrap_or(self.tracks.len() as i32 + count as i32 - known as i32)
        }
    }

    fn line(&self, line: &GridLine, suffix: &str) -> Option<i32> {
        match line {
            GridLine::Index(0) => None,
            GridLine::Index(n) if *n > 0 => Some((*n).min(MAX_LINE) - 1),
            GridLine::Index(n) => Some(self.tracks.len() as i32 + 1 + (*n).max(-MAX_LINE)),
            GridLine::Named(name) => {
                let mut edge = name.clone();
                edge.push_str(suffix);
                let area = self.lines.iter().position(|names| names.contains(&edge));
                Some(area.map_or_else(|| self.named(name, 1), |line| line as i32))
            }
            GridLine::NamedNth(name, nth) => Some(self.named(name, *nth)),
            GridLine::Auto | GridLine::Span(_) | GridLine::SpanNamed(..) => None,
        }
    }

    /// Section 8.3: the lines of an item from its start and end properties.
    fn place(&self, start: &GridLine, end: &GridLine) -> Place {
        let span_of = |line: &GridLine| match line {
            GridLine::Span(n) => (*n).clamp(1, MAX_LINE),
            _ => 1,
        };
        let search = |line: &GridLine, from: i32, forward: bool| match line {
            GridLine::SpanNamed(name, nth) => {
                let hit = |at: &i32| self.lines.get(*at as usize).is_some_and(|names| names.contains(name));
                let skip = (*nth).max(1) as usize - 1;
                let found = if forward {
                    (from + 1..self.lines.len() as i32).filter(hit).nth(skip)
                } else {
                    (0..from).rev().filter(hit).nth(skip)
                };
                found.map_or(1, |line| (line - from).abs())
            }
            line => span_of(line),
        };
        let (first, last) = match (self.line(start, "-start"), self.line(end, "-end")) {
            (Some(a), Some(b)) if a == b => (a, a + 1),
            (Some(a), Some(b)) => (a.min(b), a.max(b)),
            (Some(a), None) => (a, a + search(end, a, true)),
            (None, Some(b)) => (b - search(start, b, false), b),
            (None, None) => {
                let span = if matches!(start, GridLine::Auto) { span_of(end) } else { span_of(start) };
                return Place { start: None, span: self.fit_span(span) };
            }
        };
        let span = self.fit_span(last - first);
        let first = if self.limited { first.clamp(0, (self.tracks.len() - span) as i32) } else { first };
        Place { start: Some(first), span }
    }

    fn fit_span(&self, span: i32) -> usize {
        let span = span.max(1) as usize;
        if self.limited { span.min(self.tracks.len().max(1)) } else { span }
    }

    /// Add the implicit tracks before and after the explicit ones.
    fn complete(&mut self, before: usize, count: usize) {
        let auto = self.auto.len();
        if before > 0 {
            // The pattern of automatic tracks repeats backwards from line 1.
            let extra: Vec<_> = (0..before).map(|t| self.auto[(auto - (before - t) % auto) % auto]).collect();
            self.tracks.splice(0..0, extra);
            self.lines.splice(0..0, vec![Vec::new(); before]);
            self.fitted = self.fitted.start + before..self.fitted.end + before;
        }
        let explicit = self.tracks.len();
        while self.tracks.len() < count {
            self.tracks.push(self.auto[(self.tracks.len() - explicit) % auto]);
        }
        self.lines.resize(self.tracks.len() + 1, Vec::new());
    }

    /// Remove the empty tracks of `repeat(auto-fit)` along with their gaps.
    fn collapse<'i>(&mut self, spans: impl Iterator<Item = &'i mut Span>) {
        if self.fitted.is_empty() {
            return;
        }
        let spans: Vec<&mut Span> = spans.collect();
        let mut used = vec![false; self.tracks.len()];
        for &&mut (start, span) in &spans {
            used[start..start + span].fill(true);
        }
        let fitted = self.fitted.clone();
        let keep = |track: usize| used[track] || !fitted.contains(&track);
        for (start, _) in spans {
            *start -= (0..*start).filter(|&track| !keep(track)).count();
        }
        // The lines on both sides of a removed track become one.
        for track in (0..self.tracks.len()).rev().filter(|&track| !keep(track)) {
            let names = self.lines.remove(track + 1);
            self.lines[track].extend(names);
        }
        let mut track = 0;
        self.tracks.retain(|_| {
            track += 1;
            keep(track - 1)
        });
    }
}

fn fixed_track(px: i32) -> TrackSize {
    let size = TrackBreadth::Length { px: px * 100, pct: 0 };
    TrackSize { min: size, max: size, fit: None }
}

/// Which cells are taken; rows and columns swap for `grid-auto-flow: column`.
#[derive(Default)]
struct Cells(Vec<Vec<bool>>);

impl Cells {
    fn free(&self, major: usize, minor: usize, majors: usize, minors: usize) -> bool {
        self.0.iter().skip(major).take(majors)
            .all(|row| !row.iter().skip(minor).take(minors).any(|&taken| taken))
    }

    fn take(&mut self, major: usize, minor: usize, majors: usize, minors: usize) {
        if self.0.len() < major + majors {
            self.0.resize(major + majors, Vec::new());
        }
        for row in &mut self.0[major..major + majors] {
            if row.len() < minor + minors {
                row.resize(minor + minors, false);
            }
            row[minor..minor + minors].fill(true);
        }
    }
}

/// Section 8.5. Each item is (minor, major) with columns as the minor axis
/// unless the flow is by columns. Returns the positions and how many implicit
/// tracks precede the explicit ones on both axes.
fn place_items(
    items: &[(Place, Place)],
    minor_tracks: usize,
    dense: bool,
    minor_limited: bool,
) -> (Vec<(usize, usize)>, usize, usize) {
    let lead = |start: fn(&(Place, Place)) -> Option<i32>| {
        items.iter().filter_map(start).min().unwrap_or(0).min(0).unsigned_abs() as usize
    };
    let (minor_lead, major_lead) = (lead(|item| item.0.start), lead(|item| item.1.start));
    let at = |place: Place, lead: usize| place.start.map(|start| (start + lead as i32) as usize);
    let mut cells = Cells::default();
    let mut placed: Vec<Option<(usize, usize)>> = vec![None; items.len()];
    for (item, slot) in items.iter().zip(&mut placed) {
        if let (Some(minor), Some(major)) = (at(item.0, minor_lead), at(item.1, major_lead)) {
            cells.take(major, minor, item.1.span, item.0.span);
            *slot = Some((minor, major));
        }
    }
    // Items locked to a row.
    let mut cursors: Vec<(usize, usize)> = Vec::new();
    for (item, slot) in items.iter().zip(&mut placed) {
        if let (None, Some(major)) = (item.0.start, at(item.1, major_lead)) {
            let cursor = match cursors.iter().position(|&(row, _)| row == major) {
                Some(known) => known,
                None => {
                    cursors.push((major, 0));
                    cursors.len() - 1
                }
            };
            let mut minor = if dense { 0 } else { cursors[cursor].1 };
            while !cells.free(major, minor, item.1.span, item.0.span)
                && !(minor_limited && minor + item.0.span >= minor_tracks)
            {
                minor += 1;
            }
            cursors[cursor].1 = minor + item.0.span;
            cells.take(major, minor, item.1.span, item.0.span);
            *slot = Some((minor, major));
        }
    }
    let minors = items.iter().zip(&placed)
        .map(|(item, slot)| slot.map_or_else(|| at(item.0, minor_lead).unwrap_or(0), |slot| slot.0) + item.0.span)
        .max().unwrap_or(1)
        .max(minor_tracks + minor_lead);
    let mut cursor = (0usize, 0usize);
    for (item, slot) in items.iter().zip(&mut placed).filter(|(_, slot)| slot.is_none()) {
        let (mut minor, mut major) = if dense { (0, 0) } else { cursor };
        if let Some(fixed) = at(item.0, minor_lead) {
            if !dense && fixed < minor {
                major += 1;
            }
            minor = fixed;
            while !cells.free(major, minor, item.1.span, item.0.span) {
                major += 1;
            }
        } else {
            while minor + item.0.span > minors || !cells.free(major, minor, item.1.span, item.0.span) {
                minor += 1;
                if minor + item.0.span > minors {
                    minor = 0;
                    major += 1;
                }
            }
        }
        cells.take(major, minor, item.1.span, item.0.span);
        cursor = (minor, major);
        *slot = Some((minor, major));
    }
    (placed.into_iter().map(|slot| slot.unwrap_or((0, 0))).collect(), minor_lead, major_lead)
}

/// The items of a container in the order of their placement.
fn collect_items<'a>(cx: &Context<'a>, container: NodeId, child_ids: &[NodeId]) -> Vec<Item<'a>> {
    let mut items = Vec::new();
    let mut add = |source, style: &'a ComputedStyle| {
        items.push(Item {
            source,
            style,
            column: Place::default(),
            row: Place::default(),
            columns: (0, 1),
            rows: (0, 1),
            minimum: None,
            maximum: None,
            layout: None,
        });
    };
    let generated = |list: &'a [Option<alloc::sync::Arc<ComputedStyle>>]| {
        list.get(container).and_then(|style| style.as_deref()).filter(|style| {
            style.display != Display::None
                && !matches!(style.position, Position::Absolute | Position::Fixed)
                && (style.generated.content.is_some() || style.generated.content_url.is_some())
        })
    };
    if let Some(style) = generated(&cx.pseudo.before) {
        add(Source::Before, style);
    }
    let mut text: Vec<NodeId> = Vec::new();
    let mut flat = Vec::new();
    for &child in child_ids {
        super::flex::push_flex_item_nodes(cx.dom, cx.styles, child, &mut flat);
    }
    let has_ink = |text: &[NodeId]| {
        text.iter().any(|&id| matches!(&cx.dom.get(id).node_type, NodeType::Text(text) if !text.trim().is_empty()))
    };
    for child in flat {
        match &cx.dom.get(child).node_type {
            NodeType::Comment(_) => continue,
            NodeType::Text(_) => {
                if !super::is_inside_svg(cx.dom, child) {
                    text.push(child);
                }
                continue;
            }
            NodeType::Element { .. } => {}
        }
        if has_ink(&text) {
            add(Source::Text(core::mem::take(&mut text)), &cx.styles[container]);
        }
        text.clear();
        let hidden_input = cx.dom.tag(child) == Some(Tag::Input)
            && cx.dom.attr(child, "type").is_some_and(|kind| kind.eq_ignore_ascii_case("hidden"));
        if !hidden_input {
            add(Source::Element(child), &cx.styles[child]);
        }
    }
    if has_ink(&text) {
        add(Source::Text(text), &cx.styles[container]);
    }
    if let Some(style) = generated(&cx.pseudo.after) {
        add(Source::After, style);
    }
    items.sort_by_key(|item| if matches!(item.source, Source::Text(_)) { 0 } else { item.style.order });
    items
}

impl<'a> Item<'a> {
    /// Own properties; anonymous items only know their container.
    fn own(&self) -> Option<&'a ComputedStyle> {
        (!matches!(self.source, Source::Text(_))).then_some(self.style)
    }

    fn margins(&self, basis: i32) -> (i32, i32, i32, i32) {
        self.own().map_or((0, 0, 0, 0), |style| {
            let (top, right, bottom, left) = super::resolve_margins(style, basis);
            let keep = |auto: bool, px| if auto { 0 } else { px };
            (
                keep(style.margin_top_auto, top),
                keep(style.margin_right_auto, right),
                keep(style.margin_bottom_auto, bottom),
                keep(style.margin_left_auto, left),
            )
        })
    }

    fn is_replaced(&self, dom: &Dom) -> bool {
        matches!(self.source, Source::Element(id)
            if matches!(dom.tag(id), Some(Tag::Img | Tag::Svg | Tag::Video | Tag::Canvas | Tag::Iframe)))
    }

    /// Width of the margin box for track sizing.
    fn contribution(&mut self, cx: &Context, kind: Contribution, basis: i32) -> i32 {
        let known = if kind == Contribution::MaxContent { self.maximum } else { self.minimum };
        let width = match known {
            Some(width) => width,
            None => {
                let least = kind != Contribution::MaxContent;
                let width = match &self.source {
                    Source::Element(id) if least =>
                        super::measure_min_content(cx.dom, cx.styles, cx.pseudo, *id, cx.images, cx.viewport_w),
                    Source::Element(id) =>
                        super::flex::measure_max_content(cx.dom, cx.styles, cx.pseudo, *id, cx.images, cx.viewport_w),
                    Source::Text(run) if least => run.iter()
                        .map(|&id| super::measure_min_content(cx.dom, cx.styles, cx.pseudo, id, cx.images, cx.viewport_w))
                        .max().unwrap_or(0),
                    Source::Text(run) =>
                        super::flex::text_max_content(cx.dom, cx.styles, cx.pseudo, run, cx.images, cx.viewport_w),
                    Source::Before | Source::After =>
                        generated_outer_width(self.style, basis.max(0), cx.images, cx.viewport_w),
                };
                if least { self.minimum = Some(width) } else { self.maximum = Some(width) }
                width
            }
        };
        let (_, right, _, left) = self.margins(basis);
        let mut width = width;
        let scrolls = || self.own().is_some_and(|style| style.scrolls());
        if matches!(kind, Contribution::Minimum | Contribution::Fixed) || kind == Contribution::Shown && scrolls() {
            // Sections 6.6 and 12.5: the content only counts for an automatic
            // minimum width, and never for a scroll container. A percentage
            // of the track that is being sized counts as nothing.
            if let Some(style) = self.own() {
                let sized = style.width.is_some_and(|width| width > 0);
                let automatic = kind != Contribution::Fixed && style.min_width_auto && !style.scrolls();
                if !automatic && !sized {
                    let edges = style.padding_left + style.padding_right
                        + style.border_left.width + style.border_right.width;
                    let least = style.mixed.min_width_calc.map_or(style.min_width, |(px, _)| px / 100).max(0);
                    width = if matches!(style.box_sizing, crate::style::BoxSizing::BorderBox) {
                        least.max(edges)
                    } else {
                        least + edges
                    };
                }
            }
        }
        width.saturating_add(left).saturating_add(right)
    }
}

struct Placement {
    columns: Axis,
    rows: Axis,
}

/// Sections 7 and 8: find the tracks and put every item into its cells.
fn arrange(style: &ComputedStyle, space: &GridSpace, width: Option<i32>, items: &mut [Item]) -> Placement {
    let areas = &style.grid.grid_template_areas;
    let extent = |edge: fn(&GridArea) -> i32| areas.iter().map(edge).max().unwrap_or(1).max(1) as usize - 1;
    let mut columns = Axis::new(
        style.grid.grid_template_columns.as_deref(), &style.grid.grid_auto_columns, style.used_column_gap(width.unwrap_or(0)), space.columns, width,
        extent(|area| area.col_end),
    );
    let mut rows = Axis::new(
        style.grid.grid_template_rows.as_deref(), &style.grid.grid_auto_rows, style.used_row_gap(space.height), space.rows,
        space.height.or((space.min_height > 0).then_some(space.min_height)),
        extent(|area| area.row_end),
    );
    columns.name_lines(areas, |area| (area.col_start, area.col_end));
    rows.name_lines(areas, |area| (area.row_start, area.row_end));
    let auto = Place { start: None, span: 1 };
    for item in items.iter_mut() {
        (item.column, item.row) = item.own().map_or((auto, auto), |own| (
            columns.place(&own.grid.grid_column_start, &own.grid.grid_column_end),
            rows.place(&own.grid.grid_row_start, &own.grid.grid_row_end),
        ));
    }
    let by_column = style.grid.grid_auto_flow_column;
    let pairs: Vec<_> = items.iter()
        .map(|item| if by_column { (item.row, item.column) } else { (item.column, item.row) })
        .collect();
    let minor = if by_column { &rows } else { &columns };
    let (places, minor_lead, major_lead) =
        place_items(&pairs, minor.tracks.len(), style.grid.grid_auto_flow_dense, minor.limited);
    for (item, (minor, major)) in items.iter_mut().zip(places) {
        let (column, row) = if by_column { (major, minor) } else { (minor, major) };
        item.columns = (column, item.column.span);
        item.rows = (row, item.row.span);
    }
    let (column_lead, row_lead) = if by_column { (major_lead, minor_lead) } else { (minor_lead, major_lead) };
    columns.complete(column_lead, items.iter().map(|item| item.columns.0 + item.columns.1).max().unwrap_or(0));
    rows.complete(row_lead, items.iter().map(|item| item.rows.0 + item.rows.1).max().unwrap_or(0));
    columns.collapse(items.iter_mut().map(|item| &mut item.columns));
    rows.collapse(items.iter_mut().map(|item| &mut item.rows));
    Placement { columns, rows }
}

fn uses_subgrid(style: &ComputedStyle, list: &Option<alloc::sync::Arc<TrackList>>) -> bool {
    matches!(style.display, Display::Grid | Display::InlineGrid) && list.as_ref().is_some_and(|list| list.subgrid)
}

/// Collect the items of a subgrid with their columns in the parent grid. What
/// surrounds the subgrid adds to the items at its edges (section 9).
fn collect_subgrid_columns<'a>(
    cx: &Context<'a>, id: NodeId, outer: Tracks, first: usize, edges: (i32, i32), basis: i32, out: &mut Vec<(Item<'a>, i32)>,
) {
    let style = &cx.styles[id];
    let (_, right, _, left) = super::resolve_margins(style, basis);
    let edges = (
        edges.0 + left + style.padding_left + style.border_left.width,
        edges.1 + right + style.padding_right + style.border_right.width,
    );
    let mut items = collect_items(cx, id, cx.pseudo.children(cx.dom, id));
    let space = GridSpace { columns: Some(outer), ..GridSpace::default() };
    let columns = arrange(style, &space, None, &mut items).columns;
    for mut item in items {
        let extra = (
            if item.columns.0 == 0 { edges.0 } else { 0 },
            if item.columns.0 + item.columns.1 == outer.sizes.len() { edges.1 } else { 0 },
        );
        let own = item.columns;
        item.columns.0 += first;
        match item.source {
            Source::Element(inner) if uses_subgrid(item.style, &item.style.grid.grid_template_columns) =>
                collect_subgrid_columns(cx, inner, columns.part(outer.sizes, own), item.columns.0, extra, basis, out),
            _ => out.push((item, extra.0 + extra.1)),
        }
    }
}

fn size_columns(
    cx: &Context,
    axis: &Axis,
    space: Space,
    stretch: bool,
    items: &mut [Item],
) -> Vec<i32> {
    let basis = if let Space::Definite(width) = space { width } else { 0 };
    // Items of subgrids take part instead of the subgrids. Their places do not
    // depend on the sizes.
    let unknown = vec![0; axis.tracks.len()];
    let mut inner = Vec::new();
    let mut own = Vec::with_capacity(items.len());
    for (index, item) in items.iter().enumerate() {
        match item.source {
            Source::Element(id) if uses_subgrid(item.style, &item.style.grid.grid_template_columns) =>
                collect_subgrid_columns(cx, id, axis.part(&unknown, item.columns), item.columns.0, (0, 0), basis, &mut inner),
            _ => own.push(index),
        }
    }
    let spans: Vec<Span> = own.iter().map(|&index| items[index].columns)
        .chain(inner.iter().map(|(item, _)| item.columns)).collect();
    // Section 6.6: across several tracks, one of them flexible, there is no
    // automatic minimum width.
    let free: Vec<bool> = spans.iter()
        .map(|&(start, span)| span > 1 && axis.tracks[start..start + span].iter().any(|track| matches!(track.max, TrackBreadth::Fr(_)))).collect();
    size_tracks(&axis.tracks, axis.gap, space, stretch, &spans, &mut |at, kind| match own.get(at) {
        Some(&index) => items[index].contribution(cx, if free[at] && kind == Contribution::Minimum { Contribution::Fixed } else { kind }, basis),
        None => {
            let (item, extra) = &mut inner[at - own.len()];
            item.contribution(cx, kind, basis).saturating_add(*extra)
        }
    })
}

/// Rows that the items need, and how high at least and in full. A subgrid
/// passes on its own rows.
fn row_needs(items: &[Item], width: i32) -> (Vec<Span>, Vec<[i32; 2]>) {
    let (mut spans, mut heights) = (Vec::with_capacity(items.len()), Vec::with_capacity(items.len()));
    for item in items {
        let (top, _, bottom, _) = item.margins(width);
        let bx = item.layout.as_ref();
        let tracks = bx.and_then(|bx| bx.grid_tracks.as_ref()).map(|tracks| &tracks[1])
            .filter(|rows| !rows.is_empty() && rows.len() <= item.rows.1)
            .filter(|_| matches!(item.source, Source::Element(_)) && uses_subgrid(item.style, &item.style.grid.grid_template_rows));
        let (Some(rows), Some(bx)) = (tracks, bx) else {
            spans.push(item.rows);
            let full = bx.map_or(0, |bx| bx.height);
            // Only the edges of a scroll container keep a row open (6.6).
            let least = item.own().zip(bx)
                .filter(|(own, _)| own.scrolls() && own.height.is_none()
                    && own.mixed.height_calc.is_none())
                .map_or(full, |(own, bx)| {
                    let edges = bx.padding.top + bx.padding.bottom + bx.border_top_width + bx.border_bottom_width;
                    let least = own.mixed.min_height_calc.map_or(own.min_height, |(px, _)| px / 100).max(0);
                    let boxed = matches!(own.box_sizing, crate::style::BoxSizing::BorderBox);
                    if boxed { least.max(edges) } else { least + edges }.min(full)
                });
            heights.push([least + top + bottom, full + top + bottom]);
            continue;
        };
        for (row, &height) in rows.iter().enumerate() {
            let above = if row == 0 { top + bx.padding.top + bx.border_top_width } else { 0 };
            let below = if row + 1 == item.rows.1 { bottom + bx.padding.bottom + bx.border_bottom_width } else { 0 };
            spans.push((item.rows.0 + row, 1));
            heights.push([height + above + below; 2]);
        }
    }
    (spans, heights)
}

/// Width of the content of a grid whose own width depends on it.
pub(super) fn intrinsic_width(
    dom: &Dom,
    styles: &[ComputedStyle],
    pseudo: &PseudoStyles,
    container: NodeId,
    images: &ImageCache,
    viewport_w: i32,
    least: bool,
) -> i32 {
    let cx = Context { dom, styles, pseudo, images, viewport_w };
    let mut items = collect_items(&cx, container, pseudo.children(dom, container));
    let placement = arrange(&styles[container], &GridSpace::default(), None, &mut items);
    let space = if least { Space::MinContent } else { Space::MaxContent };
    total(&size_columns(&cx, &placement.columns, space, false, &mut items), placement.columns.gap)
}

/// Lay out `child_ids` as a grid container inside `parent` and return the
/// height of all rows, without the parent's own padding and border.
pub(super) fn layout_grid(
    dom: &Dom,
    styles: &[ComputedStyle],
    pseudo: &PseudoStyles,
    child_ids: &[NodeId],
    space: GridSpace,
    parent: &mut LayoutBox,
    images: &ImageCache,
    viewport_w: i32,
) -> i32 {
    let container = parent.node_id.unwrap_or(0);
    let style = &styles[container];
    let cx = Context { dom, styles, pseudo, images, viewport_w };
    let width = space.width.max(0);
    let mut items = collect_items(&cx, container, child_ids);
    let Placement { columns, rows } = arrange(style, &space, Some(width), &mut items);

    let inherited = |tracks: Option<Tracks>, count: usize| {
        let mut sizes = tracks.map_or(Vec::new(), |tracks| tracks.sizes.to_vec());
        sizes.resize(count, 0);
        sizes
    };
    let widths = if columns.limited {
        inherited(space.columns, columns.tracks.len())
    } else {
        let stretch = style.justify_content == JustifyContent::Stretch;
        size_columns(&cx, &columns, Space::Definite(width), stretch, &mut items)
    };
    let (left, spread) = distribute_grid_content_inline(
        style.justify_content, width - total(&widths, columns.gap), widths.len(),
    );
    let column_gap = columns.gap + spread;

    // Percentage heights resolve against rows that do not depend on content.
    let known_rows: Vec<Option<i32>> = rows.tracks.iter()
        .map(|track| if track.min == track.max { length(track.max, space.height) } else { None })
        .collect();
    let single = rows.tracks.len() == 1 && style.align_content == AlignContent::Stretch;
    for item in &mut items {
        let area = extent(&widths, item.columns, column_gap);
        let (start, span) = item.rows;
        let height = known_rows[start..start + span].iter()
            .try_fold(0, |sum, row| row.map(|px| sum + px))
            .map(|sum| sum + rows.gap * (span as i32 - 1))
            .or(space.height.filter(|_| single));
        item.layout = lay_out_item(&cx, item, style, area, height, None);
        if let (Some(bx), Source::Element(id)) = (&mut item.layout, &item.source) {
            lay_out_subgrid(&cx, *id, bx, Some(columns.part(&widths, item.columns)), None);
        }
    }

    let heights = if rows.limited {
        inherited(space.rows, rows.tracks.len())
    } else {
        let (spans, needs) = row_needs(&items, width);
        let stretch = style.align_content == AlignContent::Stretch;
        let size = |space| size_tracks(&rows.tracks, rows.gap, space, stretch, &spans, &mut |item, kind| {
            needs[item][(kind != Contribution::Minimum) as usize]
        });
        match space.height {
            Some(height) => size(Space::Definite(height)),
            None => {
                let heights = size(Space::Open);
                let used = total(&heights, rows.gap);
                // Flexible rows share what the limits leave (CSS Grid 2, 12.7.1).
                let flexible = || rows.tracks.iter().any(|track| matches!(track.max, TrackBreadth::Fr(_)));
                if used < space.min_height {
                    size(Space::Definite(space.min_height))
                } else if let Some(most) = space.max_height.filter(|&most| used > most.max(space.min_height) && flexible()) {
                    size(Space::Definite(most.max(space.min_height)))
                } else {
                    heights
                }
            }
        }
    };
    let used = total(&heights, rows.gap);
    let height = space.height.unwrap_or(used.max(space.min_height));
    let (top, spread) = distribute_grid_content_block(style.align_content, height - used, heights.len());
    let row_gap = rows.gap + spread;
    let (column_starts, row_starts) = (offsets(&widths, column_gap), offsets(&heights, row_gap));

    for item in &mut items {
        let Some(mut bx) = item.layout.take() else { continue };
        let area = (extent(&widths, item.columns, column_gap), extent(&heights, item.rows, row_gap));
        if let Source::Element(id) = item.source {
            lay_out_subgrid(
                &cx, id, &mut bx,
                Some(columns.part(&widths, item.columns)),
                Some(rows.part(&heights, item.rows)),
            );
        }
        let (margin_top, margin_right, margin_bottom, margin_left) = item.margins(width);
        let own = item.own();
        let align = own.and_then(|own| own.align_self).unwrap_or(style.align_items);
        let justify = own.and_then(|own| own.justify_self).unwrap_or(style.justify_items);
        let room = area.1 - margin_top - margin_bottom;
        let stretches = align == AlignItems::Stretch
            && !item.is_replaced(dom)
            && own.is_none_or(|own| {
                own.height.is_none() && own.height_pct.is_none() && own.mixed.height_calc.is_none()
                    && !own.height_by_content && own.aspect_ratio <= 0 && !own.margin_top_auto && !own.margin_bottom_auto
            });
        let percentage = own.is_some_and(|own| own.height_pct.is_some() || own.mixed.height_calc.is_some());
        if stretches || percentage {
            let target = own.map_or(room, |own| {
                let edges = bx.padding.top + bx.padding.bottom + bx.border_top_width + bx.border_bottom_width;
                let current = if stretches { room } else { bx.height };
                super::constrained_outer_size(own, false, area.1, edges, current)
            });
            let moves = matches!(item.source, Source::Element(id) if super::flex::moves_children(dom, cx.styles, cx.pseudo, id));
            if target != bx.height || moves {
                if moves || depends_on_height(&cx, &item.source) {
                    if let Some(again) = lay_out_item(&cx, item, style, area.0, Some(area.1), Some(target)) {
                        bx = again;
                    }
                }
                bx.height = target;
                if let (Source::Element(id), Some(own)) = (&item.source, own) {
                    super::block::center_stretched_button(dom, *id, own, &mut bx);
                }
            }
        }
        let (auto_top, auto_right, auto_bottom, auto_left) = own.map_or((false, false, false, false), |own| {
            (own.margin_top_auto, own.margin_right_auto, own.margin_bottom_auto, own.margin_left_auto)
        });
        let x = align_in_area(justify, area.0 - bx.width - margin_left - margin_right, auto_left, auto_right);
        let y = align_in_area(align, room - bx.height, auto_top, auto_bottom);
        // Track coordinates start at the content box, those of a box at the
        // outer border edge. The box already has its relative offset.
        bx.margin = super::edges_from(margin_top, margin_right, margin_bottom, margin_left);
        bx.x += parent.border_left_width + parent.padding.left + left
            + column_starts[item.columns.0] + x + margin_left;
        bx.y += parent.border_top_width + parent.padding.top + top
            + row_starts[item.rows.0] + y + margin_top;
        item.layout = Some(bx);
    }
    align_baselines(style, &mut items);
    parent.children.extend(items.into_iter().filter_map(|item| item.layout));
    parent.grid_tracks = Some(alloc::sync::Arc::new([widths, heights]));
    used
}

/// Items with baseline alignment share the lowest baseline of their row.
fn align_baselines(style: &ComputedStyle, items: &mut [Item]) {
    let mut rows: Vec<(usize, i32)> = Vec::new();
    let baseline = |item: &Item| {
        let align = item.own().and_then(|own| own.align_self).unwrap_or(style.align_items);
        let bx = item.layout.as_ref().filter(|_| align == AlignItems::Baseline)?;
        Some(bx.y + super::inline::first_baseline(bx).unwrap_or(bx.height))
    };
    for item in items.iter() {
        if let Some(line) = baseline(item) {
            match rows.iter_mut().find(|(row, _)| *row == item.rows.0) {
                Some((_, lowest)) => *lowest = line.max(*lowest),
                None => rows.push((item.rows.0, line)),
            }
        }
    }
    for item in items {
        let Some(line) = baseline(item) else { continue };
        let lowest = rows.iter().find(|(row, _)| *row == item.rows.0).map_or(line, |row| row.1);
        if let Some(bx) = &mut item.layout {
            bx.y += lowest - line;
        }
    }
}

/// Whether a new height changes more than the box itself.
fn depends_on_height(cx: &Context, source: &Source) -> bool {
    let Source::Element(id) = *source else { return false };
    let flexible = |style: &ComputedStyle| {
        matches!(style.display, Display::Flex | Display::InlineFlex | Display::Grid | Display::InlineGrid)
            || !style.align_content_is_normal
    };
    flexible(&cx.styles[id])
        || cx.pseudo.children(cx.dom, id).iter().any(|&child| {
            let style = &cx.styles[child];
            style.display != Display::None
                && (style.uses_parent_height() || matches!(style.position, Position::Absolute))
        })
}

fn lay_out_item(
    cx: &Context,
    item: &mut Item,
    container: &ComputedStyle,
    area: i32,
    area_height: Option<i32>,
    forced_height: Option<i32>,
) -> Option<LayoutBox> {
    let (_, right, _, left) = item.margins(area);
    let justify = item.own().and_then(|own| own.justify_self).unwrap_or(container.justify_items);
    let auto_margin = item.own().is_some_and(|own| own.margin_left_auto || own.margin_right_auto);
    let auto_width = item.own().is_none_or(|own| {
        own.width.is_none() && own.width_pct.is_none() && own.mixed.width_calc.is_none()
            && !own.width_max_content && !own.width_min_content && !own.width_fit_content
    });
    let width = if auto_width && (auto_margin || justify != AlignItems::Stretch) && !item.is_replaced(cx.dom) {
        let most = item.contribution(cx, Contribution::MaxContent, area);
        let least = item.contribution(cx, Contribution::MinContent, area);
        most.min(area.max(least)).max(left + right + 1)
    } else {
        area
    };
    match &item.source {
        Source::Element(id) => {
            let mut bx = match forced_height {
                Some(height) => build_block_with_forced_outer_height(
                    cx.dom, cx.styles, cx.pseudo, *id, width, cx.images, cx.viewport_w, area_height.unwrap_or(0), height,
                ),
                None => build_block(
                    cx.dom, cx.styles, cx.pseudo, *id, width, cx.images, cx.viewport_w, area_height.unwrap_or(0),
                ),
            };
            bx.margin.left = left;
            bx.margin.right = right;
            Some(bx)
        }
        Source::Text(run) => Some(super::flex::anonymous_text(
            cx.dom, cx.styles, cx.pseudo, run, width.max(1), cx.images, container, cx.viewport_w,
        )),
        Source::Before | Source::After => {
            let outer = if auto_width {
                width - left - right
            } else {
                generated_outer_width(item.style, area, cx.images, cx.viewport_w)
            };
            Some(build_generated_item(
                item.style, outer.max(0), forced_height, area, cx.images, cx.viewport_w,
            ))
        }
    }
}

/// Lay out a subgrid again once the tracks of its parent are known.
fn lay_out_subgrid(
    cx: &Context,
    id: NodeId,
    bx: &mut LayoutBox,
    columns: Option<Tracks>,
    rows: Option<Tracks>,
) {
    let style = &cx.styles[id];
    let uses = |list: &Option<alloc::sync::Arc<TrackList>>| list.as_ref().is_some_and(|list| list.subgrid);
    let by_column = uses(&style.grid.grid_template_columns);
    let by_row = uses(&style.grid.grid_template_rows);
    if !matches!(style.display, Display::Grid | Display::InlineGrid)
        || !(by_column && rows.is_none() || by_row && rows.is_some())
    {
        return;
    }
    let across = bx.padding.left + bx.padding.right + bx.border_left_width + bx.border_right_width;
    let down = bx.padding.top + bx.padding.bottom + bx.border_top_width + bx.border_bottom_width;
    // The edges of the subgrid lie within its first and last track.
    let inset = |tracks: Option<Tracks>, first: i32, last: i32| {
        tracks.map(|tracks| {
            let mut sizes = tracks.sizes.to_vec();
            if let Some(size) = sizes.first_mut() {
                *size = (*size - first).max(0);
            }
            if let Some(size) = sizes.last_mut() {
                *size = (*size - last).max(0);
            }
            sizes
        })
    };
    let column_sizes = inset(
        columns.filter(|_| by_column), bx.padding.left + bx.border_left_width, bx.padding.right + bx.border_right_width,
    );
    let row_sizes = inset(
        rows.filter(|_| by_row), bx.padding.top + bx.border_top_width, bx.padding.bottom + bx.border_bottom_width,
    );
    let children = cx.pseudo.children(cx.dom, id);
    let out_of_flow: Vec<LayoutBox> = bx.children.iter().filter(|child| child.is_out_of_flow).cloned().collect();
    bx.children.clear();
    // Sizes of the border box, as the content box has them.
    let inner = |outer: i32| if style.box_sizing == crate::style::BoxSizing::BorderBox { (outer - down).max(0) } else { outer };
    let height = layout_grid(
        cx.dom, cx.styles, cx.pseudo, children,
        GridSpace {
            width: bx.width - across,
            height: style.height.map(inner),
            min_height: inner(style.mixed.min_height_calc.map_or(style.min_height, |(px, _)| px / 100).max(0)),
            max_height: style.max_height.filter(|&most| most > 0).map(inner),
            columns: columns.zip(column_sizes.as_deref()).map(|(tracks, sizes)| Tracks { sizes, ..tracks }),
            rows: rows.zip(row_sizes.as_deref()).map(|(tracks, sizes)| Tracks { sizes, ..tracks }),
        },
        bx, cx.images, cx.viewport_w,
    );
    bx.children.extend(out_of_flow);
    if style.height.is_none() && style.height_pct.is_none() && style.mixed.height_calc.is_none() && style.aspect_ratio <= 0 {
        bx.height = super::constrained_outer_size(style, false, 0, down, height + down);
    }
}

/// Extent of the spanned tracks.
fn extent(tracks: &[i32], (start, span): Span, gap: i32) -> i32 {
    total(&tracks[start..start + span], gap).max(0)
}

/// Start of each track.
fn offsets(tracks: &[i32], gap: i32) -> Vec<i32> {
    let mut start = 0i32;
    tracks.iter().map(|&size| {
        let this = start;
        start = start.saturating_add(size).saturating_add(gap);
        this
    }).collect()
}

/// Position within an area with `free` space, which is negative if the item
/// overflows. Automatic margins take the free space first.
fn align_in_area(align: AlignItems, free: i32, start_auto: bool, end_auto: bool) -> i32 {
    if (start_auto || end_auto) && free > 0 {
        return if !end_auto { free } else if start_auto { free / 2 } else { 0 };
    }
    match align {
        AlignItems::Center => free.div_euclid(2),
        AlignItems::FlexEnd => free,
        _ => 0, // FlexStart | Stretch | Baseline
    }
}

fn distribute_grid_content_block(
    align: AlignContent,
    free_space: i32,
    track_count: usize,
) -> (i32, i32) {
    let free = free_space.max(0);
    match align {
        AlignContent::FlexEnd => (free_space, 0),
        AlignContent::Center => (free_space.div_euclid(2), 0),
        AlignContent::SpaceBetween if track_count > 1 => {
            (0, free / (track_count.saturating_sub(1) as i32))
        }
        AlignContent::SpaceAround if track_count > 0 => {
            let gap = free / track_count as i32;
            (gap / 2, gap)
        }
        AlignContent::SpaceEvenly if track_count > 0 => {
            let gap = free / (track_count as i32 + 1);
            (gap, gap)
        }
        _ => (0, 0),
    }
}

fn distribute_grid_content_inline(
    justify: JustifyContent,
    free_space: i32,
    track_count: usize,
) -> (i32, i32) {
    let free = free_space.max(0);
    match justify {
        JustifyContent::FlexEnd => (free_space, 0),
        JustifyContent::Center => (free_space.div_euclid(2), 0),
        JustifyContent::SpaceBetween if track_count > 1 => {
            (0, free / (track_count.saturating_sub(1) as i32))
        }
        JustifyContent::SpaceAround if track_count > 0 => {
            let gap = free / track_count as i32;
            (gap / 2, gap)
        }
        JustifyContent::SpaceEvenly if track_count > 0 => {
            let gap = free / (track_count as i32 + 1);
            (gap, gap)
        }
        _ => (0, 0),
    }
}

#[cfg(test)]
mod tests {
    use crate::layout::columns::tests::places;

    #[test]
    fn a_subgrid_centers_within_its_own_height() {
        let mut page = crate::WebView::new_headless(600, 300);
        page.set_html_no_js("<style>body{margin:0}.o,.s{display:grid;grid-template-columns:100px 1fr}\
            .s{grid-column:1/-1;grid-template-columns:subgrid;align-items:center}i{height:20px}</style>\
            <div class=o><p class=s style='margin:0;min-height:40px'><i></i></p><p class=s style='margin:0;height:60px'><i></i></p>\
            <p class=s style='margin:0;min-height:50px;padding:5px;box-sizing:border-box'><i></i></p></div>");
        let dom = page.dom().unwrap();
        let places: Vec<i32> = (0..dom.nodes.len()).filter(|&id| dom.tag(id) == Some(crate::dom::Tag::I))
            .map(|id| page.node_bounds(id).unwrap().1).collect();
        assert_eq!(places, [10, 60, 115]);
    }

    #[test]
    fn a_width_of_zero_keeps_long_lines_out_of_the_tracks() {
        let mut page = crate::WebView::new_headless(600, 300);
        page.set_html_no_js("<style>body{margin:0}.g{display:grid;grid-template-columns:1fr 1fr}.f{display:flex}.l{flex-grow:1;width:0}\
            .t{overflow:hidden;white-space:nowrap}b{display:block;width:900px}</style>\
            <div class=g><section><p class=f><span class=l><b class=t></b></span></p></section><section></section></div>");
        let dom = page.dom().unwrap();
        let widths: Vec<i32> = (0..dom.nodes.len()).filter(|&id| dom.tag(id) == Some(crate::dom::Tag::Section))
            .map(|id| page.node_bounds(id).unwrap().2).collect();
        assert_eq!(widths, [300, 300]);
    }

    #[test]
    fn items_of_a_subgrid_size_the_tracks_of_its_parent() {
        assert_eq!(places("<div style='display:grid;width:600px;grid-template-columns:auto auto 1fr;gap:10px'>\
             <div style='display:grid;grid-template-columns:subgrid;grid-column:1/-1;padding:0 5px'>\
             <div id=a><div style='width:50px'>x</div></div><div id=b><div style='width:80px'>x</div></div><div id=c>x</div></div>\
             <div style='display:grid;grid-template-columns:subgrid;grid-column:1/-1'>\
             <div id=d><div style='width:90px'>x</div></div><div>x</div><div id=e>x</div></div></div>"),
            "5,0,85,20 100,0,80,20 190,0,405,20 0,30,90,20 190,30,410,20");
        let card = |ids: [&str; 3], heights: [i32; 3]| alloc::format!(
            "<div style='display:grid;grid-row:span 3;grid-template-rows:subgrid;border:1px solid'>{}</div>",
            ids.iter().zip(heights).map(|(id, h)| alloc::format!("<div id={id} style='height:{h}px'></div>"))
                .collect::<alloc::vec::Vec<_>>().concat(),
        );
        assert_eq!(places(&alloc::format!(
            "<div id=k style='display:grid;width:600px;grid-template-columns:1fr 1fr;row-gap:8px'>{}{}</div>",
            card(["a", "b", "c"], [50, 20, 20]), card(["d", "e", "f"], [20, 70, 20]),
        )), "0,0,600,158 1,1,298,50 1,59,298,20 1,137,298,20 301,1,298,20 301,59,298,70 301,137,298,20");
    }

    #[test]
    fn a_subgrid_knows_the_line_names_of_its_parent() {
        // As Chrome places them.
        assert_eq!(places("<style>.w{display:grid;grid-template-columns:[full-start] 50px [col-start] repeat(4,60px) [col-end] 50px [full-end];column-gap:10px}\
             .f{display:grid;grid-column:full;grid-template-columns:subgrid}.f div{height:20px}</style>\
             <div class=w><div class=f><div id=a style='grid-column:col'></div><div id=b style='grid-column:col-start/span 2'></div>\
             <div id=c style='grid-column:full'></div></div>\
             <div class=f style='grid-template-columns:subgrid [x] [y]'><div id=d style='grid-column:y'></div></div>\
             <div class=f style='grid-column:col'><div class=f style='grid-column:2/-1'><div id=e style='grid-column:1/col-end'></div></div></div></div>"),
            "60,0,270,20 60,20,130,20 0,40,390,20 60,60,60,20 130,80,200,20");
        // An implicit track in front moves the names along.
        assert_eq!(places("<div style='display:grid;grid-template-columns:[m] 40px [n] 40px;grid-auto-columns:30px'>\
             <div style='grid-column:-4;height:9px'></div><div style='display:grid;grid-column:1/3;grid-template-columns:subgrid'>\
             <div id=a style='grid-column:n;height:9px'></div></div></div>"), "70,0,40,9");
    }

    #[test]
    fn a_row_without_a_share_closes_over_hidden_content() {
        let page = |rows: &str| places(&alloc::format!(
            "<div id=a style='display:grid;grid-template-rows:{rows}'><div id=b style='overflow:hidden'>\
             <div style='height:50px'></div></div></div>"
        ));
        assert_eq!(page("0fr"), "0,0,620,0 0,0,620,0");
        assert_eq!(page("1fr"), "0,0,620,50 0,0,620,50");
        assert_eq!(page("auto"), "0,0,620,50 0,0,620,50");
    }

    #[test]
    fn a_chosen_source_gives_a_picture_its_ratio() {
        let page = |media: &str| places(&alloc::format!(
            "<style>img{{display:block;width:100%;height:auto}}</style><div id=a style='width:300px'><picture>\
             <source srcset=x.png width=200 height=100 {media}><img id=b src=y.png width=100 height=100></picture></div>"
        ));
        assert_eq!(page(""), "0,0,300,150 0,0,300,150");
        assert_eq!(page("media='(max-width:10px)'"), "0,0,300,300 0,0,300,300");
    }

    #[test]
    fn only_keyword_sizes_shrink_in_a_monospace_font() {
        let mut view = crate::WebView::new_headless(600, 400);
        view.set_html("<!DOCTYPE html><code>a</code><pre>b</pre><code style='font-family:Menlo,monospace'>c</code>\
            <p style='font-size:14px'><code>d</code></p><pre style='font-family:monospace,monospace'>e</pre>\
            <pre><code style='font-family:Arial'>f</code></pre><code style='font-size:1rem'>g</code>");
        view.eval_js_for_devtools("[...document.querySelectorAll('code')].map(e=>getComputedStyle(e).fontSize).join(' ')");
        assert_eq!(view.js_console().last().unwrap().trim_start_matches("< "), "13px 16px 14px 16px 16px");
    }
}
