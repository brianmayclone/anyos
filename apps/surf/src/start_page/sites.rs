// SPDX-License-Identifier: MIT
//! Which sites the start page offers, and in which order.
//!
//! Sites come from visits by themselves. Whatever the user arranges wins: a
//! tile that was moved or pinned keeps its place, and a removed site returns
//! only when the user adds it again.

use alloc::string::String;
use alloc::vec::Vec;

/// So many tiles are shown.
pub const TILES: usize = 12;
/// So many sites are remembered, removed ones included.
const KEPT: usize = 200;
const VISIT: u32 = 1000;
/// A visit counts half after this time.
const HALF_LIFE: u64 = 30 * 24 * 60 * 60;
const HEADER: &str = "surf-sites 1";

#[derive(Clone, Debug, PartialEq)]
pub struct Site {
    /// What the tile opens.
    pub url: String,
    pub title: String,
    /// The user chose the title, pages no longer change it.
    named: bool,
    /// The place of a tile the user has pinned or moved.
    slot: Option<usize>,
    removed: bool,
    weight: u32,
    /// Seconds since 1970 of the latest visit.
    last: u64,
}

impl Site {
    /// The title, or the server if there is none.
    pub fn name(&self) -> &str {
        if !self.title.is_empty() {
            return &self.title;
        }
        let host = self.url.split_once("://").map_or(self.url.as_str(), |(_, rest)| rest);
        let host = host.split(['/', '?', '#']).next().unwrap_or_default();
        host.strip_prefix("www.").unwrap_or(host)
    }

    pub fn pinned(&self) -> bool {
        self.slot.is_some()
    }

    fn weight_at(&self, now: u64) -> u32 {
        let age = now.saturating_sub(self.last);
        let halved = self.weight.checked_shr((age / HALF_LIFE).min(32) as u32).unwrap_or(0);
        // Straight between two halvings.
        halved - (halved as u64 / 2 * (age % HALF_LIFE) / HALF_LIFE) as u32
    }
}

#[derive(Default)]
pub struct Sites {
    all: Vec<Site>,
    changed: bool,
}

/// The start of a site, without a path that may name a person or a session.
/// None for anything but a web address, and for one with a password.
pub fn front(url: &str) -> Option<String> {
    let (scheme, rest) = url.split_once("://")?;
    let scheme = scheme.to_ascii_lowercase();
    if scheme != "http" && scheme != "https" {
        return None;
    }
    let host = rest.split(['/', '?', '#']).next()?;
    if host.is_empty() || host.contains('@') {
        return None;
    }
    Some(alloc::format!("{scheme}://{}/", host.to_ascii_lowercase()))
}

/// Whether a page is the public front of a site: its start or the start in a
/// language, as `/de/` or `/en-us/`. A start that leads to an inbox is not.
pub fn is_front(url: &str) -> bool {
    let Some(front) = front(url) else { return false };
    let path = url.get(front.len() - 1..).unwrap_or_default();
    if path.contains(['?', '#']) {
        return false;
    }
    let path = path.trim_matches('/');
    let letters = |part: &str| part.len() == 2 && part.bytes().all(|b| b.is_ascii_alphabetic());
    path.is_empty() || path.split(['-', '_']).count() <= 2 && path.split(['-', '_']).all(letters)
}

/// Only whole waiting messages count. An article about a browser check
/// or a title chosen by the user must keep its name.
pub(super) fn waiting(title: &str) -> bool {
    let title = title.trim().trim_end_matches(['.', '…', ' ']);
    ["Just a moment", "Checking your browser", "Einen Moment bitte", "Bitte warten",
     "Verify you are human", "Please wait"].iter().any(|message| {
        let mut words = title.split_whitespace();
        message.split_whitespace().all(|word| words.next().is_some_and(|s| s.eq_ignore_ascii_case(word)))
            && words.next().is_none()
    })
}

/// Inspect the response before replacing a private path's title with "".
pub(super) fn eligible(status: u16, title: &str, mitigation: Option<&str>) -> bool {
    (200..300).contains(&status)
        && !mitigation.is_some_and(|value| value.trim().eq_ignore_ascii_case("challenge"))
        && !waiting(title)
}

impl Sites {
    fn find(&mut self, url: &str) -> Option<&mut Site> {
        self.all.iter_mut().find(|site| site.url == url)
    }

    /// The user opened a page.
    pub fn visit(&mut self, url: &str, title: &str, now: u64) {
        if waiting(title) {
            return;
        }
        let Some(url) = front(url) else { return };
        let title = clean(title);
        match self.find(&url) {
            Some(site) if site.removed => return,
            Some(site) => {
                site.weight = site.weight_at(now).saturating_add(VISIT);
                site.last = now;
                if !site.named && !title.is_empty() {
                    site.title = title;
                }
            }
            None => {
                self.make_room(now);
                self.all.push(Site {
                    url, title, named: false, slot: None, removed: false, weight: VISIT, last: now,
                });
            }
        }
        self.changed = true;
    }

    /// The user adds a site, also one removed before.
    pub fn add(&mut self, url: &str, title: &str, now: u64) {
        let slot = self.tiles(now).len().min(TILES - 1);
        let title = clean(title);
        if self.find(url).is_none() {
            self.make_room(now);
            self.all.push(Site {
                url: url.into(), title: String::new(), named: false, slot: None, removed: false, weight: 0, last: now,
            });
        }
        if let Some(site) = self.find(url) {
            site.removed = false;
            site.named = !title.is_empty();
            site.title = title;
        }
        self.place(url, slot, now);
    }

    pub fn rename(&mut self, url: &str, title: &str) {
        let title = clean(title);
        if let Some(site) = self.find(url) {
            site.named = !title.is_empty();
            site.title = title;
            self.changed = true;
        }
    }

    /// It does not return by itself.
    pub fn remove(&mut self, url: &str) {
        if let Some(site) = self.find(url) {
            site.removed = true;
            site.slot = None;
            // Nothing about it is kept but the wish not to see it.
            site.title = String::new();
            site.named = false;
            site.weight = 0;
            self.changed = true;
        }
    }

    /// Use the position the user saw, even if a background visit changed the ranking.
    pub fn pin(&mut self, url: &str, position: Option<usize>) {
        if let Some(site) = self.find(url) {
            site.slot = position.filter(|&index| index < TILES);
            self.changed = true;
        }
    }

    /// Put a tile at another place. Pinned tiles in between make way.
    pub fn place(&mut self, url: &str, to: usize, now: u64) {
        let mut order: Vec<String> = self.tiles(now).iter().map(|site| site.url.clone()).collect();
        order.retain(|other| other != url);
        let to = to.min(order.len()).min(TILES - 1);
        order.insert(to, url.into());
        for (at, other) in order.iter().enumerate() {
            if let Some(site) = self.find(other) {
                if other == url || site.pinned() {
                    // What was pushed out at the end stays the last one.
                    site.slot = Some(at.min(TILES - 1));
                }
            }
        }
        self.changed = true;
    }

    /// The tiles from the first to the last.
    pub fn tiles(&self, now: u64) -> Vec<&Site> {
        let shown = || self.all.iter().filter(|site| !site.removed);
        let mut pinned: Vec<&Site> = shown().filter(|site| site.pinned()).collect();
        pinned.sort_by_key(|site| site.slot);
        let mut others: Vec<&Site> = shown().filter(|site| !site.pinned()).collect();
        others.sort_by(|a, b| (b.weight_at(now), b.last).cmp(&(a.weight_at(now), a.last)));
        let mut others = others.into_iter();
        let mut pinned = pinned.into_iter().peekable();
        let mut tiles = Vec::new();
        while tiles.len() < TILES {
            let due = pinned.peek().is_some_and(|site| site.slot <= Some(tiles.len()));
            let next = if due { pinned.next() } else { others.next().or_else(|| pinned.next()) };
            match next {
                Some(site) => tiles.push(site),
                None => break,
            }
        }
        tiles
    }

    /// All sites but the removed ones, those opened most first.
    pub fn visited(&self, now: u64) -> Vec<&Site> {
        let mut sites: Vec<&Site> = self.all.iter().filter(|site| !site.removed).collect();
        sites.sort_by_key(|site| core::cmp::Reverse(site.weight_at(now)));
        sites
    }

    /// Together with the history. What the user arranged stays.
    pub fn forget_visits(&mut self) {
        self.all.retain(|site| site.pinned() || site.removed);
        for site in &mut self.all {
            site.weight = 0;
            site.last = 0;
        }
        self.changed = true;
    }

    fn make_room(&mut self, now: u64) {
        while self.all.len() >= KEPT {
            // Removed ones go last, otherwise they would return.
            let least = self.all.iter().enumerate().filter(|(_, site)| !site.pinned())
                .min_by_key(|(_, site)| (site.removed, site.weight_at(now), site.last)).map(|(i, _)| i);
            match least {
                Some(i) => drop(self.all.remove(i)),
                None => break,
            }
        }
    }

    /// Whether there is something to write, asked once.
    pub fn take_changed(&mut self) -> bool {
        core::mem::take(&mut self.changed)
    }

    pub fn to_text(&self) -> String {
        let mut text = String::from(HEADER);
        for site in &self.all {
            let slot = site.slot.map_or(-1, |slot| slot as i64);
            text.push_str(&alloc::format!("\n{}\t{}\t{}\t{slot}\t{}\t{}\t{}",
                site.url, site.removed as u8, site.named as u8, site.weight, site.last, site.title));
        }
        text
    }

    /// Damaged lines are left out.
    #[cfg(test)]
    pub fn from_text(text: &str) -> Self {
        Self::read(text, |_| {})
    }

    pub fn read(text: &str, mut discard_picture: impl FnMut(&str)) -> Self {
        let mut lines = text.lines();
        let mut sites = Self::default();
        if lines.next() != Some(HEADER) {
            return sites;
        }
        for line in lines.take(KEPT) {
            let mut parts = line.splitn(7, '\t');
            let mut next = || parts.next();
            let site = (|| Some(Site {
                url: next().filter(|url| !url.is_empty())?.into(),
                removed: next()? == "1",
                named: next()? == "1",
                slot: next()?.parse::<i64>().ok()?.try_into().ok().filter(|slot| *slot < TILES),
                weight: next()?.parse().ok()?,
                last: next()?.parse().ok()?,
                title: next()?.into(),
            }))();
            if let Some(mut site) = site {
                if sites.find(&site.url).is_some() {
                    continue;
                }
                if !site.removed && !site.named && waiting(&site.title) {
                    discard_picture(&site.url);
                    sites.changed = true;
                    if !site.pinned() {
                        continue;
                    }
                    site.title.clear();
                }
                sites.all.push(site);
            }
        }
        sites
    }
}

/// One line of moderate length.
fn clean(title: &str) -> String {
    let words: Vec<&str> = title.split(|c: char| c.is_whitespace() || c.is_control()).filter(|w| !w.is_empty()).collect();
    words.join(" ").chars().take(80).collect()
}
