//! The town office as a whole: its windows one beside the other, and the
//! first of them, where every department says how things are.

use super::*;
use crate::rules::annals::Line;
use crate::rules::council::title;
use crate::rules::mood::Lack;
use crate::rules::security::Trail;

/// One department: its name, how it is there, and the way to those concerned.
struct Desk {
    name: &'static str,
    icon: Kind,
    color: Color,
    text: String,
    more: String,
    act: Option<(Act, &'static str)>,
}

impl Draw<'_> {
    /// The frame of all windows of the office. Returns where the content begins.
    pub(super) fn office(&mut self, n: u16, h: f32) -> Option<Area> {
        let b = self.s.world.building(n).filter(|b| b.kind == Kind::Council)?;
        let k = self.k;
        let a = self.window(694.0, h + 36.0, title(b.level), "");
        self.tabs(a, &[("Ämter", Window::Town(n)), ("Dienste", Window::Services(n)), ("Vorhaben", Window::Projects(n)), ("Straßen", Window::Council(n)), ("Stadtkasse", Window::Purse(n)), ("Jahresbericht", Window::Annual(n))]);
        Some(Area::new(a.x, a.y + 36.0 * k, a.w, a.h - 36.0 * k))
    }

    pub(super) fn town(&mut self, n: u16) {
        let Some(a) = self.office(n, 358.0) else { return };
        let k = self.k;
        let desks = [self.registry(), self.supply(), self.yard_desk(), self.health_desk(), self.security_desk(), self.treasury(n)];
        for (i, d) in desks.into_iter().enumerate() {
            let y = a.y + i as f32 * 59.0 * k;
            self.p.fill(Area::new(a.x, y, a.w, 54.0 * k), [0.17, 0.12, 0.08, 0.88]);
            self.p.icon(kind_icon(d.icon), Area::new(a.x + 6.0 * k, y + 10.0 * k, 34.0 * k, 34.0 * k), 1.0);
            self.text(Font::Text, a.x + 50.0 * k, y + 5.0 * k, GOLD, d.name);
            self.text(Font::Text, a.x + 200.0 * k, y + 5.0 * k, d.color, &d.text);
            self.text(Font::Small, a.x + 200.0 * k, y + 30.0 * k, PALE, &d.more);
            if let Some((act, name)) = d.act {
                self.button(Area::new(a.x + a.w - 136.0 * k, y + 14.0 * k, 130.0 * k, 26.0 * k), act, false, name);
            }
        }
    }

    /// Children, and the places at schools.
    fn registry(&self) -> Desk {
        let w = &self.s.world;
        let waiting: u32 = w.all().map(|(_, b)| b.education).filter(|e| e.lessons < 2 && e.school.is_none()).map(|e| u32::from(e.children)).sum();
        let free: u32 = w.all().filter(|(_, b)| b.kind == Kind::School).map(|(n, _)| u32::from(w.school_capacity(n).saturating_sub(w.class_size(n)))).sum();
        Desk {
            name: "Meldeamt", icon: Kind::School, color: if waiting > free { GOLD } else { GREEN },
            text: say!("{} von {} Kindern warten auf die Schule", waiting, w.children()),
            more: say!("Freie Schulplätze: {}", free),
            act: Some((Act::Open(Window::Classes), "Schulplätze")),
        }
    }

    /// The depot around which most is missing.
    fn supply(&self) -> Desk {
        let w = &self.s.world;
        let worst = w.all().filter(|(_, b)| b.kind == Kind::Depot).filter_map(|(d, _)| {
            let list = w.shortages(d);
            let first = list.iter().copied().max_by_key(|l| l.1)?;
            Some((list.iter().map(|l| l.1).sum::<usize>(), d, first))
        }).max_by_key(|l| (l.0, core::cmp::Reverse(l.1)));
        let (color, text, more, act) = match worst {
            Some((_, d, (good, houses))) => (RED, say!("Lager {}: {} fehlt in {} Häusern", d + 1, good.name(), houses), String::from("Karren bringen nur, was im Lager liegt."), Some((Act::GoTo(d), "Zum Lager"))),
            None => (GREEN, String::from("Alle Häuser bekommen, was sie brauchen"), String::from("Ein Haus gehört zum Lager mit dem kürzesten Weg."), None),
        };
        Desk { name: "Versorgungsamt", icon: Kind::Depot, color, text, more, act }
    }

    /// What the town costs, and what the last season left.
    fn treasury(&self, n: u16) -> Desk {
        let w = &self.s.world;
        let costs: i64 = w.public_costs().map(|c| c.2).sum();
        let last = w.annals.past[0].balance();
        Desk {
            name: "Stadtkasse", icon: Kind::Council, color: if last < 0 { RED } else { GREEN },
            text: if w.annals.closed == 0 { String::from("Die erste Abrechnung kommt mit der nächsten Saison") } else { say!("Letzte Saison: {} Kronen", format!("{:+}", last)) },
            more: say!("Öffentliche Gebäude kosten {} Kronen pro Minute", costs),
            act: Some((Act::Open(Window::Purse(n)), "Abrechnung")),
        }
    }

    /// The sick, how long they wait, and the beds.
    fn health_desk(&self) -> Desk {
        let w = &self.s.world;
        let (cases, [_, kept, free]) = (w.health.cases.len(), self.beds(None));
        let wait = w.longest_wait();
        Desk {
            name: "Gesundheitsamt", icon: Kind::Practice, color: if wait.is_some() { RED } else if cases > 0 { GOLD } else { GREEN },
            text: match wait { Some(ms) => say!("{} Häuser krank, Wartezeit {}", cases, clock(ms)), None if cases > 0 => say!("{} Häuser krank, alle versorgt", cases), None => String::from("Niemand ist krank") },
            more: say!("Behandlungsplätze: {} frei, {} für Kranke unterwegs reserviert", free, kept),
            act: Some((Act::Open(Window::Health), "Gesundheit")),
        }
    }

    /// What lies there and tempts somebody, and what is being looked into.
    fn security_desk(&self) -> Desk {
        let w = &self.s.world;
        let (s, risk) = (&w.security, w.target().map(|d| (d, w.risk(d))).filter(|r| r.1 > 0));
        let of = |line| w.annals.now.of(line);
        let (color, text) = match (s.hide, w.trail(Trail::Traces).and(s.scouted), risk) {
            (Some(_), _, _) => (RED, String::from("Beute liegt in einem Versteck")),
            (_, Some((d, _)), _) => (RED, say!("Spuren am Tor von Lager {}", d + 1)),
            (_, _, Some((d, r))) => (if s.beats(w, d) { GREEN } else { GOLD }, say!("Lager {} lockt Diebe an: {} % pro Nacht", d + 1, r)),
            _ => (GREEN, String::from("Kein Lager lockt Diebe an")),
        };
        Desk {
            name: "Sicherheitsamt", icon: Kind::GuardPost, color, text,
            more: say!("Diese Saison: versucht {}, verhindert {}, verloren {}", of(Line::Attempts), of(Line::Prevented), of(Line::Lost)),
            act: Some((Act::Open(Window::Security(None)), "Stadtwache")),
        }
    }

    /// Houses where nobody meets anybody, and what lies in the streets.
    fn yard_desk(&self) -> Desk {
        let w = &self.s.world;
        let lonely = w.lacking(Lack::Comfort(1)).len();
        let heaps = w.council.heaps.len();
        Desk {
            name: "Bauhof", icon: Kind::Playground, color: if lonely + heaps > 0 { GOLD } else { GREEN },
            text: say!("{} Häuser ohne Treffpunkt", lonely),
            more: say!("{} Müllhaufen auf den Straßen", heaps),
            act: (lonely > 0).then_some((Act::Seek(Some(Lack::Comfort(1))), "Zeigen")),
        }
    }
}
