//! The brass console in the dome.
use super::*;
use crate::rules::observatory::*;

impl Draw<'_> {
    pub(super) fn observatory(&mut self, n: u16) {
        let w = &self.s.world;
        if !w.building(n).is_some_and(|b| b.kind == Kind::Observatory) { return; }
        let s = w.scope(n);
        let k = self.k;
        let a = self.window(706.0, 416.0, "Sternwarte", "Beobachtungsbuch");
        let box_at = |x: f32, y: f32, width: f32, height: f32| Area::new(a.x+x*k, a.y+y*k, width*k, height*k);
        let command = |action| Act::Do(Command::Telescope { building: n, action });
        let lamp = w.tracking(n);
        let at = s.target as usize;
        let note = if s.until > 0 { "Umbau" }
            else if !s.enabled { "Manuell gesperrt" }
            else if w.storm > 0 { "Sturm · Kuppel geschlossen" }
            else if !w.opened(n) { "Strom, Glas und Personal prüfen" }
            else if w.observation_card() == Some(false) { "Lochkarte sperrt die Beobachtung" }
            else if w.site != Site::Orbit && w.sun() > 0 { "Wartet auf die Nacht" }
            else if lamp { "Beobachtung läuft" }
            else if s.done(s.target) { "Auftrag abgeschlossen" }
            else { "Kurs bereits belegt" };

        // A cutaway of the gallery. The lens grows with the optics.
        let sky = box_at(0., 0., 230., 144.);
        self.p.fade(sky, [0.02, 0.07, 0.13, 1.0], [0.08, 0.23, 0.27, 1.0]);
        let pos = |x: f32, y: f32| [a.x+x*k, a.y+y*k];
        for i in 0..40 {
            let x = (i * 73 + 3) % 206 + 12;
            let y = (i * 29 + 7) % 92 + 9;
            self.p.dot(pos(x as f32, y as f32), (0.6 + (i%3) as f32 * 0.38)*k, INK);
        }
        for i in 0..=12 {
            let angle = i as f32 * 0.2617994;
            let arch = |r| pos(115. + 108. * cos(r),105. - 98. * sin(r));
            if i > 0 { self.p.line(arch(angle-0.2617994),arch(angle),2.*k,GOLD); }
            if i%3 == 0 { self.p.line(arch(angle),pos(115.,105.),k,[0.43,0.32,0.18,1.]); }
        }
        let level = s.level as f32;
        let beam = |t| pos(106.+t,82.-t*0.66);
        self.p.line(pos(106.,80.),pos(106.,119.),10.*k,PALE);
        self.p.line(pos(4.,120.),pos(226.,120.),4.*k,GOLD);
        self.p.line(beam(-40.),beam(40.+level*6.),(8.+level*4.)*k,[0.25,0.20,0.14,1.]);
        for t in [-32., 8., 28., 40.+level*6.] {
            let [x,y]=beam(t);
            let radius=(4.+level*2.)*k;
            self.p.line([x-radius*0.66,y-radius],[x+radius*0.66,y+radius],3.*k,GOLD);
        }
        if s.level >= 3 { self.p.gauge(pos(106.,87.),13.*k,s.seconds[at] as f32 / s.duration() as f32,false); }
        self.p.dot(beam(41.+level*6.), (2.+level)*k, [0.30,0.82,0.97,1.]);
        self.p.frame(sky,false);
        self.centered(Font::Small,box_at(0.,121.,230.,22.),GOLD,NAMES[s.level as usize-1]);

        self.text(Font::Text,a.x+244.*k,a.y,GOLD,"Beobachtungsplan");
        self.text(Font::Small,a.x+442.*k,a.y+3.*k,PALE,"Ziel wählen · Einträge im Buch");
        for i in 0..4 {
            let y = 28. + 30. * i as f32;
            let row = box_at(244.,y,178.,26.);
            if i < s.level as usize {
                self.button(row,command(SELECT+i as u8),at==i,TARGETS[i]);
                self.text(Font::Small,a.x+433.*k,a.y+(y+4.)*k,INK,&format!("{}",s.pages[i]));
                if s.done(i as u8) { self.text(Font::Small,a.x+484.*k,a.y+(y+4.)*k,GREEN,"erledigt"); }
                else if i == at { self.text(Font::Small,a.x+484.*k,a.y+(y+4.)*k,GOLD,&say!("noch {} s",s.remaining())); }
                if i == s.first as usize { self.text(Font::Small,a.x+606.*k,a.y+(y+4.)*k,PALE,"Vorrang"); }
            } else {
                self.centered(Font::Text,row,PALE,TARGETS[i]);
                self.text(Font::Small,a.x+433.*k,a.y+(y+4.)*k,PALE,&say!("ab Stufe {}", i+1));
            }
        }
        self.p.bar(box_at(0.,153.,230.,8.),s.seconds[at] as f32/s.duration() as f32,GOLD);
        self.text(Font::Small,a.x,a.y+166.*k,if lamp { GREEN } else { GOLD },note);
        if s.until > 0 {
            self.text(Font::Text,a.x+244.*k,a.y+161.*k,GOLD,&say!("Umbau noch {}",clock(s.until.saturating_sub(w.now))));
        } else if let Some((goods,time))=crate::rules::observatory::upgrade(s.level) {
            let mut x=a.x+244.*k;
            for &(g,count) in goods {
                x+=self.good(x,a.y+159.*k,g,count,if w.stock[g as usize]>=i32::from(count) { INK } else { RED },false);
            }
            self.button(box_at(491.,153.,210.,27.),command(UPGRADE),false,&say!("Ausbauen · {}",clock(time)));
            self.text(Font::Small,a.x+244.*k,a.y+186.*k,PALE,NAMES[s.level as usize]);
        } else {
            self.text(Font::Text,a.x+244.*k,a.y+162.*k,GREEN,if w.observatory.course { "Kurs bereit · Flugzeit 18 Minuten" } else { "Drei Minuten Nacht für einen Flugkurs" });
        }

        self.button(box_at(0.,211.,147.,27.),command(MANUAL),s.enabled,if s.enabled { "Freigegeben" } else { "Gesperrt" });
        self.button(box_at(152.,211.,132.,27.),command(REPEAT),s.repeat,if s.repeat { "Bei Bedarf" } else { "Einmal" });
        self.button(box_at(289.,211.,128.,27.),command(BLOCK),false,"Neu beginnen");
        self.button(box_at(422.,211.,130.,27.),command(PLAN),s.planner,"Planer (5)");
        self.button(box_at(557.,211.,144.,27.),command(NEXT),false,"Vorrang ändern");

        let card = match w.observation_card() { Some(true) => "Karte gibt frei", Some(false) => "Karte sperrt", None => "Handbetrieb" };
        self.button(box_at(0.,248.,147.,27.),Act::Open(Window::Cards(0)),false,card);
        let (have,need)=w.thinking();
        self.text(Font::Small,a.x+157.*k,a.y+254.*k,if have<need { RED } else { PALE },&say!("Rechenleistung: {} von {}",need,have));
        let mode = match w.observatory.mode { Mode::Off => "LOTSE aus", Mode::Ask => "LOTSE fragt", Mode::Act => "LOTSE handelt" };
        self.button(box_at(422.,248.,130.,27.),command(LOTSE),w.observatory.mode!=Mode::Off,mode);
        if w.observatory.mode==Mode::Ask && w.sky_proposal()==Some(n) {
            self.button(box_at(557.,248.,144.,27.),command(ACCEPT),false,"Kurs messen");
        }
        let tip = if s.planner && !w.planner_online() { "Zu wenig Rechenleistung. Die Lochkarte steuert das gewählte Ziel." }
            else if s.planner { "Alle 15 s prüft der Planer die Ziele ab dem Vorrang. LOTSE verteilt Kurse für 5 weitere Einheiten." }
            else { "Der Planer wechselt selbstständig die Ziele. Eine Lochkarte kann die Beobachtung nachts freigeben." };
        self.p.block(self.l,Font::Small,[a.x,a.y+285.*k],a.w,PALE,tip);
        self.text(Font::Text,a.x,a.y+332.*k,GOLD,&say!("Wetterstation · {} s Vorwarnzeit",w.storm_warning()/1000));
        self.text(Font::Small,a.x,a.y+360.*k,INK,&say!("Kuppelantrieb {} %",w.condition(n)));
        if w.island_warning() {
            if let Some((start,_,strength))=w.next_storm() {
                self.text(Font::Small,a.x+220.*k,a.y+360.*k,RED,&say!("Stärke {} in {}",strength,clock(start.saturating_sub(w.now))));
            }
        }
        if s.recorded>0 {
            self.text(Font::Small,a.x,a.y+385.*k,PALE,&say!("Letzter Eintrag vor {}",clock(w.now.saturating_sub(s.recorded))));
        }
    }
}
