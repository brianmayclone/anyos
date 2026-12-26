//! The panel of a Tokamak: three sliders, what the ring does, and what it
//! still lacks. Also what its parts tell somebody who touches them.

use alloc::format;
use alloc::string::String;
use anyos_std::i18n::{t, tf};

use super::panel::{dial, number};
use super::{bag_origin, BAG_H, BAG_W};
use crate::block;
use crate::paint::{width, Painter, ACCENT};
use crate::physics::Cell;
use crate::sim::ring::{Unit, COILS, COOLERS, PUMPS, TUBE};
use crate::sim::Sim;
use crate::tokamak::{Event, Wish, BEST, CARRIES, FULL, TURNED};

const SOFT: u32 = 0xFFA8B0B8;
/// Left edges of the three sliders, their top, width and height.
const SLIDERS: [i32; 3] = [30, 104, 178];
const SLOT: (i32, i32, i32) = (132, 44, 256);
const STOP: (i32, i32, i32, i32) = (30, 424, 192, 36);
const DIALS: (i32, i32) = (326, 162);
const LIST: (i32, i32) = (254, 250);

/// What somebody asks for after a click.
pub fn click(w: u32, h: u32, x: i32, y: i32, wish: Wish) -> Option<Wish> {
    let (ox, oy) = bag_origin(w, h);
    let (x, y) = (x - ox, y - oy);
    if (STOP.0..STOP.0 + STOP.2).contains(&x) && (STOP.1..STOP.1 + STOP.3).contains(&y) {
        // The field stays, it takes long to come back.
        return Some(Wish { gas: 0.0, heating: 0.0, ..wish });
    }
    let slider = SLIDERS.iter().position(|l| (l - 8..l + SLOT.1 + 8).contains(&x))?;
    if !(SLOT.0 - 6..SLOT.0 + SLOT.2 + 6).contains(&y) {
        return None;
    }
    let part = ((SLOT.0 + SLOT.2 - y) as f32 / SLOT.2 as f32).clamp(0.0, 1.0);
    let part = (part * 20.0 + 0.5) as i32 as f32 / 20.0;
    let mut out = wish;
    *[&mut out.field, &mut out.gas, &mut out.heating][slider] = part;
    Some(out)
}

fn state(u: &Unit) -> &'static str {
    let (r, p) = (&u.ring, &u.parts);
    if (p.vessels as usize) < TUBE.len() {
        "The ring has a gap. Sixteen vessels stand around the heart."
    } else if (p.coils as usize) < COILS {
        "Coils are missing. One stands on every second vessel, eight in all."
    } else if r.cold >= CARRIES {
        "The coils are too warm. Below 20 K they carry any current."
    } else if r.lit() && u.wish.heating > 0.3 {
        "The gas burns by itself. Switch the heating off!"
    } else if r.lit() {
        "The gas burns like a sun."
    } else if r.fuel <= 0.0 {
        "The tank is empty. Use heavy water on the heart."
    } else if r.field < 0.9 {
        "Ready for the field."
    } else if r.gas < 0.1 {
        "The field is strong. Let gas in and heat it."
    } else {
        "The gas is not hot enough to burn by itself."
    }
}

pub fn draw(c: &libanyui_client::Canvas, w: u32, h: u32, unit: Option<&Unit>, now: u32) {
    let (ox, oy) = bag_origin(w, h);
    let p = Painter::new(c);
    p.panel(ox, oy, BAG_W, BAG_H, 14, 0xF02B2F38, 0xF6191B23);
    p.frame(ox, oy, BAG_W, BAG_H, 14, 1.0, 0x30FFFFFF);
    c.draw_text(ox + 18, oy + 14, 0xFFFFFFFF, 1, 18, t("Ring control"));
    let close = t("E   Close");
    c.draw_text(ox + BAG_W - 18 - width(close, 12), oy + 18, SOFT, 1, 12, close);
    let Some(u) = unit else {
        c.draw_text(ox + 18, oy + 56, SOFT, 1, 13, t("There is no heart of a ring within twelve blocks."));
        return;
    };
    c.draw_text(ox + 18, oy + 45, 0xFFE4E8EA, 1, 13, t(state(u)));

    let r = &u.ring;
    let heating = if u.parts.heaters[1] > 0 { u.wish.heating } else { 0.0 };
    for (i, (name, now, wish, color)) in [("Field", r.field, u.wish.field, 0x5AA0F0), ("Gas", r.gas, u.wish.gas, 0xE070D8), ("Heating", heating, u.wish.heating, 0xF09040)].into_iter().enumerate() {
        let x = ox + SLIDERS[i];
        p.text_middle(x + SLOT.1 / 2, oy + SLOT.0 - 44, 12, SOFT, t(name));
        p.text_middle(x + SLOT.1 / 2, oy + SLOT.0 - 28, 14, 0xFFFFFFFF, &format!("{} %", number(wish * 100.0)));
        p.fill(x, oy + SLOT.0, SLOT.1, SLOT.2, 8, 0xFF10131A);
        let full = ((SLOT.2 - 8) as f32 * now) as i32;
        if full > 2 {
            p.fill(x + 4, oy + SLOT.0 + SLOT.2 - 4 - full, SLOT.1 - 8, full, 6.min(full / 2), 0xD0 << 24 | color);
        }
        p.frame(x, oy + SLOT.0, SLOT.1, SLOT.2, 8, 1.5, 0x50FFFFFF);
        let goal = oy + SLOT.0 + SLOT.2 - 5 - ((SLOT.2 - 8) as f32 * wish) as i32;
        p.fill(x - 6, goal, SLOT.1 + 12, 5, 2, ACCENT);
    }
    let (bx, by) = (ox + STOP.0, oy + STOP.1);
    p.panel(bx, by, STOP.2, STOP.3, 9, 0xFFC8402E, 0xFF9A2C1E);
    p.text_middle(bx + STOP.2 / 2, by + 10, 13, 0xFFFFFFFF, t("Let it go out"));

    let dials = [
        ("Gas", r.heat / (BEST * 2.0), 0.92, tf("{} million °C", &[&number(r.heat)])),
        ("Coils", crate::math::sqrt(r.cold / 300.0), crate::math::sqrt(CARRIES / 300.0), format!("{} K", number(r.cold))),
        ("Pressure", u.out.strain / 1.15, 1.0 / 1.15, format!("{} %", number(u.out.strain * 100.0))),
        ("Electricity", u.out.power / (FULL * TURNED), 1.1, format!("{} kW", number(u.out.power))),
    ];
    for (i, (name, part, red, value)) in dials.into_iter().enumerate() {
        let x = ox + DIALS.0 + i as i32 * 126;
        dial(&p, x, oy + DIALS.1, 48, part, red);
        p.text_middle(x, oy + DIALS.1 - 70, 12, SOFT, t(name));
        p.text_middle(x, oy + DIALS.1 + 55, 14, 0xFFFFFFFF, &value);
    }
    // The gas in its ring, seen from the side.
    let glow = u.glow();
    if glow > 0.05 {
        let beat = (now / 60 % 8) as i32;
        let x = ox + BAG_W - 150;
        p.fill(x, oy + 20, 34 + (beat - 4).abs(), 8, 4, ((glow * 200.0) as u32) << 24 | 0xF078E8);
    }

    let q = &u.parts;
    let share = |has: u8, all: usize| tf("{} of {}", &[&format!("{}", has), &format!("{}", all)]);
    let live = |n: [u8; 2], all: u8| tf("{} of {} under power, {} are enough", &[&format!("{}", n[1]), &format!("{}", n[0]), &format!("{}", all)]);
    let build = u.build();
    let rows = [
        ("Ring", share(q.vessels, TUBE.len()), q.vessels as usize >= TUBE.len()),
        ("Magnet coils", share(q.coils, COILS), q.coils as usize >= COILS),
        ("Coolers", live(q.coolers, COOLERS), q.coolers[1] >= COOLERS),
        ("Heaters", tf("{} of {} under power, {} kW", &[&format!("{}", q.heaters[1]), &format!("{}", q.heaters[0]), &number(build.heaters)]), q.heaters[1] >= 2 || r.lit()),
        ("Water pumps", live(q.pumps, PUMPS), q.pumps[1] >= PUMPS),
        ("Turbines", tf("{} for {} kW of heat", &[&format!("{}", q.turbines), &number(build.turbines)]), build.turbines >= u.out.fusion.max(FULL * 0.5)),
        ("Heavy water", format!("{} %", number(r.fuel * 100.0)), r.fuel > 0.1),
        ("Wall", tf("{} % whole", &[&number((1.0 - r.wear) * 100.0)]), r.wear < 0.5),
    ];
    for (i, (name, value, good)) in rows.into_iter().enumerate() {
        let (x, y) = (ox + LIST.0, oy + LIST.1 + i as i32 * 27);
        p.fill(x, y, BAG_W - LIST.0 - 18, 24, 7, 0x14FFFFFF);
        p.fill(x + 10, y + 7, 10, 10, 5, if good { 0xFF7FC48A } else { 0xFFE0A040 });
        c.draw_text(x + 30, y + 4, 0xFFE4E8EA, 1, 13, t(name));
        c.draw_text(x + 170, y + 4, 0xFFFFFFFF, 1, 13, &value);
    }
}

/// What the parts of a ring tell. Nothing for other blocks.
pub fn note(sim: &Sim, at: Cell, id: block::Id) -> Option<String> {
    let get = |[x, y, z]: Cell| sim.world.get_block(x, y, z);
    let runs = |yes: &'static str, no: &'static str| String::from(t(if crate::sim::ring::runs(&sim.world, at) { yes } else { no }));
    Some(match id {
        block::HEART | block::HEART_ON => match sim.rings.units.get(&at) {
            Some(u) if u.ring.wear > 0.0 => tf("The tank is {} % full, the wall {} % whole. Heavy water fills it, iron mends it.", &[&number(u.ring.fuel * 100.0), &number((1.0 - u.ring.wear) * 100.0)]),
            Some(u) => tf("The tank is {} % full. Heavy water fills it.", &[&number(u.ring.fuel * 100.0)]),
            None => String::from(t("Sixteen vessels stand in a circle of three blocks around the heart, eight coils on them.")),
        },
        block::VESSEL => String::from(t(if crate::tokamak::heart(|c| block::item(get(c)) == block::HEART, at).is_some() { "A part of the ring. Nothing but thin gas is inside." } else { "Vessels stand in a circle of three blocks around the heart of the ring." })),
        block::COIL => String::from(t("A coil stands on every second vessel of the ring, eight in all.")),
        block::COOLER => runs("It pumps the heat out of the coils.", "A cooler needs 60 kW and stands within eight blocks of the heart."),
        block::HEATER => runs("It heats the gas as much as the ring control asks for.", "A heater takes up to 250 kW and stands within eight blocks of the heart."),
        block::STILL => runs("Every 45 seconds it fills a flask with heavy water, if it stands beside water.", "A still stands beside water and needs 20 kW."),
        _ => return None,
    })
}

/// The last event as a word for the log of a scene.
pub fn told(event: Option<Event>) -> &'static str {
    match event {
        Some(Event::Lights) => "lights",
        Some(Event::Quench) => "quench",
        Some(Event::BreaksOff) => "breaks off",
        Some(Event::Cracks) => "cracks",
        None => "-",
    }
}
