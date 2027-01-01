//! The control panel of a reactor, the dial of a radiation counter, and what
//! the parts of a plant tell somebody who touches them.

use alloc::format;
use alloc::string::String;
use anyos_std::i18n::{t, tf};

use super::{bag_origin, BAG_H, BAG_W};
use crate::block;
use crate::math::*;
use crate::paint::{width, wrap, Painter, ACCENT};
use crate::physics::Cell;
use crate::reactor::{Alarm, BREAKS, FULL, WARM};
use crate::sim::plant::{Unit, PUMPS};
use crate::sim::Sim;

const SOFT: u32 = 0xFFA8B0B8;
const HOT: u32 = 0xFFE8604A;
/// The slot of the rods: left, top, width, height.
const SLOT: (i32, i32, i32, i32) = (40, 128, 96, 270);
const STOP: (i32, i32, i32, i32) = (26, 424, 124, 36);
const DIALS: (i32, i32) = (254, 166);
const LIST: (i32, i32) = (180, 262);

/// How far the rods shall go in after a click.
pub fn click(w: u32, h: u32, x: i32, y: i32) -> Option<f32> {
    let (ox, oy) = bag_origin(w, h);
    let (x, y) = (x - ox, y - oy);
    let inside = |(l, t, wide, high): (i32, i32, i32, i32)| (l..l + wide).contains(&x) && (t..t + high).contains(&y);
    if inside(STOP) {
        return Some(1.0);
    }
    // In steps of a twentieth.
    inside(SLOT).then(|| (((y - SLOT.1) as f32 / (SLOT.3 - 1) as f32 * 20.0 + 0.5) as i32) as f32 / 20.0)
}

pub(super) fn number(v: f32) -> String {
    format!("{}", (v + 0.5) as u32)
}

/// A round scale with a needle. From `red` on it is dangerous.
pub(super) fn dial(p: &Painter, x: i32, y: i32, r: i32, part: f32, red: f32) {
    for row in -r..=r {
        let half = sqrt((r * r - row * row) as f32) as i32;
        p.fill(x - half, y + row, half * 2, 1, 0, 0xFFE9E6DC);
    }
    // From lower left over the top to lower right.
    let spot = |k: f32, far: f32| {
        let (s, c) = sin_cos((k - 0.5) * 4.2);
        (x + (s * far) as i32, y - (c * far) as i32)
    };
    for i in 0..=60 {
        let k = i as f32 / 60.0;
        let (a, b) = spot(k, r as f32 - 6.0);
        p.fill(a - 1, b - 1, 3, 3, 1, if k >= red { HOT } else { 0xFF9AA0A2 });
        if i % 10 == 0 {
            let (a, b) = spot(k, r as f32 - 12.0);
            p.fill(a - 1, b - 1, 3, 3, 1, 0xFF3A4046);
        }
    }
    for i in 0..r - 10 {
        let (a, b) = spot(part.clamp(0.0, 1.0), i as f32);
        p.fill(a - 1, b - 1, 2, 2, 0, 0xFFC03020);
    }
    p.fill(x - 4, y - 4, 8, 8, 4, 0xFF2A3036);
    p.frame(x - r - 1, y - r - 1, r * 2 + 2, r * 2 + 2, r + 1, 3.0, 0xFF59636C);
}

pub fn draw(c: &libanyui_client::Canvas, w: u32, h: u32, unit: Option<&Unit>, now: u32) {
    let (ox, oy) = bag_origin(w, h);
    let p = Painter::new(c);
    p.panel(ox, oy, BAG_W, BAG_H, 14, 0xF02B3238, 0xF6191E23);
    p.frame(ox, oy, BAG_W, BAG_H, 14, 1.0, 0x30FFFFFF);
    c.draw_text(ox + 18, oy + 14, 0xFFFFFFFF, 1, 18, t("Control panel"));
    let close = t("E   Close");
    c.draw_text(ox + BAG_W - 18 - width(close, 12), oy + 18, SOFT, 1, 12, close);
    let Some(u) = unit else {
        c.draw_text(ox + 18, oy + 56, SOFT, 1, 13, t("There is no reactor core within ten blocks."));
        return;
    };
    let alarm = u.core.alarm();
    let state = match alarm {
        Alarm::Quiet if u.core.fuel <= 0.0 => "The core is empty. Use a fuel rod on it.",
        Alarm::Quiet if u.core.flux > 0.02 => "The chain reaction runs.",
        Alarm::Quiet => "The core rests.",
        Alarm::Hot => "The reactor gets too hot. More water, or push the rods in!",
        Alarm::Breaking => "The fuel breaks. Get away or cool it at once!",
        Alarm::Molten => "The core has molten. Keep away from it and shut it in with concrete.",
    };
    // A sign that blinks, the words keep their colour.
    if alarm != Alarm::Quiet && now / 400 % 2 == 0 {
        for i in 0..14 {
            p.fill(ox + 26 - i / 2, oy + 46 + i, i / 2 * 2 + 1, 1, 0, 0xFFF0B030);
        }
        p.fill(ox + 26, oy + 51, 1, 5, 0, 0xFF201400);
    }
    let indent = if alarm == Alarm::Quiet { 18 } else { 42 };
    c.draw_text(ox + indent, oy + 45, 0xFFE4E8EA, 1, 13, t(state));

    rods(&p, ox, oy, u);
    let dials = [
        ("Heat", u.core.heat / 1200.0, WARM / 1200.0 + 0.05, format!("{} °C", number(u.core.heat))),
        ("Chain reaction", u.core.flux, 1.1, format!("{} %", number(u.core.flux * 100.0))),
        ("Electricity", u.out.power / (FULL * 0.36), 1.1, format!("{} kW", number(u.out.power))),
        ("Radiation", sqrt(u.out.rays), 0.25, format!("{} %", number(u.out.rays * 100.0))),
    ];
    for (i, (name, part, red, value)) in dials.into_iter().enumerate() {
        let x = ox + DIALS.0 + i as i32 * 146;
        dial(&p, x, oy + DIALS.1, 54, part, red);
        p.text_middle(x, oy + DIALS.1 - 76, 12, SOFT, t(name));
        p.text_middle(x, oy + DIALS.1 + 62, 15, 0xFFFFFFFF, &value);
    }
    let pumps = tf("{} of {} under power, {} are enough", &[&format!("{}", u.pumps[1]), &format!("{}", u.pumps[0]), &format!("{}", PUMPS)]);
    let turbines = tf("{} for {} kW of heat", &[&format!("{}", u.turbines), &number(u.plant.turbines)]);
    let hull = tf("{} % closed", &[&number(u.plant.hull * 100.0)]);
    let rows = [
        ("Water pumps", pumps, u.pumps[1] >= PUMPS),
        ("Turbines", turbines, u.plant.turbines >= FULL),
        ("Hull of concrete", hull, u.plant.hull > 0.95),
        ("Falling rods", String::from(t(if u.plant.guard { "ready" } else { "missing" })), u.plant.guard),
        ("Fuel", format!("{} %", number(u.core.fuel * 100.0)), u.core.fuel > 0.1),
        ("Core", tf("{} % whole", &[&number((1.0 - u.core.damage) * 100.0)]), u.core.damage <= 0.0),
    ];
    for (i, (name, value, good)) in rows.into_iter().enumerate() {
        let (x, y) = (ox + LIST.0, oy + LIST.1 + i as i32 * 32);
        p.fill(x, y, BAG_W - LIST.0 - 18, 28, 7, 0x14FFFFFF);
        p.fill(x + 10, y + 9, 10, 10, 5, if good { 0xFF7FC48A } else { 0xFFE0A040 });
        c.draw_text(x + 30, y + 6, 0xFFE4E8EA, 1, 13, t(name));
        c.draw_text(x + 190, y + 6, 0xFFFFFFFF, 1, 13, &value);
    }
    let after = u.core.after * FULL;
    if after > 20.0 && u.core.flux < 0.05 {
        for (i, line) in wrap(&tf("The core still gives {} kW of heat. Keep the pumps running!", &[&number(after)]), 12, BAG_W - LIST.0 - 30).iter().take(2).enumerate() {
            c.draw_text(ox + LIST.0, oy + LIST.1 + 198 + i as i32 * 16, SOFT, 1, 12, line);
        }
    }
}

/// The rods in their slot. The deeper they hang, the calmer the core.
fn rods(p: &Painter, ox: i32, oy: i32, u: &Unit) {
    let (x, y, wide, high) = (ox + SLOT.0, oy + SLOT.1, SLOT.2, SLOT.3);
    p.text_middle(x + wide / 2, y - 48, 12, SOFT, t("Control rods"));
    p.text_middle(x + wide / 2, y - 32, 15, 0xFFFFFFFF, &tf("{} % in", &[&number(u.core.rods * 100.0)]));
    p.fill(x, y, wide, high, 8, 0xFF10151A);
    // The core glows as much as it works.
    let glow = (u.core.flux * 190.0) as u32;
    p.fill(x + 4, y + 4, wide - 8, high - 8, 6, glow.min(230) << 24 | if u.core.heat > BREAKS { 0xFF7030 } else { 0x50B8FF });
    for i in 0..5 {
        let deep = ((high - 12) as f32 * u.core.rods) as i32;
        p.fill(x + 12 + i * 16, y + 4, 8, deep + 4, 3, 0xFF8E99A2);
        p.fill(x + 13 + i * 16, y + 4, 2, deep + 3, 1, 0x60FFFFFF);
    }
    p.frame(x, y, wide, high, 8, 1.5, 0x60FFFFFF);
    // Where they are going.
    let goal = y + ((high - 6) as f32 * u.wish) as i32;
    p.fill(x - 12, goal, wide + 24, 5, 2, ACCENT);
    let (bx, by) = (ox + STOP.0, oy + STOP.1);
    p.panel(bx, by, STOP.2, STOP.3, 9, 0xFFC8402E, 0xFF9A2C1E);
    p.text_middle(bx + STOP.2 / 2, by + 10, 13, 0xFFFFFFFF, t("Stop at once"));
}

/// A counter in the hand always shows its dial, one in the bag only while it
/// measures something.
pub fn shows(bag: &crate::inventory::Inventory, rays: f32) -> bool {
    bag.selected_block() == Some(crate::block::COUNTER) || rays > 0.02 && bag.count(crate::block::COUNTER) > 0
}

/// The little dial of a radiation counter at the lower right.
pub fn draw_counter(c: &libanyui_client::Canvas, w: u32, h: u32, rays: f32) {
    let p = Painter::new(c);
    let (x, y) = (w as i32 - 100, h as i32 - 150);
    p.panel(x, y, 84, 70, 10, 0xD0343C2E, 0xD0222820);
    dial(&p, x + 42, y + 33, 26, sqrt(rays), 0.3);
}

/// What a boiler lacks, or how it works.
fn boiler(u: &crate::sim::steam::Unit) -> String {
    use crate::sim::steam::HIGH;
    let missing = if u.flue.shut {
        t("The chimney is closed at its top.")
    } else if u.flue.high == 0 {
        t("It needs a chimney: a shaft straight above it with walls on all four sides.")
    } else if u.fire.coal <= 0.0 {
        t("It has no coal. Use coal on it, or lead a belt to it.")
    } else if !u.around.water {
        t("It needs water: a pump with power beside water, or a fountain that flows, within five blocks.")
    } else if u.around.turbines <= 0.0 {
        t("It needs a turbine within five blocks.")
    } else if u.fire.fire <= 0.0 {
        t("Everything is ready. Light it with fire steel or a torch.")
    } else {
        return tf("{} kW from {} pieces of coal. The steam has {} °C, the chimney draws with {} %.", &[&number(u.power), &number(u.fire.coal), &number(u.fire.heat), &number(u.flue.high.min(HIGH) as f32 * 100.0 / HIGH as f32)]);
    };
    String::from(missing)
}

/// What a part of a plant or line tells. Nothing for other blocks.
pub fn note(sim: &Sim, at: Cell, id: block::Id) -> Option<String> {
    let line = sim.circuit.lines.get(&at);
    let load = |[gives, needs]: [f32; 2]| tf("This line gives {} kW, its parts need {} kW.", &[&number(gives), &number(needs)]);
    Some(match id {
        block::CORE | block::CORE_ON => match sim.reactors.units.get(&at) {
            Some(u) if u.core.fuel > 0.76 => tf("The core has {} % of its fuel. There is no room for another rod.", &[&number(u.core.fuel * 100.0)]),
            Some(u) if u.core.fuel > 0.0 => tf("The core has {} % of its fuel. A fuel rod adds 25 %.", &[&number(u.core.fuel * 100.0)]),
            _ => String::from(t("The core is empty. Use a fuel rod on it.")),
        },
        block::MELT => String::from(t("The core has molten. Keep away from it and shut it in with concrete.")),
        block::PUMP => match line {
            Some(l) => load(*l),
            None => String::from(t("A pump stands beside water, next to a cable and within five blocks of a core or boiler.")),
        },
        block::TURBINE => match sim.world.power.get(&at) {
            Some(power) => tf("The turbine gives {} kW.", &[&number(*power)]),
            None => String::from(t("A turbine stands within five blocks of a core or boiler and next to a cable.")),
        },
        block::SUBSTATION | block::SUBSTATION_ON => match sim.world.traction.get(&at) {
            Some(power) if id == block::SUBSTATION_ON => tf("The substation gives {} kW to the wire.", &[&number(*power)]),
            _ => String::from(t("A substation stands next to a cable with power and within eight blocks of an overhead mast.")),
        },
        _ if block::item(id) == block::GANTRY => String::from(t("The mast holds the wire over the track. The next one stands within 24 blocks along the rails.")),
        block::BOILER | block::BOILER_ON => boiler(sim.boilers.units.get(&at)?),
        block::GUARD => String::from(t("Drops the rods by itself when a core within five blocks gets too hot.")),
        block::STATION | block::STATION_ON => match (crate::circuit::town(&sim.world, at), line) {
            (None, _) => String::from(t("This has to stand in a village.")),
            (Some((_, wish)), None) => tf("The village would like {} kW. Lead a cable here.", &[&number(wish)]),
            (Some((_, wish)), Some(_)) => {
                let share = sim.circuit.served.get(&at).copied().unwrap_or(0.0);
                tf("The village would like {} kW and gets {} kW.", &[&number(wish), &number(wish * share)])
            }
        },
        _ => return None,
    })
}
