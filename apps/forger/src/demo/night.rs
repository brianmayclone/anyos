//! Two players share a night: the guest lies down first and gets up again,
//! then the host lies and waits, and with the second one the night passes.

use super::{Demo, Scene, FORGER};
use crate::block;
use crate::net::client::{Client, News};
use crate::net::protocol::ToServer;
use crate::net::visit::{Came, Visit};
use crate::sim::Sim;
use crate::state::GameState;
use crate::world::World;

/// A room with two beds, and somebody who comes for the night.
pub fn night(s: &mut GameState) -> Demo {
    let (px, _, pz) = s.player.position();
    let [x, z] = [px as i32, pz as i32];
    let y = s.sim.world.top(x, z) + 3;
    for (dx, dz) in (-3..=4).flat_map(|a| (-4..=3).map(move |b| (a, b))) {
        s.sim.world.set_block(x + dx, y, z + dz, block::WOOD_PLANKS);
        (1..=6).for_each(|h| s.sim.world.set_block(x + dx, y + h, z + dz, block::AIR));
    }
    for (dx, dz) in [(-3, -4), (3, -4)] {
        s.sim.world.set_block(x + dx, y + 1, z + dz, block::TORCH);
    }
    let at = [x as f32 + 0.5, y as f32 + 1.0, z as f32 + 0.5];
    s.sim.put([x - 1, y + 1, z - 2], block::BED, at);
    s.sim.put([x + 2, y + 1, z - 2], block::BED, at);
    s.player.move_to(at[0], at[1], at[2] + 1.0);
    (s.player.yaw, s.player.pitch) = (0.0, 0.35);
    anyos_std::process::spawn_here(FORGER, "Forger --night-guest");
    let bed = [x + 2, y + 1, z - 2];
    Demo::of(Scene::fresh(move |s, second, new| work(s, second, new, bed)))
}

pub(super) fn work(s: &mut GameState, second: u32, new: bool, bed: [i32; 3]) {
    if !new {
        return;
    }
    let hour = crate::clock::hour(anyos_std::sys::uptime_ms());
    anyos_std::println!("forger: night {}s hour {:.1} abed {} needed {} shut {} lying {}", second, hour, s.night.abed, s.night.needed, s.night.shut, s.abed.is_some());
    match second {
        // Closer to the one who sleeps.
        18 => {
            let (x, y, z) = s.player.position();
            s.player.move_to(x - 0.4, y, z - 1.6);
            (s.player.yaw, s.player.pitch) = (-0.35, 0.75);
        }
        34 => crate::slumber::lie_down(s, bed),
        _ => {}
    }
}

/// The second player, a process without a window.
pub fn guest() {
    let name = "Runa";
    anyos_std::process::sleep(4000);
    let Some(mut visit) = Visit::begin("127.0.0.1", name, "", false) else { return };
    let mut client = Client::new(name);
    let mut sim = Sim::new(World::new(1));
    let start = anyos_std::sys::uptime_ms();
    let (mut pos, mut step) = ([0.0f32; 3], 0);
    loop {
        let second = (anyos_std::sys::uptime_ms() - start) / 1000;
        match visit.read(name) {
            Came::Bytes(bytes) => {
                for news in client.receive(&bytes, &mut sim) {
                    match news {
                        News::Begin { spawn, .. } => (pos, visit.played) = (spawn, true),
                        News::Teleport(to) => pos = to,
                        News::Night { lies, night } => anyos_std::println!("forger: Runa lies {} {:?}", lies, night),
                        News::Hour(hour) if second > 30 => anyos_std::println!("forger: Runa hears hour {:.1}", hour),
                        _ => {}
                    }
                }
            }
            Came::Failed(why) => return anyos_std::println!("forger: Runa stays outside: {:?}", why),
            Came::Gone => return,
            _ => {}
        }
        // The room is what was changed in this world.
        let beds = sim.world.modifications.iter().filter(|(_, id)| block::item(**id) == block::BED);
        let bed = beds.map(|(&(x, y, z), _)| [x, y, z]).min();
        if let Some(bed) = bed.filter(|_| visit.played) {
            let next = [10, 24, 42].get(step).copied().unwrap_or(u32::MAX);
            if second >= next {
                step += 1;
                pos = [bed[0] as f32 + 1.4, bed[1] as f32, bed[2] as f32 + 0.5];
                client.send(ToServer::Move { pos, yaw: 0.0, pitch: 0.0 });
                client.send(if step == 2 { ToServer::Rise } else { ToServer::Bed(bed) });
                anyos_std::println!("forger: Runa {}", if step == 2 { "gets up" } else { "goes to bed" });
            }
            // Walks over to the bed, a server lets nobody jump.
            let to = [bed[0] as f32 + 1.4, pos[1].max(bed[1] as f32), bed[2] as f32 + 1.6];
            for k in 0..3 {
                pos[k] += (to[k] - pos[k]).clamp(-0.05, 0.05);
            }
            client.send(ToServer::Move { pos, yaw: 0.0, pitch: 0.0 });
        }
        visit.write(&mut client.out);
        anyos_std::process::sleep(40);
    }
}
