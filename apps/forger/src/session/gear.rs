//! Things in the hand: food, buckets, rod, bow, rope and suit.

use anyos_std::i18n::t;
use crate::block;
use crate::life::Species;
use crate::life::farm::Care;
use crate::math::*;
use crate::net::protocol::ToServer;
use crate::net::server::HOST;
use crate::state::GameState;
use super::finds::angled;
use super::talk::in_view;
use super::{Session, own, place, say, sight};

/// Look after the animal in view with what is in the hand. False if there
/// is none.
pub fn care(s: &mut GameState) -> bool {
    let Some(id) = in_view(s) else { return false };
    let hand = s.inventory.selected_block().unwrap_or(block::AIR);
    let Some(c) = s.sim.life.creatures.iter().find(|c| c.id == id) else { return false };
    let (species, pos, farm) = (c.species, c.pos, c.farm);
    // Guests do not know whether it is hungry, the host tells.
    let Some(mut care) = c.care(hand) else { return false };
    if species == Species::Spider && !matches!(c.master, 0) && c.master != own(s) {
        care = Care::Stranger;
    }
    if let Session::Guest { client, .. } = &mut s.session {
        client.send(ToServer::Care { animal: id, with: hand });
    } else if let Some((_, spent, given)) = s.sim.life.care(id, HOST, hand) {
        if let Some(id) = spent {
            s.inventory.spend(id);
        }
        if let Some((id, n)) = given {
            (0..n).for_each(|_| {
                s.inventory.add_block(id);
            });
        }
    }
    use crate::audio::sounds;
    let (recipe, line) = match care {
        Care::Feed => (sounds::MUNCH, Some(match (&farm.genes.female, farm.carries > 0.0) {
            (_, true) => "She will have young soon.",
            (true, _) => "A female. With a fed male beside her she will have young.",
            (false, _) => "A male. With a fed female beside him there will be young.",
        })),
        Care::Rope | Care::Untie => (sounds::ROPE, None),
        Care::Take(block::WOOL, _) => (sounds::SHEARS, None),
        Care::Take(..) => (sounds::MILKING, None),
        Care::Meat(_) => (sounds::MUNCH, Some("It likes that. With enough meat it grows after some nights.")),
        Care::Plates => (sounds::MUNCH, Some("It eats the chitin. Its next skin will be harder.")),
        Care::Come => (sounds::voice(species), Some("It comes along.")),
        Care::Wait => (sounds::voice(species), Some("It waits here.")),
        Care::Stranger => (sounds::voice(species), Some("This one belongs to somebody else.")),
        Care::NotHungry => (sounds::voice(species), Some("It has eaten enough for now.")),
        Care::TooYoung => (sounds::voice(species), Some("It is still young. Give it time to grow.")),
        Care::NotReady if !farm.genes.female && matches!(species, Species::Hen | Species::Shaggy) => (sounds::voice(species), Some("A male. It gives neither milk nor eggs.")),
        Care::NotReady if species == Species::Hen => (sounds::voice(species), Some("Hens that are fed lay eggs by themselves.")),
        Care::NotReady if species == Species::Hopper => (sounds::voice(species), None),
        Care::NotReady => (sounds::voice(species), Some("It has nothing to give yet. Feed it hay and wait.")),
    };
    if let Some(sound) = &mut s.sound {
        sound.at(recipe, pos, 0.9, 7.0);
    }
    if let Some(line) = line.map(t).filter(|line| !s.talk.iter().any(|(old, _)| old == line)) {
        say(s, "", line);
    }
    true
}

/// Put on what is in the hand, or take it off. False if it cannot be worn.
pub fn wear(s: &mut GameState) -> bool {
    use crate::survival::Outfit;
    let Some(outfit) = s.inventory.selected_block().and_then(Outfit::of) else { return false };
    let on = s.vitals.outfit() != outfit;
    let now = if on { outfit } else { Outfit::None };
    s.vitals.wear(now);
    if let Session::Guest { client, .. } = &mut s.session {
        client.send(ToServer::Gear(now));
    }
    if let Some(sound) = &mut s.sound {
        sound.near(crate::audio::sounds::CLICK, 0.8);
    }
    say(s, "", t(match (outfit, on) {
        (Outfit::Suit, true) => "Protective suit on. Radiation hardly gets through.",
        (Outfit::Suit, false) => "Protective suit off.",
        (Outfit::Chitin, true) => "Chitin armour on. Bites and blows do half the harm.",
        (Outfit::Chitin, false) => "Chitin armour off.",
        (_, true) => "Diving gear on. The bottle lasts four minutes.",
        _ => "Diving gear off.",
    }));
    true
}

/// Throw one of what is in the hand away.
pub fn toss(s: &mut GameState) {
    let Some(id) = s.inventory.selected_block().filter(|id| block::is_collectible(*id)) else { return };
    let (eye, yaw, pitch) = sight(s);
    let ((sy, cy), (sp, cp)) = (sin_cos(yaw), sin_cos(pitch));
    let look = [sy * cp, -sp, -cy * cp];
    if !s.inventory.spend(id) {
        return;
    }
    if let Session::Guest { client, .. } = &mut s.session {
        client.send(ToServer::Toss(id, look));
    } else {
        s.sim.bodies.toss(id, eye, look);
    }
    if let Some(sound) = &mut s.sound {
        sound.near(crate::audio::sounds::CAST, 0.4);
    }
}

/// Eat or drink what is in the hand. False if it is no food.
pub fn eat(s: &mut GameState) -> bool {
    let Some(id) = s.inventory.selected_block() else { return false };
    let Some(good) = crate::survival::food(id) else { return false };
    if !s.vitals.survival || s.vitals.health >= 100.0 {
        return true;
    }
    s.vitals.health = (s.vitals.health + good).min(100.0);
    if let Session::Guest { client, .. } = &mut s.session {
        client.send(ToServer::Eat(id));
    }
    s.inventory.spend(id);
    if let Some(sound) = &mut s.sound {
        sound.near(crate::audio::sounds::MUNCH, 0.9);
    }
    true
}

/// Fill the bucket in the hand, or throw its water. False without one.
pub fn pour(s: &mut GameState) -> bool {
    use crate::fire::bucket;
    let Some(hand) = s.inventory.selected_block() else { return false };
    let Some(other) = bucket::left(hand).filter(|_| s.inventory.count(hand) > 0) else { return false };
    let (eye, yaw, pitch) = sight(s);
    let ((sy, cy), (sp, cp)) = (sin_cos(yaw), sin_cos(pitch));
    let look = [sy * cp, -sp, -cy * cp];
    let world = &s.sim.world;
    let Some(at) = (if hand == block::BUCKET { bucket::scoops(world, eye, look) } else { Some(bucket::lands(world, eye, look)) }) else { return true };
    if let Session::Guest { client, .. } = &mut s.session {
        client.send(ToServer::Touch(at));
    } else if s.sim.tend(at, hand) != Some(true) {
        return true;
    }
    if s.inventory.trade((hand, 1), (other, 1)) {
        s.inventory.bind(other);
    }
    if let Some(sound) = &mut s.sound {
        sound.near(crate::audio::sounds::SPLASH, 0.8);
    }
    true
}

/// Throw out the line of the rod in the hand. False without one.
pub fn cast(s: &mut GameState) -> bool {
    let (me, pos) = (own(s), place(s));
    if super::ride::rests(s) {
        if s.sim.angling.line(me).is_none() {
            match &mut s.session {
                Session::Guest { client, .. } => client.send(ToServer::Cast([0.0, 0.0, 1.0])),
                _ => s.sim.toss(me),
            }
            if let Some(sound) = &mut s.sound {
                sound.near(crate::audio::sounds::CAST, 0.5);
            }
        }
        return true;
    }
    if s.inventory.selected_block() != Some(block::ROD) || s.player.seat.is_some() || crate::angling::dives(&s.sim.world, pos) {
        return false;
    }
    let (sy, cy) = sin_cos(s.player.yaw);
    let (sp, cp) = sin_cos(s.player.pitch);
    let look = [sy * cp, -sp, -cy * cp];
    match &mut s.session {
        Session::Guest { client, .. } if s.sim.angling.line(me).is_none() => client.send(ToServer::Cast(look)),
        Session::Guest { .. } => {}
        _ => {
            s.sim.angling.cast(&s.sim.world, me, pos, look);
        }
    }
    if let Some(sound) = &mut s.sound {
        sound.near(crate::audio::sounds::CAST, 0.8);
    }
    true
}

/// Begin to draw the bow in the hand. False without one.
pub fn draw(s: &mut GameState) -> bool {
    if s.inventory.selected_block() != Some(block::BOW) || s.player.seat.is_some() {
        return false;
    }
    if s.inventory.count(block::ARROW) == 0 {
        say(s, "", t("You have no arrows."));
        return true;
    }
    let me = own(s);
    s.sim.archery.draw(me);
    if let Session::Guest { client, .. } = &mut s.session {
        client.send(ToServer::Draw);
    }
    if let Some(sound) = &mut s.sound {
        sound.near(crate::audio::sounds::DRAW, 0.8);
    }
    true
}

/// Let the arrow go. Another thing in the hand only relaxes the string.
pub fn loose(s: &mut GameState) {
    let me = own(s);
    let pull = s.sim.archery.pull(me);
    if pull <= 0.0 {
        return;
    }
    let ready = s.inventory.selected_block() == Some(block::BOW) && s.app_mode == crate::state::AppMode::InGame;
    let (x, y, z) = s.player.eye_position();
    let (sy, cy) = sin_cos(s.player.yaw);
    let (sp, cp) = sin_cos(s.player.pitch);
    let look = [sy * cp, -sp, -cy * cp];
    let flies = match &mut s.session {
        Session::Guest { client, .. } => {
            client.send(ToServer::Loose(ready.then_some(look)));
            s.sim.archery.relax(me);
            false
        }
        _ if !ready => {
            s.sim.archery.relax(me);
            false
        }
        _ => s.sim.archery.loose(me, [x, y, z], look),
    };
    if flies {
        s.inventory.spend(block::ARROW);
    }
    if ready && pull > 0.2 {
        if let Some(sound) = &mut s.sound {
            sound.near(crate::audio::sounds::LOOSE, 0.5 + pull * 0.4);
        }
    }
}

/// Turn the reel or let it go. False without a line outside.
pub fn reel(s: &mut GameState, on: bool) -> bool {
    let me = own(s);
    let Some(line) = s.sim.angling.lines.iter_mut().find(|l| l.person == me) else { return false };
    let news = match &mut s.session {
        Session::Guest { client, .. } => {
            if line.reels != on {
                line.reels = on;
                client.send(ToServer::Reel(on));
            }
            None
        }
        _ => s.sim.angling.reel(me, on),
    };
    if let Some(news) = news {
        angled(s, news);
    }
    true
}

/// Hit the creature in view.
pub fn hit(s: &mut GameState) -> bool {
    let Some(id) = in_view(s) else { return false };
    let friend = s.sim.life.creatures.iter().any(|c| c.id == id && (c.is_tame() || matches!(c.species, Species::Helper | Species::Villager)));
    let now = anyos_std::sys::uptime_ms();
    if friend || now.wrapping_sub(s.hit_at) < 300 {
        return true;
    }
    s.hit_at = now;
    let by = place(s);
    match &mut s.session {
        Session::Guest { client, .. } => client.send(ToServer::Hit(id)),
        _ => {
            s.sim.slap(id, 9.0, by);
        }
    }
    true
}
