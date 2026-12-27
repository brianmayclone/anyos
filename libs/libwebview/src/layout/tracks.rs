//! Sizes of grid tracks, https://www.w3.org/TR/css-grid-2/#algo-track-sizing

use alloc::vec;
use alloc::vec::Vec;

use crate::style::{TrackBreadth, TrackSize};

/// The space that the container offers along one axis.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Space {
    Definite(i32),
    MinContent,
    MaxContent,
    /// A height that follows from the rows.
    Open,
}

/// The size of an item that a track is asked to accommodate.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Contribution {
    /// The size below which the item may not shrink.
    Minimum,
    /// The same without the content, which then may stick out.
    Fixed,
    /// The narrowest content, or nothing for a scroll container. This is what
    /// other browsers use for automatic tracks of a grid as narrow as its
    /// content; otherwise a row that scrolls would widen the whole page.
    Shown,
    MinContent,
    MaxContent,
}

/// First track and number of tracks of an item.
pub(super) type Span = (usize, usize);

const UNLIMITED: i32 = i32::MAX;

#[derive(Clone, Copy)]
struct Track {
    base: i32,
    limit: i32,
    /// Sizing functions; a percentage of an unknown size counts as `auto`.
    min: TrackBreadth,
    max: TrackBreadth,
    /// Argument of `fit-content()`.
    fit: Option<i32>,
}

impl Track {
    fn flex(&self) -> i32 {
        if let TrackBreadth::Fr(factor) = self.max { factor.max(0) } else { 0 }
    }

    fn is_flexible(&self) -> bool {
        matches!(self.max, TrackBreadth::Fr(_))
    }

    fn fixed_min(&self) -> bool {
        matches!(self.min, TrackBreadth::Length { .. })
    }

    fn fixed_max(&self) -> bool {
        matches!(self.max, TrackBreadth::Length { .. })
    }
}

pub(super) fn length(breadth: TrackBreadth, basis: Option<i32>) -> Option<i32> {
    match breadth {
        TrackBreadth::Length { px, pct } if pct == 0 || basis.is_some() => {
            let basis = basis.unwrap_or(0);
            if crate::css::deferred::is_expression(pct) {
                return Some(crate::css::deferred::percent_of(basis, pct));
            }
            let part = i64::from(pct) * i64::from(basis) / 100;
            Some(((i64::from(px) + part + 50).div_euclid(100)) as i32)
        }
        _ => None,
    }
}

pub(super) fn total(tracks: &[i32], gap: i32) -> i32 {
    tracks.iter().fold(0i32, |sum, &track| sum.saturating_add(track))
        .saturating_add(gap * tracks.len().saturating_sub(1) as i32)
}

/// Share `amount` between tracks in proportion to their weights without
/// losing a pixel to rounding.
fn share(amount: i32, weights: &[(usize, i32)], mut give: impl FnMut(usize, i32)) {
    let mut weight_left: i64 = weights.iter().map(|&(_, weight)| i64::from(weight)).sum();
    let mut left = i64::from(amount);
    for &(track, weight) in weights {
        if weight_left <= 0 {
            break;
        }
        let part = (left * i64::from(weight) + weight_left / 2) / weight_left;
        give(track, part as i32);
        left -= part;
        weight_left -= i64::from(weight);
    }
}

/// Grow tracks equally, each at most up to its limit. Returns the rest.
fn grow(tracks: &mut [Track], members: &[usize], mut amount: i32) -> i32 {
    let mut open: Vec<usize> = members.iter().copied().filter(|&t| tracks[t].base < tracks[t].limit).collect();
    // The smallest room first, so that every later share only grows.
    open.sort_by_key(|&t| tracks[t].limit.saturating_sub(tracks[t].base));
    let mut count = open.len() as i32;
    for t in open {
        if amount <= 0 {
            break;
        }
        let part = (amount / count).min(tracks[t].limit.saturating_sub(tracks[t].base));
        tracks[t].base += part;
        amount -= part;
        count -= 1;
    }
    amount
}

struct Sizing<'a> {
    tracks: Vec<Track>,
    gap: i32,
    space: Space,
    items: &'a [Span],
}

impl Sizing<'_> {
    /// Raise the base sizes of `affected` tracks until each item fits.
    fn raise_bases(
        &mut self,
        group: &[usize],
        affected: impl Fn(&Track) -> bool,
        measure: &mut dyn FnMut(usize) -> i32,
    ) {
        let mut planned = vec![0; self.tracks.len()];
        for &item in group {
            let (start, span) = self.items[item];
            let members: Vec<usize> = (start..start + span).filter(|&t| affected(&self.tracks[t])).collect();
            if members.is_empty() {
                continue;
            }
            let size = measure(item);
            let mut trial = self.tracks[start..start + span].to_vec();
            let used = total(&trial.iter().map(|track| track.base).collect::<Vec<_>>(), self.gap);
            let extra = size.saturating_sub(used);
            if extra <= 0 {
                continue;
            }
            if members.iter().any(|&t| self.tracks[t].is_flexible()) {
                let weights: Vec<_> = members.iter().map(|&t| (t - start, self.tracks[t].flex())).collect();
                let flat = weights.iter().all(|&(_, weight)| weight == 0);
                let weights: Vec<_> = weights.into_iter().map(|(t, weight)| (t, if flat { 1 } else { weight })).collect();
                share(extra, &weights, |t, part| trial[t].base += part);
            } else {
                let local: Vec<usize> = members.iter().map(|&t| t - start).collect();
                let rest = grow(&mut trial, &local, extra);
                if rest > 0 {
                    // Beyond the limits, tracks sized by content grow first.
                    let mut beyond: Vec<_> = local.iter().copied().filter(|&t| !trial[t].fixed_max()).map(|t| (t, 1)).collect();
                    if beyond.is_empty() {
                        beyond = local.iter().map(|&t| (t, 1)).collect();
                    }
                    share(rest, &beyond, |t, part| trial[t].base += part);
                }
            }
            for &t in &members {
                planned[t] = planned[t].max(trial[t - start].base - self.tracks[t].base);
            }
        }
        for (track, planned) in self.tracks.iter_mut().zip(planned) {
            track.base += planned;
            track.limit = track.limit.max(track.base);
        }
    }

    /// Raise the growth limits of `affected` tracks until each item fits.
    fn raise_limits(
        &mut self,
        group: &[usize],
        affected: impl Fn(&Track) -> bool,
        measure: &mut dyn FnMut(usize) -> i32,
    ) {
        let mut planned: Vec<Option<i32>> = vec![None; self.tracks.len()];
        for &item in group {
            let (start, span) = self.items[item];
            let members: Vec<_> = (start..start + span).filter(|&t| affected(&self.tracks[t])).map(|t| (t, 1)).collect();
            if members.is_empty() {
                continue;
            }
            let current = |track: &Track| if track.limit == UNLIMITED { track.base } else { track.limit };
            let used = total(&self.tracks[start..start + span].iter().map(current).collect::<Vec<_>>(), self.gap);
            let extra = measure(item).saturating_sub(used).max(0);
            share(extra, &members, |t, part| {
                let limit = current(&self.tracks[t]) + part;
                planned[t] = Some(planned[t].map_or(limit, |other| other.max(limit)));
            });
        }
        for (track, planned) in self.tracks.iter_mut().zip(planned) {
            if let Some(limit) = planned {
                track.limit = track.fit.map_or(limit, |fit| limit.min(fit)).max(track.base);
            }
        }
    }

    fn accommodate(&mut self, group: &[usize], flexible: bool, measure: &mut dyn FnMut(usize, Contribution) -> i32) {
        use TrackBreadth::{Auto, MaxContent, MinContent};
        if group.is_empty() {
            return;
        }
        let concerns = |track: &Track| !flexible || track.is_flexible();
        let space = self.space;
        self.raise_bases(group, |t| concerns(t) && !t.fixed_min(), &mut |item| measure(item, Contribution::Minimum));
        self.raise_bases(
            group,
            |t| concerns(t) && matches!(t.min, MinContent | MaxContent),
            &mut |item| measure(item, Contribution::MinContent),
        );
        if space == Space::MinContent {
            self.raise_bases(group, |t| concerns(t) && matches!(t.min, Auto), &mut |item| measure(item, Contribution::Shown));
        }
        self.raise_bases(
            group,
            |t| concerns(t) && (matches!(t.min, MaxContent) || matches!(t.min, Auto) && space == Space::MaxContent && !t.fixed_max()),
            &mut |item| measure(item, Contribution::MaxContent),
        );
        if flexible {
            return;
        }
        self.raise_limits(group, |t| matches!(t.max, MinContent), &mut |item| measure(item, Contribution::MinContent));
        self.raise_limits(group, |t| matches!(t.max, Auto | MaxContent), &mut |item| measure(item, Contribution::MaxContent));
    }

    /// Size of one hundredth of `fr` times 2^16 if the tracks share `space`.
    fn flex_unit(&self, range: core::ops::Range<usize>, space: i32) -> i64 {
        let gaps = self.gap * range.len().saturating_sub(1) as i32;
        let mut rigid = vec![false; range.len()];
        loop {
            let mut left = i64::from(space - gaps);
            let mut factors = 0i64;
            for (track, &rigid) in self.tracks[range.clone()].iter().zip(&rigid) {
                if track.is_flexible() && !rigid {
                    factors += i64::from(track.flex());
                } else {
                    left -= i64::from(track.base);
                }
            }
            let unit = (left.max(0) << 16) / factors.max(100);
            let mut again = false;
            for (track, rigid) in self.tracks[range.clone()].iter().zip(&mut rigid) {
                if track.is_flexible() && !*rigid && i64::from(track.base) << 16 > unit * i64::from(track.flex()) {
                    *rigid = true;
                    again = true;
                }
            }
            if !again {
                return unit;
            }
        }
    }

    fn expand_flexible(&mut self, measure: &mut dyn FnMut(usize, Contribution) -> i32) {
        let count = self.tracks.len();
        let unit = match self.space {
            Space::Definite(space) => self.flex_unit(0..count, space),
            Space::MinContent => 0,
            Space::MaxContent | Space::Open => {
                let mut unit = self.tracks.iter().filter(|track| track.is_flexible())
                    .map(|track| (i64::from(track.base) << 16) / i64::from(track.flex().max(100)))
                    .max().unwrap_or(0);
                for (item, &(start, span)) in self.items.iter().enumerate() {
                    if self.tracks[start..start + span].iter().any(Track::is_flexible) {
                        let size = measure(item, Contribution::MaxContent);
                        unit = unit.max(self.flex_unit(start..start + span, size));
                    }
                }
                unit
            }
        };
        // Round the edges rather than the sizes: the tracks fill the space.
        let mut exact = 0i64;
        let mut placed = 0i64;
        for track in &mut self.tracks {
            let size = unit * i64::from(track.flex());
            if track.is_flexible() && size > i64::from(track.base) << 16 {
                exact += size;
                let edge = (exact + (1 << 15)) >> 16;
                track.base = (edge - placed) as i32;
                placed = edge;
            }
        }
    }
}

/// Resolve the sizes of all tracks along one axis.
pub(super) fn size_tracks(
    templates: &[TrackSize],
    gap: i32,
    space: Space,
    stretch: bool,
    items: &[Span],
    measure: &mut dyn FnMut(usize, Contribution) -> i32,
) -> Vec<i32> {
    let basis = if let Space::Definite(size) = space { Some(size) } else { None };
    let tracks = templates.iter().map(|size| {
        let known = |breadth| match breadth {
            TrackBreadth::Length { .. } => length(breadth, basis)
                .map_or(TrackBreadth::Auto, |px| TrackBreadth::Length { px: px.max(0) * 100, pct: 0 }),
            other => other,
        };
        let (min, max) = (known(size.min), known(size.max));
        let base = length(min, None).unwrap_or(0);
        Track {
            base,
            limit: length(max, None).map_or(UNLIMITED, |limit| limit.max(base)),
            min,
            max,
            fit: size.fit.and_then(|fit| length(fit, basis)),
        }
    }).collect();
    let mut sizing = Sizing { tracks, gap, space, items };

    // Items in few tracks first, items across flexible tracks last.
    let crosses_flex = |&(start, span): &Span| span > 1 && sizing.tracks[start..start + span].iter().any(Track::is_flexible);
    let mut order: Vec<usize> = (0..items.len()).filter(|&item| !crosses_flex(&items[item])).collect();
    let flexible: Vec<usize> = (0..items.len()).filter(|&item| crosses_flex(&items[item])).collect();
    order.sort_by_key(|&item| items[item].1);
    for group in order.chunk_by(|&a, &b| items[a].1 == items[b].1) {
        sizing.accommodate(group, false, measure);
    }
    sizing.accommodate(&flexible, true, measure);

    let has_flex = sizing.tracks.iter().any(Track::is_flexible);
    for track in &mut sizing.tracks {
        if track.limit == UNLIMITED || track.is_flexible() {
            track.limit = track.base;
        }
    }
    let used = |sizing: &Sizing| total(&sizing.tracks.iter().map(|track| track.base).collect::<Vec<_>>(), gap);
    match space {
        Space::Definite(size) => {
            let free = size - used(&sizing);
            let all: Vec<usize> = (0..sizing.tracks.len()).collect();
            grow(&mut sizing.tracks, &all, free);
        }
        Space::MaxContent | Space::Open => sizing.tracks.iter_mut().for_each(|track| track.base = track.limit),
        Space::MinContent => {}
    }
    if has_flex {
        sizing.expand_flexible(measure);
    }
    if let (Space::Definite(size), true) = (space, stretch) {
        let free = size - used(&sizing);
        let auto: Vec<_> = sizing.tracks.iter().enumerate()
            .filter(|(_, track)| matches!(track.max, TrackBreadth::Auto) && track.fit.is_none())
            .map(|(t, _)| (t, 1)).collect();
        if free > 0 {
            let tracks = &mut sizing.tracks;
            share(free, &auto, |t, part| tracks[t].base += part);
        }
    }
    sizing.tracks.iter().map(|track| track.base).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const AUTO: TrackSize = TrackSize { min: TrackBreadth::Auto, max: TrackBreadth::Auto, fit: None };

    fn px(value: i32) -> TrackBreadth {
        TrackBreadth::Length { px: value * 100, pct: 0 }
    }

    fn track(min: TrackBreadth, max: TrackBreadth) -> TrackSize {
        TrackSize { min, max, fit: None }
    }

    /// Items are (first track, tracks, min-content, max-content).
    fn sizes(tracks: &[TrackSize], gap: i32, space: Space, items: &[(usize, usize, i32, i32)]) -> Vec<i32> {
        let spans: Vec<Span> = items.iter().map(|&(start, span, ..)| (start, span)).collect();
        size_tracks(tracks, gap, space, true, &spans, &mut |item, kind| {
            if kind == Contribution::MaxContent { items[item].3 } else { items[item].2 }
        })
    }

    #[test]
    fn a_fixed_maximum_only_takes_free_space() {
        let tracks = [track(px(40), px(40)), track(px(0), px(1536)), track(px(40), px(40))];
        assert_eq!(sizes(&tracks, 0, Space::Definite(1000), &[]), [40, 920, 40]);
        assert_eq!(sizes(&tracks, 0, Space::Definite(2000), &[]), [40, 1536, 40]);
    }

    #[test]
    fn flexible_tracks_respect_content_and_fill_the_space() {
        let fr = |factor| track(TrackBreadth::Auto, TrackBreadth::Fr(factor));
        assert_eq!(sizes(&[fr(100); 3], 0, Space::Definite(100), &[]), [33, 34, 33]);
        assert_eq!(sizes(&[fr(100), fr(100)], 10, Space::Definite(210), &[(0, 1, 150, 300)]), [150, 50]);
        let zero = track(px(0), TrackBreadth::Fr(100));
        assert_eq!(sizes(&[zero, zero], 10, Space::Definite(210), &[(0, 1, 150, 300)]), [100, 100]);
        // Factors below one leave space.
        assert_eq!(sizes(&[fr(50)], 0, Space::Definite(200), &[]), [100]);
        assert_eq!(sizes(&[fr(100), fr(200)], 0, Space::MaxContent, &[(0, 1, 10, 50), (1, 1, 10, 60)]), [50, 100]);
    }

    #[test]
    fn automatic_tracks_lie_between_both_content_sizes() {
        let items = [(0, 1, 20, 100), (1, 1, 30, 60)];
        assert_eq!(sizes(&[AUTO, AUTO], 0, Space::Definite(90), &items), [40, 50]);
        assert_eq!(sizes(&[AUTO, AUTO], 0, Space::Definite(200), &items), [120, 80]);
        assert_eq!(sizes(&[AUTO, AUTO], 0, Space::MinContent, &items), [20, 30]);
        assert_eq!(sizes(&[AUTO, AUTO], 5, Space::MaxContent, &[(0, 2, 40, 105)]), [50, 50]);
        let fit = TrackSize { min: TrackBreadth::Auto, max: TrackBreadth::MaxContent, fit: Some(px(70)) };
        assert_eq!(sizes(&[fit, AUTO], 0, Space::Definite(200), &items), [70, 130]);
    }

    #[test]
    fn spanning_items_only_grow_the_tracks_that_may_grow() {
        let fixed = track(px(20), px(20));
        assert_eq!(sizes(&[fixed, AUTO], 0, Space::MaxContent, &[(0, 2, 50, 80)]), [20, 60]);
        let zero = track(px(0), TrackBreadth::Fr(100));
        assert_eq!(sizes(&[zero, AUTO], 0, Space::Definite(100), &[(0, 2, 300, 300)]), [100, 0]);
    }
}
