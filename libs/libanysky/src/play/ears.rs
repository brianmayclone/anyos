//! What is to be heard from where the camera is.

use super::act::Act;
use super::session::Session;
use super::settings::Setting;
use crate::rules::island::{place, Ground};
use crate::rules::sites::Site;
use crate::rules::world::Note;
use crate::rules::{Command, Kind};
use crate::sound::{Effect, Scene, Spot, Tune};

/// Seconds between two looks around.
const EVERY: f32 = 0.3;

fn tune(site: Site) -> Tune {
    match site {
        Site::Home => Tune::Home,
        Site::Spring => Tune::Spring,
        Site::Glass => Tune::Glass,
        Site::Storm => Tune::Storm,
        Site::Growth => Tune::Growth,
        Site::Archive => Tune::Archive,
        Site::Launch => Tune::Launch,
        Site::Orbit => Tune::Orbit,
        Site::Wreck => Tune::Wreck,
    }
}

/// What one hears inside a building.
pub fn spot(kind: Kind) -> Spot {
    match kind {
        Kind::Heart => Spot::Heart,
        Kind::Depot => Spot::Depot,
        Kind::Dock => Spot::Dock,
        Kind::House | Kind::School | Kind::Kindergarten | Kind::Playground | Kind::Practice | Kind::Hospital | Kind::GuardPost => Spot::Home,
        Kind::Condenser | Kind::Pump | Kind::BeamPump | Kind::Weir => Spot::Water,
        Kind::WaterWheel | Kind::Screw => Spot::Wheel,
        Kind::Tank | Kind::Composter | Kind::Pharmacy | Kind::FuelShop => Spot::Bubbles,
        Kind::Kitchen => Spot::Kitchen,
        Kind::Bakery => Spot::Bakery,
        Kind::Press | Kind::Printworks => Spot::Press,
        Kind::Catcher | Kind::Sorter | Kind::Salvage | Kind::Grabber | Kind::Crusher | Kind::WasteYard => Spot::Scrap,
        Kind::Foundry | Kind::GlassWorks | Kind::CrystalOven => Spot::Furnace,
        Kind::WastePlant => Spot::Furnace,
        Kind::GearShop | Kind::HullShop | Kind::RepairShop => Spot::Shop,
        Kind::Weaver | Kind::SuitShop => Spot::Loom,
        Kind::Smith => Spot::Smith,
        Kind::Boiler | Kind::ElectricBoiler | Kind::Lifter | Kind::SteamTank => Spot::Boiler,
        Kind::Turbine => Spot::Turbine,
        Kind::Wind => Spot::Mill,
        Kind::Solar | Kind::Battery | Kind::DustTrap => Spot::Spark,
        Kind::TubeShop | Kind::CoreShop => Spot::Bench,
        Kind::RadioShop => Spot::Radio,
        Kind::SynthHall => Spot::Synths,
        Kind::Lab => Spot::Lab,
        Kind::Station => Spot::Station,
        Kind::Paver | Kind::TractorYard | Kind::BusYard | Kind::TipperShed | Kind::Ambulance | Kind::Precinct | Kind::Digger | Kind::Miller | Kind::Dredger => Spot::Engine,
        Kind::Acre => Spot::Field,
        Kind::Greenhouse => Spot::Garden,
        Kind::Drones => Spot::Drones,
        Kind::Yard => Spot::Yard,
        Kind::Computer => Spot::Relays,
        Kind::Puncher | Kind::Reader | Kind::SmallReader => Spot::Cards,
        Kind::Pad => Spot::Pad,
        Kind::Radiator => Spot::Frost,
        Kind::Fusion => Spot::Fusion,
        Kind::Tavern => Spot::Tavern,
        Kind::Bath => Spot::Bath,
        Kind::Makerspace => Spot::Makers,
        Kind::Cinema => Spot::Cinema,
        Kind::Observatory => Spot::Stars,
        Kind::BrassLamp | Kind::ReadingBox => Spot::Lamp,
        Kind::SteamFountain => Spot::Fountain,
        Kind::Council => Spot::Square,
        Kind::ClockColumn => Spot::Clock,
        Kind::AviatorStatue | Kind::AutomatonStatue => Spot::Square,
    }
}

impl Session {
    /// The sound of a button, if it has one of its own.
    pub(super) fn heard(&mut self, act: Act) {
        if !matches!(act, Act::Nothing | Act::Do(_) | Act::Remove | Act::Upgrade) {
            self.sound.play(Effect::Click);
        }
    }
    /// The sound of something that was done to the world.
    pub(super) fn done(&mut self, command: Command) {
        self.sound.play(match command {
            Command::Build { .. } | Command::BuildPlan { .. } | Command::SetDown { .. } | Command::Upgrade { .. } | Command::SecondShift { .. } | Command::Apprentice { .. } | Command::UpgradeDrone { .. } | Command::UpgradeDigger(_) | Command::UpgradeCouncil(_) | Command::Platform { .. } | Command::Improve { .. } | Command::Train { .. } => Effect::Build,
            Command::Road { .. } | Command::SteamRoad { .. } | Command::Pylon { .. } | Command::Mast { .. } | Command::Substation { .. } | Command::Belt { .. } | Command::Splitter { .. } | Command::Pipe { .. } | Command::Cable { .. } | Command::Rail { .. } => Effect::Lay,
            Command::Clear { .. } | Command::SellTrain { .. } | Command::SellShip { .. } => Effect::Remove,
            Command::Grant => Effect::Coin,
            Command::Punch { .. } => Effect::Lay,
            Command::Invent(_) | Command::Recall { .. } => Effect::Study,
            Command::Launch(_) => Effect::Rocket,
            Command::Found(_) | Command::Ship { .. } | Command::Hoist { .. } | Command::Send { .. } => Effect::Horn,
            _ => Effect::Click,
        });
    }
    pub(super) fn told(&mut self, note: Note) {
        self.sound.play(match note {
            Note::Studied(_) | Note::Stack(_) | Note::Idea | Note::Flown(_) | Note::Sighted(_) => Effect::Study,
            Note::Traded(_) | Note::Found(..) => Effect::Coin,
            Note::Storm(_) => Effect::Storm,
            Note::Settled(_) | Note::Launched(_) | Note::Dug => Effect::Horn,
            Note::Wish(_) | Note::Project(_) | Note::Plea(..) => Effect::Wish,
            Note::Dowsed(pull) => if pull == crate::rules::springs::Pull::Still { Effect::Click } else { Effect::Wish },
            Note::Litter | Note::Office(_) | Note::Annual(_) => Effect::Wish,
            Note::Service(_, _, begun) => if begun { Effect::Coin } else { Effect::Refuse },
            Note::Morning(..) => Effect::Click,
            Note::Sick(_) => Effect::Refuse,
            Note::Watch(_, tale) => super::panels::tale(tale).2,
            Note::Calm => return,
            Note::Broke => Effect::Refuse,
        });
    }

    pub(super) fn listen(&mut self, dt: f32) {
        self.sound.volume(self.settings.volume(Setting::Sound), self.settings.volume(Setting::Music));
        self.heard_at -= dt;
        // A click on a building or a departure is answered at once.
        let now = (self.chosen, self.sails());
        if self.heard_at > 0.0 && now == self.heard_for {
            return;
        }
        self.heard_for = now;
        // A flight is short and changes all the time.
        self.heard_at = if self.sails() { 0.05 } else { EVERY };
        let w = &self.world;
        let runs = self.title || (self.speed > 0 && !self.window.is_some_and(|w| w.halts()));
        let at = self.cam.at;
        // From high above only the wind is left.
        let high = 1.0 / (1.0 + (self.cam.far / 26.0) * (self.cam.far / 26.0));
        let near = |x: f32, y: f32| {
            let d = [x - at[0], y - at[2]];
            high / (1.0 + (d[0] * d[0] + d[1] * d[1]) / 36.0)
        };
        // The works stay behind in the clouds and come up on the other side.
        let clear = self.voyage.as_ref().map_or(1.0, |v| 1.0 - v.veil());
        let some = |v: f32| v / (0.6 + v);
        let mut s = Scene { signal: if self.title { false } else { self.signal }, ..Scene::default() };
        // The music of the other isle begins while the clouds are still close.
        s.tune = if self.title { Tune::Title } else { tune(self.voyage.as_ref().map_or(w.site, |v| v.site())) };
        if let Some(b) = self.chosen.filter(|_| !self.title).and_then(|n| w.building(n)) {
            s.spot = Some(spot(b.kind));
            s.busy = runs && b.on && (w.running(b) || b.kind.decoration());
        }
        for (_, b) in w.all().filter(|(_, b)| b.on && w.running(b)) {
            let [bw, bh] = b.size();
            let n = near(b.x as f32 + bw as f32 / 2.0, b.y as f32 + bh as f32 / 2.0);
            let spec = b.kind.spec();
            match b.kind {
                Kind::Boiler | Kind::Lifter | Kind::Turbine | Kind::Press => s.steam += n,
                Kind::WaterWheel | Kind::Pump => (s.wheels, s.stream) = (s.wheels + n, s.stream + n),
                _ if spec.power > 0 => s.hum += n,
                _ if spec.recipe.is_some() || b.kind == Kind::Wind || b.kind.reads() => s.wheels += 0.7 * n,
                _ => {}
            }
            if spec.steam > 0 || b.kind == Kind::ElectricBoiler {
                s.steam += 0.4 * n;
            }
        }
        if w.site != Site::Orbit {
            let water = w.fields.iter().enumerate().filter(|(_, f)| f.ground == Ground::Water);
            s.stream += water.map(|(i, _)| { let [x, y] = place(i); near(x as f32, y as f32) * 0.12 }).sum::<f32>();
        }
        let mut pace = 0.0;
        for t in w.trains.iter().flatten().filter(|t| !t.stands && t.until > t.since) {
            let part = crate::view::rail::parts(w, t, w.now);
            let Some(p) = part.first() else { continue };
            let n = near(p.at[0], p.at[2]) * 2.0;
            if n > s.train {
                (s.train, pace) = (n, if t.large { 1.3 } else { 1.0 });
            }
        }
        s.pace = pace;
        let leaves = s.train > 0.25 && !self.rolled;
        self.rolled = s.train > 0.05;
        for v in [&mut s.steam, &mut s.wheels, &mut s.hum, &mut s.stream, &mut s.train] {
            *v = if runs { some(*v) * clear } else { 0.0 };
        }
        if w.site != Site::Orbit {
            s.wind = (0.10 + 0.25 * (1.0 - high)) * (0.6 + w.wind() as f32 / 90.0);
            s.storm = [0.0, 0.45, 0.75, 1.0][usize::from(w.storm & 3)];
        }
        if let Some(v) = &self.voyage {
            [s.ship, s.drive] = v.engine();
            // The engine is close, the wind only rushes past.
            s.wind = s.wind.max(if s.ship > 0.0 { 0.45 } else { 0.8 });
        }
        if !runs {
            (s.wind, s.storm) = (s.wind * 0.5, s.storm * 0.4);
        }
        self.sound.place(s);
        if leaves && runs && !self.title {
            self.sound.play(Effect::Whistle);
        }
    }
}
