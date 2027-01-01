//! The Wolkenbote rotary reader. Only the engraved insert rotates around the top axle.

use super::*;
use crate::rules::paper::{Issue, Report, Story};
use crate::rules::pleas::WISHES;

const BLACK: Color = [0.995, 0.86, 0.61, 1.0];
const RUST: Color = [0.50, 0.92, 0.92, 1.0];
const BROWN: Color = [0.87, 0.65, 0.39, 1.0];
const IVORY: Color = [0.11, 0.065, 0.05, 1.0];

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

impl Draw<'_> {
    /// Ink from a little engraved block. The balloon is hatched with ribs.
    fn engraving(&mut self, a: Area, space: bool) {
        let point = |x: f32, y: f32| [a.x + a.w * x, a.y + a.h * y];
        let k = self.k;
        self.p.fill(a, BLACK);
        self.p.fill(a.inner(2.0 * k), IVORY);
        for j in 0..16 {
            let y = 0.08 + j as f32 * 0.053;
            self.p.line(point(0.04, y), point(0.96, y), k * 0.55, BROWN);
        }
        self.p.dot(point(0.76, 0.27), a.h * 0.16, RUST);
        for i in 0..9 {
            let x = 0.05 + i as f32 * 0.105;
            let y = [0.80, 0.69, 0.77, 0.73][i % 4];
            self.p.fill(Area::new(a.x + a.w * x, a.y + a.h * y, a.w * 0.095, a.h * (0.95 - y)), BLACK);
            self.p.line(point(x + 0.04, y), point(x + 0.04, y - 0.07), 3.0 * k, BLACK);
            self.p.line(point(x + 0.03, y + 0.08), point(x + 0.06, y + 0.08), 2.0 * k, IVORY);
        }
        if space {
            self.p.line(point(0.30, 0.72), point(0.57, 0.23), 11.0 * k, BLACK);
            self.p.line(point(0.32, 0.66), point(0.55, 0.24), 2.0 * k, IVORY);
            self.p.line(point(0.26, 0.78), point(0.37, 0.58), 4.0 * k, RUST);
        } else {
            for i in 0..23 {
                let f = (i as f32 - 11.0) / 11.0;
                let r = crate::math::sqrt(1.0 - f * f);
                let x = 0.43 + f * 0.32;
                self.p.line(point(x, 0.36 - 0.19 * r), point(x, 0.36 + 0.19 * r), a.w * 0.031, BLACK);
            }
            for i in -1..2 {
                let middle = 0.36 + i as f32 * 0.09;
                self.p.line(point(0.19, 0.36), point(0.43, middle), k, IVORY);
                self.p.line(point(0.43, middle), point(0.68, 0.36), k, IVORY);
            }
            self.p.line(point(0.34, 0.57), point(0.51, 0.57), 4.0 * k, BLACK);
        }
    }

    fn press_link(&mut self, a: Area, act: Act, text: &str, on: bool) {
        let hot = self.p.reader.is_some_and(|r|a.has(r.local(self.s.mouse)));
        let c = if hot { BLACK } else if on { RUST } else { BROWN };
        self.p.fill(a, c);
        self.p.fade(a.inner(self.k), [0.28,0.17,0.1,1.0], IVORY);
        if on || hot { self.p.fill(a.inner(2.0*self.k), c); }
        self.centered(Font::Text, a, if on || hot { IVORY } else { BLACK }, text);
        self.spots.push((a, act));
    }

    pub(super) fn paper(&mut self) {
        let k = self.k;
        let w = &self.s.world;
        let news = &w.paper;
        let mut issues = news.issues();
        let count = news.issues().count();
        let press = &self.s.press;
        let (elapsed, direction, old, prev) = press.turn.map_or((1.0, 1, 0, 0),
            |(start, d, old, prev)| (self.s.clock - start, d, old, prev));
        let turn = press.grip.map_or((elapsed * 2.0).min(1.0) * direction as f32,
            |y| ((self.s.mouse[1] - y) / (340.0*k)).clamp(-0.14, 0.14));
        let base = Area::new(floor((self.width()-740.0*k)*0.5), floor((self.p.size[1]-482.0*k)*0.5), 740.0*k, 418.0*k);
        let veil = Area::new(0.0, 0.0, self.width(), self.p.size[1]);
        self.p.fade(veil, [0.24,0.157,0.10,1.], [0.045,0.028,0.025,1.]);
        for j in 0..9 {
            let y=veil.h*j as f32/8.;
            self.p.fade(Area::new(0.,y,veil.w,veil.h/8.),[0.025,0.012,0.008,0.5],[0.40,0.20,0.075,0.14]);
            self.p.fill(Area::new(0.,y,veil.w,k),[0.08,0.045,0.025,1.]);
        }
        // End grain, desk seams and the plinth's soft contact shadow.
        for j in 0..320 {
            let f=j as f32;
            let strength=0.016+0.013*sin(1.59*f);
            let y=veil.h*f/320.;
            self.p.line([0.,y],[veil.w,y+sin(0.25*f)*3.*k],k,[0.96,0.63,0.28,strength]);
        }
        for j in 0..18 {
            let d=j as f32*k;
            self.p.fill(Area::new(base.x-d,base.y+26.*k-d,base.w+2.*d,base.h-22.*k+2.*d),[0.,0.,0.,0.037]);
        }
        self.spots.push((veil, Act::Nothing));
        let a = Area::new(base.x+55.0*k, base.y+24.0*k, base.w-118.0*k, base.h-48.0*k);
        let foot = Area::new(base.x, base.y+base.h+18.*k, base.w, 46.0*k);
        self.p.iron(foot);
        self.p.frame(foot, false);
        let current = self.pages(Area::new(a.x, foot.y, a.w, 35.0*k), count);
        let page = if elapsed < 0.15 { old } else { current };
        let column = if elapsed < 0.15 { prev } else { news.column };
        let mut reader=crate::view::reader::Reader::new(self.p,a,turn,elapsed,press.yaw,press.pitch);
        self.p.reader=Some(reader);
        let [cx,cy]=reader.screen([346.,0.,24.]);
        let crank=Area::new((cx-36.*k).clamp(0.,self.width()-72.*k),cy-44.*k,72.*k,88.*k);
        self.spots.push((crank, Act::PaperCrank));
        if self.hot(crank) {
            let hint = words::t("Kurbel ziehen - oben zurück, unten weiter");
            self.late = Some(((crank.x + crank.w - self.l.width(Font::Text, hint) - 24.0*k).max(0.), crank.y+crank.h,String::from(hint)));
        }
        self.button(Area::new(foot.x+foot.w-48.0*k,foot.y+9.0*k,34.0*k,27.0*k),Act::Close,false,"X");
        let since = self.p.v.len();
        let fixed_spots = self.spots.len();
        let bootstrap = Issue { day: (w.now / weather::DAY + 1) as u32, people: w.settlers(1), ..Issue::default() };
        let i = issues.nth(page).unwrap_or(&bootstrap);
        let ad = if page == 0 { w.paper_ad().or(i.ad) } else { i.ad };
        let lead = i.lead.unwrap_or(Report { site: Site::Home, story: Story::Dawn });
        let (title, body, focus) = copy(lead, i.people);
        let area = |x: f32, y: f32, width: f32, height: f32| Area::new(a.x + x*k, a.y + y*k, width*k, height*k);
        let b = a.w / k;
        self.p.fade(a, [0.27,0.15,0.085,0.24], [0.115,0.065,0.047,0.26]);
        self.p.fade(a.inner(4.0*k), [0.105,0.074,0.062,0.72], [0.22,0.117,0.076,0.65]);
        for j in 0..180 {
            let shine = (j * 71 % 29) as f32 * 0.0016;
            self.p.fill(area(5.0,5.0+2.0*j as f32,b-10.0,0.7), [1.0,0.7,0.38,shine]);
        }
        for x in [4.0,b-5.0] {
            self.p.fill(area(x,4.0,1.0,362.0),BROWN);
        }
        for y in [4.0,365.0] {
            self.p.fill(area(4.0,y,b-8.0,1.0),BROWN);
        }
        let dark = if i.extra { RUST } else { BLACK };
        let title_area = area(10.0, 9.0, b - 20.0, 28.0);
        let printed = if page == 0 { &news.name } else { &i.mast };
        let mast = if printed.is_empty() { words::t("Der Wolkenbote") } else { printed };
        self.centered(Font::Title, area(10.0,10.0,b-20.0,28.0), [0.03,0.016,0.01,1.0], mast);
        self.centered(Font::Title, title_area, dark, mast);
        let gap = (b-self.l.width(Font::Title,mast)/k)*0.5-12.0;
        if gap > 110.0 {
            for x in [92.0,b-gap] {
                self.p.fill(area(x,22.0,gap-92.0,1.0),BROWN);
                self.p.dot([a.x+(x+(gap-92.0)*0.5)*k,a.y+22.5*k],3.0*k,GOLD);
            }
        }
        self.spots.push((title_area, Act::PaperTitle));
        self.text(Font::Small, a.x + 14.0*k, a.y + 14.0*k, BROWN, &say!("Tag {}", i.day));
        let edition = if i.number == 0 { String::from(words::t("Probedruck")) } else { say!("Nr. {}", i.number) };
        self.centered(Font::Small, area(b - 103.0, 7.0, 96.0, 28.0), dark, &edition);
        for y in [39.0, 42.0, 194.0, 329.0] {
            self.p.fill(area(12.0, y, b - 24.0, 1.0), dark);
        }
        self.engraving(area(14.0, 55.0, 136.0, 126.0), matches!(lead.story, Story::Flight(_)));
        let masthead = if i.extra { "EXTRABLATT" } else { "MORGENAUSGABE" };
        self.text(Font::Small, a.x + 165.0*k, a.y + 52.0*k, RUST, masthead);
        let headline = self.p.v.len();
        self.text(Font::Title, a.x + 165.0*k, a.y + 74.0*k, GOLD, &title);
        if elapsed < 0.46 {
            // Stagger the letters as the fallboard catches on successive teeth.
            let height = self.p.size[1];
            let axis = 1.0 - 2.0*(a.y+85.0*k)/height;
            for (j, glyph) in self.p.v[headline..].chunks_exact_mut(6*FLAT).enumerate() {
                let t = (elapsed - 0.15 - j.min(32) as f32 * 0.004).clamp(0.0,0.18);
                let f = cos(t*34.906586).abs();
                for v in glyph.chunks_exact_mut(FLAT) { v[1] = axis+(v[1]-axis)*f; }
            }
        }
        self.spots.push((area(160.0,48.0,b-170.0,105.0), Act::PaperLens(0)));
        self.p.block(self.l, Font::Text, [a.x + 165.0*k, a.y + 101.0*k], (b - 180.0)*k, BLACK, &body);
        self.press_link(area(165.0, 156.0, 141.0, 25.0), Act::PaperScene(lead.site, focus), "Zum Schauplatz", false);
        self.spots.push((area(14.0, 55.0, 136.0, 126.0), Act::PaperScene(lead.site, focus)));

        let half = b / 2.0;
        self.p.fill(area(half, 201.0, 1.0, 120.0), BROWN);
        let ad_title = if page == 0 && ad != i.ad { "EILANZEIGE" } else { "KLEINANZEIGE" };
        let left = area(15.0, 204.0, half - 29.0, 115.0);
        self.spots.push((area(15.0,204.0,half-29.0,84.0),Act::PaperLens(1)));
        self.text(Font::Small, left.x, left.y, RUST, ad_title);
        if let Some(ad) = ad {
            let wish = ad.plea.wish();
            let line = say!("{} sucht {} {} {}.", ad.site.place().name, wish.count, wish.good.name(), wish.what);
            self.p.block(self.l, Font::Text, [left.x, left.y + 21.0*k], left.w, BLACK, &line);
            if w.paper_plea(ad.site) == Some(ad.plea) {
                self.press_link(area(15.0, 290.0, 165.0, 26.0), Act::PaperHouse(ad), "Zum Wohnhaus", true);
            } else {
                self.text(Font::Text, left.x, left.y + 86.0*k, BROWN, "Anzeige beendet");
            }
        } else {
            self.p.block(self.l, Font::Text, [left.x, left.y + 21.0*k], left.w, BLACK,
                "Heute keine Gesuche. Ab 30 Bewohnern inserieren hier die ersten Familien.");
        }
        let right = area(half + 14.0, 204.0, half - 29.0, 115.0);
        self.spots.push((right,Act::PaperLens(2)));
        let names = ["Handel", "Werkstatt", "Land und Leute"];
        self.text(Font::Small, right.x, right.y, RUST, names[column as usize]);
        let body = match column {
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
            _ => say!("{} Bewohner auf allen Inseln. Seit gestern hat sich ihre Zahl um {} geändert.", i.people, i.change),
        };
        let mut y = right.y + 21.0*k;
        for paragraph in body.lines() {
            y += self.p.block(self.l, Font::Text, [right.x, y], right.w, BLACK, paragraph);
        }
        for (n, label) in names.into_iter().enumerate() {
            let wide = (b - 32.0) / 3.0;
            self.press_link(area(12.0 + (wide + 4.0) * n as f32, 336.0, wide, 24.0), Act::PaperColumn(n as u8), label, column == n as u8);
        }
        if elapsed < 0.33 {
            self.spots.truncate(fixed_spots);
        } else if let Some(n) = press.lens {
            let focus=[a.x+a.w*press.focus[0],a.y+a.h*press.focus[1]];
            let center = [focus[0].clamp(a.x+59.0*k,a.x+a.w-59.0*k),
                          focus[1].clamp(a.y+59.0*k,a.y+a.h-59.0*k)];
            super::press_lens::lens(self,a,since,center,((self.s.clock-press.swing)/0.25).clamp(0.0,1.0));
            self.spots.push((Area::new(center[0]-86.0*k,center[1]-86.0*k,172.0*k,172.0*k),Act::PaperLens(n)));
        }
        for (i,(spot,_)) in self.spots.iter_mut().enumerate().skip(fixed_spots) {
            self.p.paper_hits.push((i,*spot));
            *spot=reader.bounds(*spot);
        }
        reader.glass=self.p.reader.and_then(|r|r.glass);
        reader.first=since;
        reader.end=self.p.v.len();
        self.p.reader=Some(reader);
        super::press_frame::vent(self.p,reader.screen([368.,164.5,13.1]),turn.abs());
        self.button(area(0.0, 422.0, 136.0, 26.0), Act::PaperTitle, false, "Titel ändern");
        let press = if !news.press_on {
            "Presse aus"
        } else if !w.paper_workshop() {
            "Makerspace fehlt"
        } else if w.stock_of(0)[Good::Cloth as usize] < 1 {
            "Kleidung fehlt"
        } else {
            "Presse an"
        };
        let switch = area(276.0, 422.0, 145.0, 26.0);
        self.button(switch, Act::PaperPress, news.press_on, press);
        if self.hot(switch) {
            let text = say!("{} Ausgaben verteilt. Der Makerspace auf der Heimatinsel verbraucht eine Kleidung je Morgen und meldet offene Gesuche.", news.delivered);
            self.late = Some((a.x, a.y + 330.0*k, text));
        }
        self.button(area(144.0, 422.0, 127.0, 26.0), Act::Open(Window::Homes), false, "Bewohner");
    }
}
