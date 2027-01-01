//! The island newspaper, engraved into copper plates. The machine around them
//! is a model (`view::reader`), here the sheet is set and the buttons are laid.

use super::*;
use crate::rules::paper::{Issue, Report, Story};
use crate::rules::pleas::WISHES;
use crate::view::reader_drive::{turning, SEAT, UP};
use crate::view::letters::WHITE;
use crate::view::reader::{Marks, Reader};
use crate::view::reader_body::{NAME_SIZE, SHEET};
use crate::view::reader_type::{band_place, cut_place, gears_place, Face};

/// What lies deep in the plate, and deeper still on an extra edition.
const CUT: Color = [0.135, 0.062, 0.032, 0.95];
const FINE: Color = [0.20, 0.10, 0.055, 0.88];
const EXTRA: Color = [0.36, 0.045, 0.025, 0.96];
const COPPER: Color = [0.93, 0.66, 0.46, 1.0];
/// The names of the columns, which stand on the machine.
const COLUMNS: [&str; 3] = ["Handel", "Werkstatt", "Land und Leute"];

fn copy(report: Report, people: u32) -> (String, String, Kind) {
    let site = report.site.place().name;
    let (title, text, focus) = match report.story {
        Story::Dawn => ("Über den Dächern", say!("Auf unseren Inseln leben {} Menschen. Die Redaktion zählt weiter, bis die Morgenglocke läutet.", people), Kind::Heart),
        Story::Research(t) => ("Post aus dem Labor", say!("Die Forschung meldet einen Durchbruch. Neu im Werkbuch steht jetzt »{}«.", TOPICS[t as usize].name), Kind::Lab),
        Story::Colony => ("Die ersten Siedler sind da", say!("Die Überfahrt ist geglückt. Hier beginnt ein neues Kapitel unserer Inselgeschichte."), Kind::Heart),
        Story::Flight(Mission::Asteroid) => ("Fracht von den Sternen", say!("Die Mannschaft ist zurück. Im Lager am Startfeld liegen {} weitere Einheiten {} aus dem Asteroidengürtel.", 24, Good::Iridium.name()), Kind::Pad),
        Story::Flight(m) => ("Telegramm aus dem All", say!("Mission »{}« ist geglückt. Das Flugbuch verzeichnet die Ankunft.", m.plan().name), Kind::Pad),
        Story::Idea => ("Gute Ideen nach Feierabend", say!("Im Makerspace ist eine Erfindung reif. Unter Bewohner stehen die Entwürfe zur Wahl."), Kind::Makerspace),
        Story::Discovery => ("Land in Sicht!", say!("Das Forschungsschiff hat eine neue Insel gesichtet. Die Redaktion druckt ihre Lage auf der Inselkarte."), Kind::Heart),
        Story::Salvage(g, n) => ("Ein Schatz aus dem Wrack", say!("Die Suchmannschaft meldet ihren Fund. Geborgen wurden {} {}.", n, g.name()), Kind::Dock),
        Story::Ship(c) => ("Stapellauf im Wolkenmeer", say!("Von der Helling lief ein neues Luftschiff der Klasse »{}«.", Class::from(c).unwrap().design().name), Kind::Yard),
        Story::Gale(n) => ("Der Wind dreht auf", say!("Die Wetterwarte hat einen Sturm der Stärke {} angekündigt. Das Barometer zeigt den aktuellen Stand.", n), Kind::Heart),
        Story::Festival(what, from) => {
            let wish = &WISHES[what as usize];
            let mut line = say!("{} {} {} sind eingetroffen. Das Viertel feiert!", wish.count, wish.good.name(), wish.what);
            if from > 0 {
                line.push_str(&say!(" Siehe Anzeige Nr. {}.", from));
            }
            ("Ein Fest im Viertel", line, Kind::Heart)
        }
        Story::Output(g, n) => ("Die Schicht in Zahlen", say!("Gestern führte {} die Produktionsliste an. Insgesamt liefen {} Einheiten vom Band.", g.name(), n), Kind::Depot),
    };
    (String::from(words::t(title)), say!("{} · {}", site, text), focus)
}

/// Places in points of the sheet, from its left upper corner.
struct Sheet<'a> {
    p: &'a mut Plates,
    l: &'a Letters,
    k: f32,
}
impl Sheet<'_> {
    fn area(&self, x: f32, y: f32, w: f32, h: f32) -> Area {
        Area::new(x * self.k, y * self.k, w * self.k, h * self.k)
    }
    fn rule(&mut self, x: f32, y: f32, w: f32, h: f32, c: Color) {
        let a = self.area(x, y, w, h);
        self.p.press(a, WHITE, c);
    }
    fn picture(&mut self, x: f32, y: f32, w: f32, h: f32, uv: [f32; 4], c: Color) {
        let a = self.area(x, y, w, h);
        self.p.press(a, uv, c);
    }
    fn wide(&self, face: Face, size: f32, text: &str) -> f32 {
        self.l.case.wide(face, text) * size
    }
    fn high(&self, face: Face, size: f32) -> f32 {
        self.l.case.height(face) * size
    }
    fn line(&mut self, face: Face, size: f32, x: f32, y: f32, c: Color, text: &str) {
        self.p.set(self.l, face, [x * self.k, y * self.k], self.k * size, c, text);
    }
    /// In the middle of `x` and `w`, smaller if there is no room.
    fn middle(&mut self, face: Face, size: f32, [x, y, w]: [f32; 3], c: Color, text: &str) {
        let size = size.min(w / self.wide(face, 1.0, text).max(1.0));
        self.line(face, size, x + (w - self.wide(face, size, text)) * 0.5, y, c, text);
    }
    /// A column with even edges, as a newspaper has it. Returns its height.
    fn column(&mut self, size: f32, at: [f32; 3], c: Color, text: &str) -> f32 {
        self.flow(size, at, Some(c), text)
    }
    /// The same as large as it fits into this height.
    fn fitted(&mut self, [x, y, w, h]: [f32; 4], c: Color, text: &str) -> f32 {
        let size = (0..=12).map(|n| 1.04 - 0.03 * n as f32).find(|k| self.flow(*k, [x, y, w], None, text) <= h).unwrap_or(0.68);
        self.column(size, [x, y, w], c, text)
    }
    /// Without a colour it is only measured.
    fn flow(&mut self, size: f32, [x, y, w]: [f32; 3], c: Option<Color>, text: &str) -> f32 {
        let (high, gap) = (self.high(Face::Body, size) * 0.96, self.wide(Face::Body, size, " "));
        let mut down = 0.0;
        for paragraph in text.lines() {
            let words: Vec<&str> = paragraph.split(' ').collect();
            let mut first = 0;
            while first < words.len() {
                let (mut n, mut all) = (first, 0.0);
                while n < words.len() {
                    let more = self.wide(Face::Body, size, words[n]);
                    if n > first && all + gap * (n - first) as f32 + more > w {
                        break;
                    }
                    all += more;
                    n += 1;
                }
                let holes = (n - first - 1) as f32;
                let wide = if n < words.len() && holes > 0.0 { ((w - all) / holes).min(gap * 2.6) } else { gap };
                let mut at = x;
                for word in &words[first..n] {
                    if let Some(c) = c {
                        self.line(Face::Body, size, at, y + down, c, word);
                    }
                    at += self.wide(Face::Body, size, word) + wide;
                }
                down += high;
                first = n;
            }
        }
        down
    }
    /// Lines in the middle, for headlines. Returns their height.
    fn headline(&mut self, size: f32, [x, y, w]: [f32; 3], c: Color, text: &str) -> f32 {
        let high = self.high(Face::Head, size) * 0.86;
        let (mut down, mut line) = (0.0, String::new());
        for word in text.split(' ') {
            let mut longer = line.clone();
            if !longer.is_empty() {
                longer.push(' ');
            }
            longer.push_str(word);
            if !line.is_empty() && self.wide(Face::Head, size, &longer) > w {
                self.middle(Face::Head, size, [x, y + down, w], c, &line);
                down += high;
                line = String::from(word);
            } else {
                line = longer;
            }
        }
        self.middle(Face::Head, size, [x, y + down, w], c, &line);
        down + high
    }
    /// A small title between two lines. Returns where the text below begins.
    fn title(&mut self, [x, y, w]: [f32; 3], c: Color, text: &str) -> f32 {
        self.middle(Face::Head, 0.68, [x, y, w], c, &text.to_uppercase());
        let low = y + self.high(Face::Head, 0.68) + 1.0;
        self.rule(x + w * 0.25, low, w * 0.5, 0.9, c);
        self.rule(x + w * 0.5 - 2.5, low - 2.0, 5.0, 5.0, c);
        low + 5.0
    }
}

impl Draw<'_> {
    fn sheet(&mut self) -> Sheet<'_> {
        Sheet { k: self.k, l: self.l, p: self.p }
    }

    /// Words in a cut frame that lead somewhere.
    fn press_link(&mut self, r: &Reader, [x, y, w, h]: [f32; 4], act: Act, text: &str) {
        let mut s = self.sheet();
        let a = s.area(x, y, w, h);
        let hot = a.has(r.local(self.s.mouse));
        s = self.sheet();
        if hot {
            s.rule(x, y, w, h, CUT);
        } else {
            for (d, t) in [(0.0, 1.3), (2.6, 0.6)] {
                s.rule(x + d, y + d, w - 2.0 * d, t, CUT);
                s.rule(x + d, y + h - d - t, w - 2.0 * d, t, CUT);
                s.rule(x + d, y + d, t, h - 2.0 * d, CUT);
                s.rule(x + w - d - t, y + d, t, h - 2.0 * d, CUT);
            }
        }
        let high = s.high(Face::Head, 0.58);
        s.middle(Face::Head, 0.58, [x + 6.0, y + (h - high) * 0.5, w - 12.0], if hot { COPPER } else { CUT }, words::t(text));
        self.spots.push((a, act));
    }

    /// Frame, title and lines between the columns.
    fn masthead(&mut self, i: &Issue, mast: &str) {
        let [w, h] = SHEET;
        let c = if i.extra { EXTRA } else { CUT };
        let mut s = self.sheet();
        for (d, t) in [(9.0, 2.0), (13.0, 0.8)] {
            s.rule(d, d, w - 2.0 * d, t, FINE);
            s.rule(d, h - d - t, w - 2.0 * d, t, FINE);
            s.rule(d, d, t, h - 2.0 * d, FINE);
            s.rule(w - d - t, d, t, h - 2.0 * d, FINE);
        }
        let [u0, v0, u1, v1] = gears_place();
        s.picture(15.0, h - 110.0, 94.0, 94.0, [u1, v0, u0, v1], FINE);
        s.picture(w - 109.0, h - 110.0, 94.0, 94.0, [u0, v0, u1, v1], FINE);
        let title = mast.to_uppercase();
        let size = (430.0 / s.wide(Face::Mast, 1.0, &title).max(1.0)).min(1.08);
        let (wide, high) = (s.wide(Face::Mast, size, &title), s.high(Face::Mast, size));
        let (x, y) = ((w - wide) * 0.5, 38.5 - high * 0.5);
        s.line(Face::Mast, size, x, y, c, &title);
        // Scrolls fill what the title leaves.
        let room = x - 30.0;
        if room > 30.0 {
            let [a, b, d, e] = band_place();
            let part = (d - a) * (room / 210.0).min(1.0);
            s.picture(20.0, 30.0, room, 16.5, [a, b, a + part, e], FINE);
            s.picture(w - 20.0 - room, 30.0, room, 16.5, [a + part, b, a, e], FINE);
        }
        for (y, t) in [(61.0, 1.6), (64.2, 0.7), (80.0, 0.7), (82.4, 1.6)] {
            s.rule(20.0, y, w - 40.0, t, FINE);
        }
        let y = 72.2 - s.high(Face::Body, 0.72) * 0.5;
        s.line(Face::Body, 0.72, 24.0, y, CUT, &say!("Tag {}", i.day));
        let edition = if i.number == 0 { String::from(words::t("Probedruck")) } else { say!("Nr. {}", i.number) };
        let wide = s.wide(Face::Body, 0.72, &edition);
        s.line(Face::Body, 0.72, w - 24.0 - wide, y, CUT, &edition);
        let y = 72.2 - s.high(Face::Head, 0.52) * 0.5;
        s.middle(Face::Head, 0.52, [100.0, y, w - 200.0], c, words::t(if i.extra { "EXTRABLATT" } else { "MORGENAUSGABE" }));
        for x in [180.0, 419.0] {
            s.rule(x, 91.0, 0.9, 236.0, FINE);
        }
    }

    pub(super) fn paper(&mut self) {
        let k = self.k;
        let w = &self.s.world;
        let news = &w.paper;
        let count = news.issues().count();
        let press = &self.s.press;
        let (elapsed, direction, old, before) = press.turn.map_or((9.0, 1, 0, 0), |(start, d, old, column)| (self.s.clock - start, d, old, column));
        let turn = press.grip.map_or(turning(elapsed) * f32::from(direction), |y| ((self.s.mouse[1] - y) / (340.0 * k)).clamp(-0.14, 0.14));
        self.spots.push((Area::new(0.0, 0.0, self.width(), self.p.size[1]), Act::Nothing));
        let mut r = Reader::new(self.p, turn, elapsed, press.yaw, press.pitch);
        r.clock = self.s.clock;

        // While the old plate goes up it still shows what it did.
        let high = self.p.size[1];
        let current = self.pages(Area::new(0.0, high - 46.0 * k, self.width() - 14.0 * k, 35.0 * k), count);
        let lifting = elapsed < UP;
        let page = if lifting { old } else { current };
        let column = if lifting { before } else { news.column } as usize % 3;
        r.column = column as u8;
        let bootstrap = Issue { day: (w.now / weather::DAY + 1) as u32, people: w.settlers(1), ..Issue::default() };
        let i = news.issues().nth(page).unwrap_or(&bootstrap);
        let ad = if page == 0 { w.paper_ad().or(i.ad) } else { i.ad };
        let lead = i.lead.unwrap_or(Report { site: Site::Home, story: Story::Dawn });
        let (title, body, focus) = copy(lead, i.people);
        r.number = i.number;
        r.cut = (focus, matches!(lead.story, Story::Flight(_)));

        let since = self.p.v.len();
        let printed = if page == 0 { &news.name } else { &i.mast };
        let mast = String::from(if printed.is_empty() { words::t("Der Wolkenbote") } else { printed.as_str() });
        self.masthead(i, &mast);
        let fixed = self.spots.len();
        let a = self.sheet().area(90.0, 12.0, 420.0, 48.0);
        self.spots.push((a, Act::PaperTitle));

        // The story of the day in the middle, below its picture.
        let mut s = self.sheet();
        s.picture(190.0, 91.0, 220.0, 147.0, cut_place(), CUT);
        let lens = s.area(190.0, 240.0, 220.0, 158.0);
        let mut y = 242.0;
        y += s.headline(0.84, [188.0, y, 224.0], if i.extra { EXTRA } else { CUT }, &title.to_uppercase()) + 5.0;
        s.fitted([192.0, y, 216.0, 394.0 - y], CUT, &body);
        let scene = s.area(190.0, 91.0, 220.0, 147.0);
        self.spots.push((lens, Act::PaperLens(0)));
        self.spots.push((scene, Act::PaperScene(lead.site, focus)));
        self.press_link(&r, [225.0, 399.0, 150.0, 21.0], Act::PaperScene(lead.site, focus), "Zum Schauplatz");

        // Left: who asks for something, below it the figures of the day.
        let mut s = self.sheet();
        let lens = s.area(20.0, 90.0, 155.0, 130.0);
        let y = s.title([22.0, 89.0, 150.0], CUT, words::t(if page == 0 && ad != i.ad { "EILANZEIGE" } else { "KLEINANZEIGE" }));
        let mut link = None;
        let end = if let Some(ad) = ad {
            let wish = ad.plea.wish();
            let line = say!("{} sucht {} {} {}.", ad.site.place().name, wish.count, wish.good.name(), wish.what);
            let y = y + s.fitted([22.0, y, 150.0, 80.0], CUT, &line) + 4.0;
            if w.paper_plea(ad.site) == Some(ad.plea) {
                link = Some(([30.0, y, 134.0, 21.0], ad));
            } else {
                s.middle(Face::Body, 0.80, [22.0, y, 150.0], FINE, words::t("Anzeige beendet"));
            }
            y + 24.0
        } else {
            y + s.fitted([22.0, y, 150.0, 96.0], CUT, words::t("Heute keine Gesuche. Ab 30 Bewohnern inserieren hier die ersten Familien."))
        };
        let y = s.title([22.0, end.max(206.0) + 5.0, 150.0], CUT, words::t("Inselchronik"));
        s.fitted([22.0, y, 150.0, 326.0 - y], CUT, &say!("{} Bewohner auf allen Inseln. Seit gestern hat sich ihre Zahl um {} geändert.", i.people, i.change));
        self.spots.push((lens, Act::PaperLens(1)));
        if let Some((a, ad)) = link {
            self.press_link(&r, a, Act::PaperHouse(ad), "Zum Wohnhaus");
        }

        // Right: the column that was ordered, below it the issue before.
        let text = match column {
            0 if !i.market.is_empty() => {
                let mut list = String::new();
                for &(g, value) in &i.market {
                    list.push_str(&say!("{} · {} Kronen", g.name(), value));
                    list.push('\n');
                }
                list
            }
            0 => String::from(words::t("Kein Verkauf am Hafen. Lege im Handel fest, was die Luftschiffe mitnehmen dürfen.")),
            1 => i.second.map_or_else(|| String::from(words::t("Druckfehlerteufel: Gestern hielten wir den Mond für eine neue Insel.")), |r| copy(r, i.people).1),
            _ => copy(Report { site: Site::Home, story: Story::Dawn }, i.people).1,
        };
        let mut s = self.sheet();
        let lens = s.area(425.0, 90.0, 155.0, 236.0);
        let y = s.title([428.0, 89.0, 150.0], CUT, words::t(COLUMNS[column]));
        let last = news.issues().nth(page + 1).and_then(|i| i.lead.map(|l| (i, l)));
        let end = y + s.fitted([428.0, y, 150.0, if last.is_some() { 126.0 } else { 220.0 }], CUT, &text);
        if let Some(last) = last {
            let y = s.title([428.0, end.max(206.0) + 5.0, 150.0], CUT, words::t("Zuletzt"));
            s.fitted([428.0, y, 150.0, 326.0 - y], CUT, &say!("Nr. {}: {}", last.0.number, copy(last.1, last.0.people).0));
        }
        self.spots.push((lens, Act::PaperLens(2)));

        if elapsed < SEAT {
            self.spots.truncate(fixed);
        } else if let Some(n) = press.lens {
            let a = r.bed;
            let inside = |at: f32, from: f32, long: f32| (from + long * at).clamp(from + 59.0 * k, from + long - 59.0 * k);
            let center = [inside(press.focus[0], a.x, a.w), inside(press.focus[1], a.y, a.h)];
            self.p.reader = Some(r);
            super::press_lens::lens(self, a, since, center, ((self.s.clock - press.swing) / 0.25).clamp(0.0, 1.0));
            r.glass = self.p.reader.and_then(|r| r.glass);
            self.spots.push((Area::new(center[0] - 86.0 * k, center[1] - 86.0 * k, 172.0 * k, 172.0 * k), Act::PaperLens(n)));
        }
        for (n, (spot, _)) in self.spots.iter_mut().enumerate().skip(fixed) {
            self.p.paper_hits.push((n, *spot));
            *spot = r.bounds(*spot);
        }
        r.first = since;
        r.end = self.p.v.len();
        self.p.reader = Some(r);
        self.machine(&r, i.number);

        // Around the machine only what has no place on it.
        let y = high - 38.0 * k;
        self.button(Area::new(self.width() - 46.0 * k, 12.0 * k, 34.0 * k, 27.0 * k), Act::Close, false, "X");
        self.button(Area::new(14.0 * k, y, 122.0 * k, 27.0 * k), Act::PaperTitle, false, "Titel ändern");
        self.button(Area::new(142.0 * k, y, 104.0 * k, 27.0 * k), Act::Open(Window::Homes), false, "Bewohner");
        let name = if !news.press_on {
            "Presse aus"
        } else if !w.paper_workshop() {
            "Makerspace fehlt"
        } else if w.stock_of(0)[Good::Cloth as usize] < 1 {
            "Kleidung fehlt"
        } else {
            "Presse an"
        };
        let switch = Area::new(252.0 * k, y, 138.0 * k, 27.0 * k);
        self.button(switch, Act::PaperPress, news.press_on, name);
        if self.hot(switch) {
            let text = say!("{} Ausgaben verteilt. Der Makerspace auf der Heimatinsel verbraucht eine Kleidung je Morgen und meldet offene Gesuche.", news.delivered);
            self.late = Some((14.0 * k, y - 36.0 * k, text));
        }
    }

    /// Crank, tubes and the names on brass.
    fn machine(&mut self, r: &Reader, number: u32) {
        let k = self.k;
        let crank = r.crank();
        self.spots.push((crank, Act::PaperCrank));
        if self.hot(crank) {
            let hint = words::t("Kurbel ziehen - oben zurück, unten weiter");
            let x = (crank.x + crank.w - self.l.width(Font::Text, hint) - 24.0 * k).max(0.0);
            self.late = Some((x, crank.y + crank.h, String::from(hint)));
        }
        let ink = [0.16, 0.085, 0.035, 0.96];
        let case = &self.l.case;
        let issue = if number == 0 { String::from(words::t("Probedruck")) } else { say!("Ausgabe {}", number) };
        let mut marks = Marks::default();
        marks.text(case, Face::Head, &Marks::issue(), 0.78, 168.0, ink, &issue.to_uppercase());
        for (n, name) in COLUMNS.into_iter().enumerate() {
            marks.text(case, Face::Head, &Marks::name(n), 0.70, NAME_SIZE[0] - 26.0, ink, &words::t(name).to_uppercase());
            for a in [r.bulb(n), r.tab(n)] {
                self.spots.push((a, Act::PaperColumn(n as u8)));
            }
        }
        self.p.marks = marks;
    }
}
