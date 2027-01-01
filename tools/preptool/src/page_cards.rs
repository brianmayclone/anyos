//! The graphics cards of this computer on the page with the drivers
use super::*;
use crate::{cards, graphics::Wanted};

/// Later versions start such a driver by themselves.
const BEFORE: &str = "v0.7.10701";

pub enum State {
    Looking,
    /// What Microsoft offers, the best first. Empty without a driver.
    Offers(Vec<libprep::graphics::Entry>),
    Failed,
}
pub struct Row {
    pub found: cards::Found,
    pub state: State,
    pub on: bool,
}
impl Pages {
    /// Look for the cards once, and ask Microsoft about each again after a failure.
    pub(super) fn look_for_cards(&mut self) {
        if !self.looked {
            self.looked = true;
            self.cards = cards::list().into_iter().map(|found| Row { found, state: State::Failed, on: false }).collect();
        }
        for (i, row) in self.cards.iter_mut().enumerate().filter(|(_, r)| matches!(r.state, State::Failed)) {
            row.state = State::Looking;
            let (send, card) = ((self.tell.clone(), self.wake.clone()), row.found.card);
            std::thread::spawn(move || {
                let _ = send.0.send(News::Offers(i, libprep::graphics::offers(&Stop::default(), &card)));
                (send.1)();
            });
        }
    }
    pub(super) fn offered(&mut self, i: usize, found: Result<Vec<libprep::graphics::Entry>, net::Error>) {
        if let Some(row) = self.cards.get_mut(i) {
            row.state = found.map_or(State::Failed, State::Offers);
        }
    }
    /// The chosen version of anyOS starts a graphics driver.
    fn starts(&self) -> bool {
        self.releases.get(self.release).is_some_and(|r| release::newer(&r.tag, BEFORE))
    }
    pub(super) fn wanted(&self) -> Vec<Wanted> {
        let on = self.cards.iter().filter(|r| r.on && self.starts());
        on.filter_map(|r| match &r.state {
            State::Offers(all) if !all.is_empty() => Some(Wanted { card: r.found.card, name: r.found.name.clone(), offers: all.clone() }),
            _ => None,
        })
        .collect()
    }
    pub(super) fn card(&mut self, c: &mut Canvas, i: usize, a: Area) {
        let col = self.colors();
        let (row, starts) = (&self.cards[i], self.starts());
        let (name, on) = (row.found.name.clone(), row.on && starts);
        let (text, can) = match &row.state {
            _ if !starts => (t("Needs a newer version of anyOS", "Braucht eine neuere Version von anyOS").to_string(), false),
            State::Looking => (t("Looking for a driver…", "Treiber wird gesucht …").into(), false),
            State::Failed => (t("No connection to Microsoft", "Keine Verbindung zu Microsoft").into(), false),
            State::Offers(all) => match all.first() {
                Some(o) => {
                    let version = if o.version.is_empty() { String::new() } else { format!("{} {}  ·  ", t("Driver", "Treiber"), o.version) };
                    (format!("{version}{}  ·  {}", size(o.bytes as u64), t("only for this card", "nur für diese Karte")), true)
                }
                None => (t("Microsoft offers no driver for it", "Microsoft bietet keinen Treiber dafür an").into(), false),
            },
        };
        if can {
            self.row(c, a, on, Action::Card(i));
        } else {
            c.fill(a, 12.0, col.card);
            c.frame(a, 12.0, 1.0, col.border);
        }
        let y = a.y + a.h / 2.0;
        self.mark(c, a.x + 28.0, y, on && can, false);
        c.picture(art!("devices/graphics.svg"), area(a.x + 52.0, y - 19.0, 38.0, 38.0));
        let short = c.short(&name, Bold, 15.0, a.w - 124.0);
        c.text(&short, a.x + 104.0, y - 10.0, Bold, 15.0, Left, if can { col.text } else { col.soft });
        c.whole(&name);
        c.text(&text, a.x + 104.0, y + 11.0, Regular, 13.0, Left, col.soft);
    }
    /// Example cards, for pictures. The version is one that starts them.
    pub(super) fn sample_cards(&mut self) {
        use libprep::graphics::{Card, Entry};
        let card = |vendor, name: &str| cards::Found { card: Card { vendor, device: 1, board: None, revision: 0 }, name: name.into() };
        let offer = |version: &str, bytes| Entry { id: String::new(), title: String::new(), system: 0, date: 0, bytes, version: version.into() };
        if let Some(r) = self.releases.get_mut(self.release).filter(|r| !release::newer(&r.tag, BEFORE)) {
            r.tag = "v0.8.0".into();
        }
        self.looked = true;
        self.cards = vec![
            Row { found: card(0x10de, "NVIDIA GeForce RTX 2060"), state: State::Offers(vec![offer("32.0.16.1088", 1_235_000_000)]), on: true },
            Row { found: card(0x8086, "Intel UHD Graphics 630"), state: State::Looking, on: false },
        ];
    }
}
