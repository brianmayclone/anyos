//! All public services side by side: who is at work, who has to wait, and what it costs.

use super::*;
use crate::rules::annals::DAILY;
use crate::rules::council::sweepers;
use crate::rules::health::Care;
use crate::rules::projects::slots;

/// What there was on one day, without what there was not.
pub fn morning(day: [u32; DAILY.len()]) -> String {
    let names = ["{} krank", "{} behandelt", "{} Diebstähle versucht", "{} verhindert", "{} Stück verloren"];
    let parts: Vec<String> = names.into_iter().zip(day).filter(|p| p.1 > 0).map(|(name, n)| words::fill(name, &[&n])).collect();
    parts.join(", ")
}

struct Service {
    name: &'static str,
    icon: Kind,
    /// Buildings whose upkeep belongs to it.
    kinds: &'static [Kind],
    /// At work, and how many there are at all.
    work: String,
    there: bool,
    /// Who waits for it, if anybody does.
    waits: Option<String>,
    act: Option<Act>,
}

impl Draw<'_> {
    fn all_services(&self, office: u16) -> Vec<Service> {
        let w = &self.s.world;
        let some = |n: usize, text: fn(usize) -> String| (n > 0).then(|| text(n));
        let first = |kind: Kind| w.all().find(|(_, b)| b.kind == kind).map(|b| Act::GoTo(b.0));
        let on = |kind: Kind| w.all().filter(|(_, b)| b.kind == kind && b.on).count();
        let level = w.building(office).map_or(1, |b| b.level);
        let (seats, taken) = w.all().filter(|(_, b)| b.kind == Kind::School).fold((0, 0), |s, (n, _)| (s.0 + u32::from(w.school_capacity(n)), s.1 + u32::from(w.class_size(n))));
        let children: usize = w.all().map(|(_, b)| b.education).filter(|e| e.lessons < 2 && e.school.is_none()).map(|e| usize::from(e.children)).sum();
        let full = w.waste.bins.keys().filter(|n| w.bin_fill(**n) >= 1000).count();
        let [used, kept, free] = self.beds(None);
        let ill = w.health.cases.values().filter(|c| c.care == Care::Waits).count();
        let bare = w.target().filter(|d| w.risk(*d) > 0 && !w.guarded(*d) && !w.security.beats(w, *d));
        let posts = on(Kind::GuardPost) + on(Kind::Precinct);
        let unpaid = w.projects.short.iter().flatten().count();
        alloc::vec![
            Service { name: "Schulen", icon: Kind::School, kinds: &[Kind::School, Kind::Kindergarten, Kind::Playground], work: say!("{} von {} Plätzen", taken, seats), there: seats > 0, waits: some(children, |n| say!("{} Kinder", n)), act: Some(Act::Open(Window::Classes)) },
            Service { name: "Müllabfuhr", icon: Kind::WasteYard, kinds: &[Kind::WasteYard], work: say!("{} von {}", w.waste.vans.len(), on(Kind::WasteYard)), there: on(Kind::WasteYard) > 0, waits: some(full, |n| say!("{} volle Tonnen", n)), act: first(Kind::WasteYard) },
            Service { name: "Straßenkehrer", icon: Kind::Council, kinds: &[Kind::Council], work: say!("{} von {}", w.council.sweeps.iter().flatten().count(), sweepers(level)), there: true, waits: some(w.council.heaps.len(), |n| say!("{} Müllhaufen", n)), act: Some(Act::Open(Window::Council(office))) },
            Service { name: "Ärzte und Spital", icon: Kind::Hospital, kinds: &[Kind::Practice, Kind::Hospital], work: say!("{} von {} Plätzen", used + kept, used + kept + free), there: used + kept + free > 0, waits: w.longest_wait().map(|ms| say!("{} Häuser, seit {}", ill, clock(ms))), act: Some(Act::Open(Window::Health)) },
            Service { name: "Krankenwagen", icon: Kind::Ambulance, kinds: &[Kind::Ambulance], work: say!("{} von {}", w.health.cars.len(), on(Kind::Ambulance)), there: on(Kind::Ambulance) > 0, waits: None, act: first(Kind::Ambulance) },
            Service { name: "Stadtwache", icon: Kind::GuardPost, kinds: &[Kind::GuardPost, Kind::Precinct], work: say!("{} von {}", w.security.patrols.len(), posts), there: posts > 0, waits: bare.map(|d| say!("Lager {} ist unbewacht", d + 1)), act: Some(Act::Open(Window::Security(None))) },
            Service { name: "Vorhaben", icon: Kind::Lab, kinds: &[], work: say!("{} von {}", w.projects.active.iter().flatten().count(), slots(level)), there: true, waits: some(unpaid, |n| say!("{} nicht bezahlt", n)), act: Some(Act::Open(Window::Projects(office))) },
        ]
    }

    pub(super) fn services(&mut self, n: u16) {
        let Some(a) = self.office(n, 358.0) else { return };
        let k = self.k;
        let w = &self.s.world;
        let at = [50.0, 204.0, 330.0, 502.0].map(|x| a.x + x * k);
        for (x, name) in at.into_iter().zip(["Dienste", "Im Einsatz", "Es wartet", "Pro Minute"]) { self.text(Font::Text, x, a.y, GOLD, name); }
        let mut y = a.y + 24.0 * k;
        for s in self.all_services(n) {
            self.p.fill(Area::new(a.x, y, a.w, 37.0 * k), [0.17, 0.12, 0.08, 0.88]);
            self.p.icon(kind_icon(s.icon), Area::new(a.x + 8.0 * k, y + 4.0 * k, 29.0 * k, 29.0 * k), 1.0);
            let line = y + 9.0 * k;
            self.text(Font::Text, at[0], line, INK, s.name);
            self.text(Font::Text, at[1], line, if s.there { INK } else { PALE }, if s.there { &s.work } else { "Gibt es hier nicht" });
            self.text(Font::Text, at[2], line, if s.waits.is_some() { GOLD } else { GREEN }, s.waits.as_deref().unwrap_or("Nichts"));
            let costs: i64 = w.all().filter(|(_, b)| b.on && s.kinds.contains(&b.kind)).map(|(_, b)| b.kind.spec().upkeep).sum();
            if costs > 0 { self.text(Font::Text, at[3], line, INK, &number(costs)); }
            if let Some(act) = s.act { self.button(Area::new(a.x + a.w - 96.0 * k, y + 6.0 * k, 90.0 * k, 25.0 * k), act, false, "Zeigen"); }
            y += 40.0 * k;
        }
        let day = w.annals.yesterday;
        if day.iter().all(|n| *n == 0) {
            self.text(Font::Text, a.x, y + 6.0 * k, GREEN, "Der letzte Tag war ruhig");
        } else {
            self.text(Font::Text, a.x, y + 2.0 * k, GOLD, "Der letzte Tag");
            self.text(Font::Text, a.x, y + 22.0 * k, if day[4] > 0 { RED } else { INK }, &morning(day));
        }
    }
}
