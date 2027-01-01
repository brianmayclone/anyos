//! What a click on a block does: doors, chests, plants, stoves, switches, and
//! the pages of desks, panels and benches.

use anyos_std::i18n::{t, tf};
use crate::{block, player};
use crate::math::*;
use crate::net::protocol::ToServer;
use crate::net::server::{HOST, turned};
use crate::physics::Cell;
use crate::physics::craft::Refusal;
use crate::state::GameState;
use super::entry::refuse;
use super::finds::show_find;
use super::ride::{board, moor};
use super::{Session, place, say};

/// Why a machine stands still, or that it runs.
fn inspect(s: &mut GameState, at: Cell, id: block::Id) -> bool {
    use crate::machines::wheel::State;
    let text = match block::item(id) {
        block::WATER_WHEEL => match crate::machines::wheel::state(&s.sim.world, at) {
            State::Turns(_) => "The wheel turns and gives power.",
            State::Dry => "The paddles do not reach the water. The wheel has to hang one block above it.",
            State::Deep => "The wheel is too deep in the water. It has to hang one block above it.",
            State::Blocked => "Something is in the way of the paddles.",
            State::Still => "The water stands still here. Rivers flow, and fastest in their middle.",
        },
        block::RAM => match crate::machines::pipes::ram(&s.sim.world, at) {
            crate::machines::pipes::State::Works => "The valve beats. One ram lifts the water 20 blocks, more on the same pipes lift it higher.",
            crate::machines::pipes::State::Dry => "The ram has to stand beside the water of a river.",
            crate::machines::pipes::State::Still => "The water stands still here. The ram lives on the push of a river.",
        },
        block::TAP => match s.sim.machines.pipes.taps.get(&at) {
            Some(crate::machines::pipes::Tap::Flows) => "Clear water, and nobody had to carry it.",
            Some(crate::machines::pipes::Tap::TooHigh(n)) => {
                let text = tf("The water does not climb this high, {} blocks are missing. Put another ram on the pipes.", &[n]);
                say(s, "", &text);
                return true;
            }
            _ => "No water. Pipes have to lead here from a ram beside a river.",
        },
        block::BELT if !s.sim.world.running.contains_key(&at) => "The belt needs power, or a water wheel beside it.",
        block::LIFT if s.sim.machines.lifts.cabs.iter().any(|c| c.cells.contains(&at) && !c.powered) => "The lift has no power.",
        block::LIFT => {
            if let Session::Guest { client, .. } = &mut s.session {
                client.send(ToServer::Touch(at));
            } else {
                s.sim.machines.lifts.call(at);
            }
            return true;
        }
        _ => return false,
    };
    say(s, "", &t(text));
    true
}

pub fn touch(s: &mut GameState, at: Cell) -> bool {
    let [x, y, z] = at;
    if s.sim.world.get_block(x, y, z) == block::HELM {
        board(s, at);
        return true;
    }
    let id = s.sim.world.get_block(x, y, z);
    if matches!(id, block::BENCH..block::OLD_TREE | block::RODS) {
        super::ride::sit(s, at);
        return true;
    }
    if id == block::CASTLE {
        let floor = s.sim.world.lines.cove().map(|c| c.castle());
        let there = |[a, b, up]: [i32; 3]| floor.is_some_and(|c| at == [c[0] + a, c[1] + up, c[2] - b]);
        if there(crate::land::castle::COMPUTER) {
            crate::terminal::open(s);
        } else if there(crate::land::castle::BOOK) {
            crate::tome::open(s);
        }
        return true;
    }
    if id == block::JOURNAL {
        crate::theatre::read(s, at);
        return true;
    }
    let hand = s.inventory.selected_block().unwrap_or(block::AIR);
    if tend(s, at, id, hand) {
        return true;
    }
    if block::item(id) == block::CHEST {
        if let Session::Guest { client, .. } = &mut s.session {
            client.send(ToServer::Touch(at));
        } else if let Some(found) = s.sim.open_chest(HOST, at) {
            found.goods.iter().for_each(|&(id, n)| s.inventory.gain(id, n));
            show_find(s, &found);
        }
        return true;
    }
    if block::item(id) == block::HIVE || block::combs(id).is_some() {
        return bees(s, at, id);
    }
    // With something in the hand one builds on.
    if block::is_machine(id) && (hand == block::AIR || !block::is_collectible(hand) || block::is_carried(hand) || matches!(block::item(id), block::WATER_WHEEL | block::TAP)) && inspect(s, at, id) {
        return true;
    }
    if let Some(text) = (hand == block::AIR || !block::is_collectible(hand) || block::is_carried(hand)).then(|| crate::ui::panel::note(&s.sim, at, id).or_else(|| crate::ui::ring::note(&s.sim, at, id))).flatten() {
        say(s, "", &text);
        return true;
    }
    if id == block::WORKBENCH {
        (s.backpack, s.lab, s.page) = (true, None, 1);
        crate::input::release_mouse(s);
        return true;
    }
    if matches!(id, block::LAB | block::DESK | block::PANEL | block::CONSOLE) {
        crate::input::release_mouse(s);
        (s.backpack, s.lab) = (true, Some(at));
        return true;
    }
    if block::item(id) == block::BED {
        crate::slumber::lie_down(s, at);
        return true;
    }
    if block::item(id) == block::GENERATOR || block::item(id) == block::BOILER && hand == block::COAL_ORE {
        return stoke(s, at);
    }
    if block::item(id) == block::FENCE {
        return moor(s, at);
    }
    let rail = block::item(id) == block::RAIL;
    if block::set(id).is_some_and(|s| s.open) {
        let me = place(s);
        let stands = |p: V3| crate::sim::whole(&s.sim.world, at).iter().any(|c| crate::survival::overlaps_player((p[0], p[1], p[2]), player::PLAYER_WIDTH, player::PLAYER_HEIGHT, (c[0], c[1], c[2])));
        if stands(me) || s.session.others().iter().any(|o| stands(o.pos)) {
            return true;
        }
    }
    if rail && !crate::physics::rail::is_switch(&s.sim.world, at) {
        return false;
    }
    if !rail && !matches!(block::item(id), block::DOOR | block::PADDOCK) && !matches!(id, block::SWITCH | block::SWITCH_ON | block::SWITCH_LIVE | block::CHARGE) {
        return false;
    }
    // A door sounds by itself, see audio.rs.
    if let Some(sound) = s.sound.as_mut().filter(|_| !matches!(block::item(id), block::DOOR | block::PADDOCK)) {
        sound.near(crate::audio::sounds::SWITCH, 0.6);
    }
    match &mut s.session {
        Session::Guest { client, .. } => client.send(ToServer::Touch(at)),
        _ => {
            s.sim.touch(at);
        }
    }
    true
}

/// Take honey, or tell how the bees are.
fn bees(s: &mut GameState, at: Cell, id: block::Id) -> bool {
    let text = match block::combs(id) {
        None => "The hive is empty. Catch a swarm with a net, or put it near a full hive in spring.",
        Some(0) => {
            let w = &s.sim.weather;
            let climate = crate::plants::Climate { season: w.season, cold: w.cold(), rain: w.fall };
            if climate.warmth() <= 0.3 {
                "The bees rest. They gather again when it gets warm."
            } else if crate::plants::bees::flowers(&s.sim.world, at).is_empty() {
                "The bees find no flowers. Plant some around them."
            } else {
                "The bees are gathering. There is no honey yet."
            }
        }
        Some(_) => {
            let calm = crate::plants::bees::calm(&s.sim.world, at);
            if let Session::Guest { client, .. } = &mut s.session {
                client.send(ToServer::Touch(at));
            } else {
                s.sim.touch(at);
            }
            if let Some(sound) = &mut s.sound {
                sound.near(crate::audio::sounds::PLOP, 0.8);
                if !calm {
                    sound.near(crate::audio::sounds::SWARM, 1.0);
                }
            }
            if calm {
                return true;
            }
            "The bees are angry! The smoke of a campfire keeps them calm."
        }
    };
    say(s, "", t(text));
    true
}

/// Make fire, add wood or hang food over it. False if that does nothing.
fn tend(s: &mut GameState, at: Cell, id: block::Id, hand: block::Id) -> bool {
    let camp = block::logs(id).is_some();
    let burns = crate::fire::fuel(id).is_some() || id == block::CHARGE;
    let special = hand == block::ACID && crate::lab::uses::dissolves(id) || matches!(hand, block::FERTILIZER | block::GUANO) && matches!(id, block::GRASS | block::DIRT);
    // A net for bees and for fireflies, and a swarm for an empty hive.
    let catches = hand == block::NET && (block::combs(id).is_some() || crate::rest::dark(crate::clock::hour(anyos_std::sys::uptime_ms())) && matches!(id, block::GRASS | block::DIRT | block::SAND | block::LEAVES) || block::is_flower(id)) || hand == block::SWARM && id == block::HIVE;
    let farms = matches!(hand, block::FERTILIZER | block::GUANO) && (block::is_plant(id) || block::is_field(id)) || hand == block::WHEAT && block::is_field(id) || hand == block::PICKAXE && matches!(id, block::GRASS | block::DIRT);
    let special = special || id == block::TORCH_OUT && matches!(hand, block::LIGHTER | block::TORCH) || matches!(hand, block::LIGHTER | block::TORCH) && id == block::BOILER || hand == block::FUEL_ROD && matches!(id, block::CORE | block::CORE_ON) || matches!(hand, block::DROPS | block::IRON) && block::item(id) == block::HEART;
    let sense = catches || special || farms || if camp { matches!(hand, block::LIGHTER | block::TORCH | block::WOOD_LOG) || crate::hearth::roasted(hand).is_some() } else { hand == block::LIGHTER && burns };
    if !sense {
        return false;
    }
    if let Session::Guest { client, .. } = &mut s.session {
        client.send(ToServer::Touch(at));
    } else {
        match s.sim.tend(at, hand) {
            Some(true) => {
                s.inventory.spend(hand);
            }
            Some(false) => {}
            // Wet or full: nothing is built there either.
            None => return true,
        }
    }
    if let Some(sound) = &mut s.sound {
        sound.near(if catches { crate::audio::sounds::SWISH } else if farms { crate::audio::sounds::material(if hand == block::PICKAXE { block::DIRT } else { block::LEAVES }).touch } else if hand == block::ACID { crate::audio::sounds::FIZZ } else if hand == block::LIGHTER { crate::audio::sounds::CLICK } else { crate::audio::sounds::material(block::WOOD_LOG).touch }, 0.8);
    }
    true
}

/// A click on the page of the laboratory, desk or panel that is open.
pub fn operate(s: &mut GameState, x: i32, y: i32) {
    let Some(at) = s.lab else { return };
    let (w, h) = (s.canvas_w, s.canvas_h);
    let clicked = match s.sim.world.get_block(at[0], at[1], at[2]) {
        block::DESK => match crate::ui::desk::click(w, h, x, y) {
            Some(crate::ui::desk::Click::Look(topic)) => {
                s.topic = topic;
                true
            }
            Some(crate::ui::desk::Click::Finish) => return find_out(s, at),
            None => false,
        },
        block::PANEL => match (crate::ui::panel::click(w, h, x, y), s.sim.reactors.of(at)) {
            (Some(wish), Some(core)) => {
                if let Session::Guest { client, .. } = &mut s.session {
                    client.send(ToServer::Rods(at, (wish * 100.0 + 0.5) as u8));
                } else {
                    s.sim.reactors.rods(core, wish);
                }
                true
            }
            _ => false,
        },
        block::CONSOLE => {
            let asked = s.sim.rings.of(at).and_then(|c| Some((c, crate::ui::ring::click(w, h, x, y, s.sim.rings.units.get(&c)?.wish)?)));
            if let Some((heart, wish)) = asked {
                if let Session::Guest { client, .. } = &mut s.session {
                    client.send(ToServer::Ring(at, [wish.field, wish.gas, wish.heating].map(|v| (v * 100.0 + 0.5) as u8)));
                } else {
                    s.sim.rings.ask(heart, wish);
                }
            }
            asked.is_some()
        }
        _ => {
            if let Some(deed) = crate::ui::bench::click(w, h, x, y) {
                work(s, deed);
            }
            false
        }
    };
    if let Some(sound) = s.sound.as_mut().filter(|_| clicked) {
        sound.near(crate::audio::sounds::CLICK, 0.7);
    }
}

/// Finish the topic that is open on the desk.
fn find_out(s: &mut GameState, at: Cell) {
    let study = &crate::research::STUDIES[s.topic as usize % crate::research::STUDIES.len()];
    let done = if let Session::Guest { client, .. } = &mut s.session {
        let (research, inventory) = (&s.sim.science.research, &s.inventory);
        let ready = !research.knows(study.topic) && research.missing(study, &|id| inventory.count(id)).next().is_none();
        if ready {
            client.send(ToServer::Study(at, s.topic));
        }
        ready
    } else {
        crate::research::study(&mut s.sim.science.research, s.topic, &mut s.inventory)
    };
    if done {
        crate::game::sync_selected_block(&s.inventory, &mut s.player);
        say(s, "", &tf("Found out: {}", &[&t(study.name)]));
    }
    if let Some(sound) = &mut s.sound {
        sound.near(if done { crate::audio::sounds::PICK_UP } else { crate::audio::sounds::CLICK }, 1.0);
    }
}

/// Tell what a reactor nearby is up to, once for every worse state.
pub fn heed_alarm(s: &mut GameState) {
    use crate::reactor::Alarm;
    let pos = place(s);
    let near = s.sim.reactors.units.iter().filter(|(c, _)| length(sub(crate::sim::middle(**c), pos)) < 80.0);
    let worst = near.map(|(_, u)| u.core.alarm()).max_by_key(|a| *a as u8).unwrap_or(Alarm::Quiet);
    if worst as u8 > s.alarm {
        let text = match worst {
            Alarm::Quiet => "",
            Alarm::Hot => "The reactor gets too hot. More water, or push the rods in!",
            Alarm::Breaking => "The fuel breaks. Get away or cool it at once!",
            Alarm::Molten => "The core has molten. Keep away from it and shut it in with concrete.",
        };
        say(s, "", t(text));
    }
    s.alarm = worst as u8;
}

/// Tell what has happened to a Tokamak nearby.
pub fn heed_ring(s: &mut GameState) {
    use crate::tokamak::Event;
    let pos = place(s);
    let near = s.sim.rings.units.iter().filter(|(c, _)| length(sub(crate::sim::middle(**c), pos)) < 80.0);
    let Some((count, event)) = near.map(|(_, u)| u.news).max_by_key(|n| n.0) else {
        s.ring_news = None;
        return;
    };
    // What happened before somebody came is no news.
    if s.ring_news.is_some_and(|n| n != count) {
        let text = match event {
            Some(Event::Lights) => "The gas burns by itself. Switch the heating off!",
            Some(Event::Quench) => "The coils got too warm and lost their field.",
            Some(Event::BreaksOff) => "The gas has touched the wall and is out. Less gas or more field!",
            Some(Event::Cracks) => "The worn ring has lost a part.",
            None => "",
        };
        if !text.is_empty() {
            say(s, "", t(text));
        }
    }
    s.ring_news = Some(count);
}

/// Do something with the flask of the open laboratory.
pub fn work(s: &mut GameState, deed: crate::lab::Deed) {
    use crate::lab::Deed;
    let Some(at) = s.lab else { return };
    if matches!(deed, Deed::Add(id) if s.inventory.count(id) == 0) {
        return;
    }
    if let Session::Guest { client, .. } = &mut s.session {
        client.send(ToServer::Work(at, deed));
    } else if let Some(given) = s.sim.labs.work(&s.sim.world, at, deed) {
        if let Deed::Add(id) = deed {
            s.inventory.spend(id);
        }
        s.sim.science.took(&given);
        for (id, count) in given {
            (0..count).for_each(|_| {
                s.inventory.add_block(id);
            });
        }
    } else {
        return;
    }
    if let Some(sound) = &mut s.sound {
        use crate::audio::sounds;
        sound.near(match deed {
            Deed::Burner(_) => sounds::CLICK,
            Deed::Water | Deed::Pour | Deed::Add(block::ACID | block::LYE) => sounds::PLOP,
            _ => sounds::material(block::GLASS).touch,
        }, 0.7);
    }
}

/// Coal from the supplies into a generator.
fn stoke(s: &mut GameState, at: Cell) -> bool {
    let [x, y, z] = at;
    let full = match block::fuel(s.sim.world.get_block(x, y, z)) {
        Some(now) => now == block::TANK,
        None => s.sim.boilers.units.get(&at).is_some_and(|u| u.fire.coal > crate::sim::firebox::BUNKER - 1.0),
    };
    let coal = s.inventory.count(block::COAL_ORE);
    if full || coal == 0 {
        say(s, "", t(if coal == 0 { "A generator burns coal. You have none." } else { "It is full of coal." }));
        return true;
    }
    if let Session::Guest { client, .. } = &mut s.session {
        client.send(ToServer::Touch(at));
    } else {
        for _ in 0..s.sim.stoke(at, coal) {
            s.inventory.spend(block::COAL_ORE);
        }
    }
    if let Some(sound) = &mut s.sound {
        sound.near(crate::audio::sounds::material(block::COAL_ORE).touch, 0.8);
    }
    true
}

pub fn dig(s: &mut GameState, at: Cell) {
    let by = place(s);
    match &mut s.session {
        Session::Guest { client, .. } => {
            // Shown at once, the server tells the rest.
            client.send(ToServer::Break(at));
            if s.sim.world.ice_time(at, false).is_some() {
                return;
            }
            for [x, y, z] in crate::sim::whole(&s.sim.world, at) {
                s.sim.world.set_block(x, y, z, block::AIR);
            }
        }
        _ => s.sim.dig_as(HOST, at, by),
    }
}

/// Put the block in hand into a free cell.
pub fn put(s: &mut GameState, at: Cell) {
    let Some(id) = s.inventory.selected_block() else { return };
    if block::is_vehicle(id) {
        let by = place(s);
        match &mut s.session {
            // The answer comes with the supplies.
            Session::Guest { client, .. } => client.send(ToServer::Place(at, id)),
            _ if s.sim.put(at, id, by) => {
                s.inventory.consume_selected();
            }
            _ => refuse(s, Refusal::NoRails),
        }
        return;
    }
    let by = place(s);
    let Some(cells) = crate::sim::pieces(&s.sim.world, id, at, by) else { return };
    let fills = cells.iter().any(|(_, id)| block::is_solid(*id));
    let within = |p: V3| {
        cells.iter().any(|(c, _)| crate::survival::overlaps_player((p[0], p[1], p[2]), player::PLAYER_WIDTH, player::PLAYER_HEIGHT, (c[0], c[1], c[2])))
    };
    if fills && within(by) || s.session.others().iter().any(|o| within(o.pos)) {
        return;
    }
    match &mut s.session {
        Session::Guest { client, .. } => {
            client.send(ToServer::Place(at, id));
            cells.into_iter().for_each(|([x, y, z], id)| s.sim.world.set_block(x, y, z, id));
        }
        _ => {
            if !s.sim.put_as(HOST, at, id, by, turned(s.player.yaw)) {
                return;
            }
        }
    }
    crate::game::learn(s, crate::lessons::Deed::Put);
    s.inventory.consume_selected();
    if id == block::CORE {
        say(s, "", t("Water does not climb. Dig the pool beside a lake or river, no higher than its surface, and let it in by a ditch."));
    }
    if let Some(sound) = &mut s.sound {
        sound.at(crate::audio::sounds::material(id).touch, crate::sim::middle(at), 1.0, 8.0);
    }
}

/// Whether the player can use a workbench.
pub fn bench(s: &GameState) -> bool {
    crate::inventory::bench_near(&s.sim.world, place(s))
}
