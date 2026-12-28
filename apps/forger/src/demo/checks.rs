//! Worlds are saved and loaded, and have to be the same afterwards.

use super::{Demo, Scene};
use crate::state::GameState;

impl Demo {
    /// Save and load the world after so many seconds.
    pub fn reload_at(&mut self, second: u32) {
        self.after = Some((second, Demo::check_reload));
    }

    pub fn reload() -> Demo {
        let mut demo = Demo::of(Scene::Look);
        demo.reload_at(5);
        demo
    }

    /// What has to be the same after loading.
    fn sums(s: &GameState) -> alloc::string::String {
        // A craft counts as the blocks it is moored as.
        let edits = s.sim.moored();
        let hash = edits.iter().fold(0u32, |h, (&(x, y, z), &id)| {
            [x as u32, y as u32, z as u32, id as u32].iter().fold(h, |h, v| (h ^ v).wrapping_mul(0x0100_0193))
        });
        let supplies: u32 = s.inventory.counts_snapshot().iter().map(|&n| n as u32).sum();
        let (x, _, z) = s.player.position();
        let w = &s.sim.weather;
        let helpers = s.sim.life.creatures.iter().filter(|c| c.species == crate::life::Species::Helper).count();
        alloc::format!(
            "story={:?} tasks={:b} favours={} houses={} edits={} hash={:08x} supplies={} helpers={} place={},{} season={} weather={:?} wet={} snow={}",
            s.campaign.as_ref().map(|c| c.story.pack()), s.goals.done, s.goals.favours, s.sim.life.village.done.len(), edits.len(), hash, supplies, helpers, x as i32, z as i32,
            (w.season * 100.0) as i32, w.kind, (w.wet * 20.0 + 0.5) as i32, (w.snow * 20.0 + 0.5) as i32
        )
    }

    /// Vehicles with their places and goods.
    fn vehicles(s: &GameState) -> alloc::string::String {
        let all = s.sim.rails.trains.iter().flat_map(|t| &t.cars).map(|c| alloc::format!("{}:{:?}:{}:{:?} ", c.kind, c.front.cell, c.coal, c.load));
        let farm = s.sim.life.creatures.iter().filter(|c| c.farm.kept).map(|c| {
            let f = &c.farm;
            let n = &c.nature;
            alloc::format!("{:?}:{}:{}:{}:{:?}:{}{}{}{}:{} ", c.species, (f.young * 0.1) as i32, (f.full * 0.1) as i32, (f.wares * 0.1) as i32, f.tie, n.tame as u8, n.stage, n.plates, n.meals, c.master)
        });
        all.chain(farm).collect()
    }

    /// Open saved worlds one after the other, say what is in them and whether
    /// a file changed that could not be opened.
    pub fn check_saves(s: &mut GameState, ids: &str) {
        for id in ids.split(',') {
            let text = || anyos_std::fs::read_to_string(&crate::save::world_file_path(id)).unwrap_or_default();
            let before = text();
            s.current_world_id.clear();
            crate::menu::open_world(s, id);
            let opened = s.current_world_id == id;
            if opened {
                anyos_std::println!("[forger/open] {} {}", id, Self::sums(s));
                anyos_std::println!("[forger/open] {} trains {}", id, Self::vehicles(s));
            }
            crate::state::save_if_needed(s);
            let copy = anyos_std::fs::read_to_string(&crate::save::original_path(id, 1)).is_ok_and(|kept| kept == before);
            anyos_std::println!("[forger/open] {} opened={} bytes={} untouched={} copy={}", id, opened, before.len(), before == text(), copy);
        }
    }

    pub(super) fn check_reload(s: &mut GameState) {
        let Some(summary) = crate::save::create_world("Reload", s.sim.world.seed, s.vitals.survival) else {
            anyos_std::println!("[forger/reload] cannot create a world");
            return;
        };
        s.current_world_id = summary.id.clone();
        s.current_world_name = summary.name;
        crate::state::save_if_needed(s);
        let (before, trains) = (Self::sums(s), Self::vehicles(s));
        let flasks = s.sim.labs.vessels.clone();
        let lore = s.sim.life.lore.clone();
        let charts = s.sim.charts.clone();
        let markets = s.sim.life.village.markets.clone();
        let lifts = s.sim.machines.lifts.heights();
        let (science, cores, rings) = (s.sim.science.clone(), s.sim.reactors.units.clone(), s.sim.rings.units.clone());
        crate::menu::open_world(s, &summary.id);
        let kept = flasks.iter().all(|(at, v)| s.sim.labs.vessels.get(at).is_some_and(|n| n.burner == v.burner && (n.full() - v.full()).abs() < 0.01 && (n.heat - v.heat).abs() < 0.1));
        anyos_std::println!("[forger/reload] flasks same={} {}", kept && flasks.len() == s.sim.labs.vessels.len(), flasks.len());
        let (old, new) = (lore.helpers.get(&crate::net::server::HOST), s.sim.life.lore.helpers.get(&crate::net::server::HOST));
        let same = lore.tactics == s.sim.life.lore.tactics && old.map(|h| (&h.works, h.skills, &h.taste)) == new.map(|h| (&h.works, h.skills, &h.taste));
        anyos_std::println!("[forger/reload] learnt same={} parts={}", same, new.map_or(0, |h| h.works.now.parts.len()));
        let now = &s.sim.life.village.markets;
        let near = |a: &crate::life::market::Market, b: &crate::life::market::Market| {
            a.trades == b.trades && a.seen == b.seen && (a.grudge - b.grudge).abs() < 0.01 && a.stock.iter().all(|(id, n)| b.stock.get(id).is_some_and(|m| (m - n).abs() < 0.01))
        };
        let same = now.now == markets.now && now.all.len() == markets.all.len() && markets.all.iter().all(|(at, m)| now.all.get(at).is_some_and(|n| near(m, n)));
        anyos_std::println!("[forger/reload] markets same={} {}", same, now.all.len());
        anyos_std::println!("[forger/reload] charts same={} {}", charts == s.sim.charts, charts.values().map(|c| c.len()).sum::<usize>());
        anyos_std::println!("[forger/reload] lifts {:?} told {:?}", lifts, s.sim.machines.lifts.told);
        let found = &s.sim.science;
        let same = found.visited == science.visited && found.made == science.made && found.research.deeds == science.research.deeds && found.research.known & science.research.known == science.research.known;
        anyos_std::println!("[forger/reload] science same={} {:?}", same, found.research.deeds);
        let near = |a: &crate::reactor::Core, b: &crate::reactor::Core| (a.heat - b.heat).abs() < 1.0 && (a.fuel - b.fuel).abs() < 0.01 && (a.rods - b.rods).abs() < 0.01 && (a.flux - b.flux).abs() < 0.01;
        let same = cores.iter().all(|(at, u)| s.sim.reactors.units.get(at).is_some_and(|n| near(&u.core, &n.core)));
        anyos_std::println!("[forger/reload] cores same={} {}", same, s.sim.reactors.units.len());
        let near = |a: &crate::sim::ring::Unit, b: &crate::sim::ring::Unit| a.wish == b.wish && (a.ring.heat - b.ring.heat).abs() < 1.0 && (a.ring.cold - b.ring.cold).abs() < 0.1 && (a.ring.fuel - b.ring.fuel).abs() < 0.01 && a.ring.wear == b.ring.wear;
        let same = rings.iter().all(|(at, u)| s.sim.rings.units.get(at).is_some_and(|n| near(u, n)));
        anyos_std::println!("[forger/reload] rings same={} {}", same, s.sim.rings.units.len());
        let after = Self::sums(s);
        anyos_std::println!("[forger/reload] trains same={} {}", trains == Self::vehicles(s), trains);
        anyos_std::println!("[forger/reload] same={} {} | {}", before == after, before, after);
    }
}
