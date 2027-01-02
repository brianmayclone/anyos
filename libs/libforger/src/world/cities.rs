//! Towns that grow into cities while the world goes on: one field after the
//! other, and only with electricity for anything but a few huts of wood.

use alloc::collections::BTreeSet;
use alloc::sync::Arc;
use alloc::vec::Vec;

use super::World;
use crate::block;
use crate::land::city::{self, Rows, FIELD, SIDE};
use crate::land::clearing::Taken;
use crate::land::ford;

/// Ages a city gains in a second with and without electricity, and where it
/// ends without.
const BRIGHT: f32 = 1.0 / 1200.0;
const DARK: f32 = 1.0 / 2400.0;
const HAMLET: f32 = 2.5;
/// The same for the town at the ford, which needs light for its third age.
const YEARS: f32 = 1.0 / 1800.0;
const CANDLES: f32 = 2.9;
/// How old one can get.
pub const OLDEST: f32 = 8.4;
/// Kilowatts every building wants.
const EACH: f32 = 2.0;
/// Nothing is put up this close to somebody, in blocks.
const ROOM: i32 = 56;
/// Seconds between two fields.
const PAUSE: f32 = 1.0;

#[derive(Default)]
pub struct Sites {
    /// Chunks that do not look like their city yet.
    stale: BTreeSet<(i32, i32)>,
    rest: f32,
    /// What guests have not heard of yet.
    pub news: Rows,
}

impl World {
    /// Give a new world its cities, or an old one those it had.
    pub fn found_cities(&mut self, rows: &Rows) {
        // An older world has only got the town.
        let town = |r: &[i32; 3]| r[0] == ford::NUMBER || r[0] == !ford::NUMBER;
        let mut all = if !rows.is_empty() && rows.iter().all(town) { Vec::new() } else { city::find(&self.lines) };
        for (n, city) in all.iter_mut().enumerate() {
            city.age_to(1.0);
            rows.iter().filter(|r| r[0] == n as i32 || r[0] == !(n as i32)).for_each(|r| {
                city.take(*r);
            });
        }
        self.lines.cities = all.into_iter().map(Arc::new).collect();
        let place = ford::Ford::place(rows);
        // Worlds that were kept without one stay without.
        if !rows.is_empty() && place.is_none() {
            return;
        }
        self.found_ford(ford::find(&self.lines, None, place), rows);
    }

    /// An older world gets its town where nobody has anything yet.
    pub fn found_late(&mut self, taken: &Taken) {
        self.found_ford(ford::find(&self.lines, Some(taken), None), &Rows::new());
    }

    fn found_ford(&mut self, town: Option<ford::Ford>, rows: &Rows) {
        self.lines.ford = town.map(|mut town| {
            town.grow(1.0);
            rows.iter().filter(|r| r[0] == ford::NUMBER || r[0] == !ford::NUMBER).for_each(|r| {
                town.take(*r);
            });
            Arc::new(town)
        });
    }

    /// What has become of the cities, to be kept and told to guests.
    pub fn city_rows(&self) -> Rows {
        let ford = self.lines.ford.iter().flat_map(|f| f.rows());
        self.lines.cities.iter().enumerate().flat_map(|(n, c)| c.rows(n as i32)).chain(ford).collect()
    }

    /// The host says that something was built.
    pub fn hear_of_city(&mut self, rows: &Rows) {
        for row in rows {
            let n = if row[0] < 0 { !row[0] } else { row[0] } as usize;
            if n == ford::NUMBER as usize {
                self.take_ford(*row);
                continue;
            }
            let Some(city) = self.lines.cities.get_mut(n) else { continue };
            let before = city.reach();
            let Some(fresh) = Arc::make_mut(city).take(*row) else { continue };
            let wider = self.lines.cities[n].reach() != before;
            self.soil(n, fresh, wider);
        }
    }

    /// Let cities grow. `people` are never walled in.
    pub fn build_cities(&mut self, people: &[[f32; 3]], dt: f32) {
        self.sites.rest -= dt;
        if self.sites.rest <= 0.0 {
            self.sites.rest = PAUSE;
            for n in 0..self.lines.cities.len() {
                self.grow_city(n, people);
            }
            self.grow_ford(people);
        }
        self.renew(people);
    }

    fn grow_city(&mut self, n: usize, people: &[[f32; 3]]) {
        let city = &self.lines.cities[n];
        let (middle, before, built) = (city.middle, city.reach(), city.houses());
        let lit = self.lit(middle);
        let (pace, end) = if lit { (BRIGHT, OLDEST) } else { (DARK, HAMLET) };
        let age = if city.age < end { (city.age + pace * PAUSE).min(end) } else { city.age };
        // More houses want more light.
        if built > 0 {
            self.cities.insert(middle, built as f32 * EACH);
        }
        let clear = |[i, k]: [i32; 2]| {
            let (x, z) = (city.corner[0] + i * FIELD + FIELD / 2, city.corner[1] + k * FIELD + FIELD / 2);
            people.iter().all(|p| (p[0] as i32 - x).abs().max((p[2] as i32 - z).abs()) > ROOM)
                // What somebody has built or dug stays as it is.
                && !self.changed([x - FIELD / 2 - 2, z - FIELD / 2 - 2], FIELD + 4)
        };
        let next = city.wanting(age).find(|(field, _)| clear(*field));
        let city = Arc::make_mut(&mut self.lines.cities[n]);
        city.age_to(age);
        let wider = city.reach() != before;
        let mut fresh = None;
        if let Some(([i, k], old)) = next {
            let row = [n as i32, k * SIDE + i | 1 << 12, old as i32 + 1];
            fresh = city.take(row);
            self.sites.news.push(row);
        }
        if wider || fresh.is_some() {
            self.sites.news.push([!(n as i32), (age * 1000.0) as i32, 0]);
        }
        if wider || fresh.is_some() {
            self.soil(n, fresh.unwrap_or_default(), wider);
        }
    }

    /// One house after the other goes into the next age.
    fn grow_ford(&mut self, people: &[[f32; 3]]) {
        let Some(town) = &self.lines.ford else { return };
        let end = if self.towns.values().any(|share| *share >= super::ENOUGH) { ford::LAST as f32 + 1.0 } else { CANDLES };
        let age = if town.age < end { (town.age + YEARS * PAUSE).min(end) } else { town.age };
        let clear = |n: usize| {
            let (from, size) = town.ground(n);
            let away = |p: &[f32; 3]| (0..2).any(|i| {
                let middle = from[i] + size[i] / 2;
                (p[i * 2] as i32 - middle).abs() > size[i] / 2 + 12
            });
            people.iter().all(away) && !self.changed(from, size[0].max(size[1]))
        };
        let next = (0..ford::PLOTS.len()).map(|n| (n, town.due(n, age))).find(|(n, era)| *era > town.eras[*n] && clear(*n));
        let mut rows = alloc::vec![[!ford::NUMBER, (age * 1000.0) as i32, 0]];
        rows.extend(next.map(|(n, era)| [ford::NUMBER, n as i32, era as i32]));
        // Guests hear of it when there is something to see.
        let before = town.era();
        let mut later = (**town).clone();
        later.age = age;
        let seen = next.is_some() || later.era() != before;
        rows.iter().for_each(|row| self.take_ford(*row));
        if seen {
            self.sites.news.extend(rows);
        } else if let Some(town) = &mut self.lines.ford {
            Arc::make_mut(town).age = age;
        }
    }

    fn take_ford(&mut self, row: [i32; 3]) {
        let Some(town) = &mut self.lines.ford else { return };
        let before = town.era();
        let fresh = Arc::make_mut(town).take(row);
        let town = self.lines.ford.as_ref().expect("still there");
        let on = |(x, z): &(i32, i32)| {
            let near = |from: [i32; 2], size: [i32; 2]| x * 16 <= from[0] + size[0] + 1 && x * 16 + 16 >= from[0] && z * 16 <= from[1] + size[1] + 1 && z * 16 + 16 >= from[1];
            fresh.is_some_and(|n| near(town.ground(n).0, town.ground(n).1)) || town.era() != before && town.lives(x * 16, z * 16)
        };
        if fresh.is_some() || town.era() != before {
            self.sites.stale.extend(self.chunks.keys().copied().filter(on));
        }
    }

    /// Remember the chunks that look different now.
    fn soil(&mut self, n: usize, fields: Vec<[i32; 2]>, wider: bool) {
        let city = &self.lines.cities[n];
        let corner = [city.corner[0] >> 4, city.corner[1] >> 4];
        // Slopes reach into the second chunk beside a field.
        for [i, k] in fields {
            let from = [corner[0] + i * 2 - 2, corner[1] + k * 2 - 2];
            let all = (0..36).map(|c| (from[0] + c % 6, from[1] + c / 6));
            self.sites.stale.extend(all.filter(|key| self.chunks.contains_key(key)));
        }
        if wider {
            let on = |(x, z): &(i32, i32)| city.beside_road(x * 16, z * 16);
            self.sites.stale.extend(self.chunks.keys().copied().filter(on));
        }
    }

    /// Guests build nothing themselves, they only follow what they heard.
    pub fn build_cities_as_guest(&mut self, people: &[[f32; 3]]) {
        self.renew(people);
    }

    /// Make one chunk anew, away from people.
    fn renew(&mut self, people: &[[f32; 3]]) {
        if self.sites.stale.is_empty() {
            return;
        }
        let away = |&&(x, z): &&(i32, i32)| people.iter().all(|p| ((p[0] as i32 >> 4) - x).abs().max(((p[2] as i32 >> 4) - z).abs()) > 1);
        let Some(&key) = self.sites.stale.iter().find(away) else { return };
        self.sites.stale.remove(&key);
        if self.chunks.contains_key(&key) {
            self.rain.unload(key);
            self.forget_lifts(key.0, key.1);
            self.chunks.retain(|k, _| *k != key);
            self.generate_chunk(key.0, key.1);
        }
    }

    /// Whether houses may come up in a chunk by themselves.
    fn grows(&self, x: i32, z: i32) -> bool {
        self.lines.cities.iter().any(|c| c.holds(x, z)) || self.lines.ford.as_ref().is_some_and(|f| f.lives(x, z))
    }

    /// Lifts that came with a house run like those somebody has put up.
    pub(super) fn know_lifts(&mut self, cx: i32, cz: i32) {
        let (x0, z0) = (cx * 16, cz * 16);
        if !self.grows(x0, z0) {
            return;
        }
        let Some(chunk) = self.chunks.get(&(cx, cz)) else { return };
        let all = (0..chunk.max_y.min(super::CHUNK_Y - 1) as i32 + 1).flat_map(|y| (0..256).map(move |i| [i % 16, y, i / 16]));
        let lifts = all.filter(|c| chunk.get(c[0] as usize, c[1] as usize, c[2] as usize) == block::LIFT);
        self.machines.extend(lifts.map(|[x, y, z]| [x0 + x, y, z0 + z]));
    }

    /// Lifts people have put up themselves go on without their land.
    pub(super) fn forget_lifts(&mut self, cx: i32, cz: i32) {
        let (x0, z0) = (cx * 16, cz * 16);
        if self.grows(x0, z0) {
            let here = |c: &[i32; 3]| c[0] >> 4 == cx && c[2] >> 4 == cz;
            let own = &self.modifications;
            self.machines.retain(|c| !here(c) || own.contains_key(&(c[0], c[1], c[2])));
        }
    }

    /// Whether every chunk looks like its city.
    pub fn cities_settled(&self) -> bool {
        self.sites.stale.is_empty()
    }
}
