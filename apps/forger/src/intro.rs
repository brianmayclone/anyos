//! The journey to Eikdal. Only the viewpoint moves. Neither elapsed time nor
//! input reaches the simulation until the player opens the letter.

mod route;

use crate::math::{add, atan2, length, scale, sub, V3};
use crate::paint::{width, wrap, Painter, ACCENT, TEXT};
use crate::state::{AppMode, GameState};
use crate::story::prologue::{LINES, TELLER};
use anyos_std::i18n::t;

pub struct Intro {
    shots: [route::Shot; LINES.len()],
    replay: bool,
    hour: f32,
    line: usize,
    since: u32,
    duration: u32,
}

pub fn start(s: &mut GameState, replay: bool) {
    let (x, y, z) = s.player.eye_position();
    let Some(shots) = route::shots(&s.sim.world, [x, y, z], s.player.yaw) else {
        return leave(s, replay);
    };
    crate::input::release_mouse(s);
    s.outside = false;
    s.sim.rails.refresh_view();
    let hour = crate::clock::hour(anyos_std::sys::uptime_ms());
    s.intro = Some(Intro {
        shots,
        replay,
        hour,
        line: 0,
        since: 0,
        duration: 0,
    });
}

fn leave(s: &mut GameState, replay: bool) {
    if replay {
        // A preview never has an id. No save or index entry is made.
        s.in_world = false;
        s.preview_height = 0.0;
        s.app_mode = AppMode::Campaign;
        crate::menu::refresh_menu_state(s);
    } else {
        crate::theatre::greet(s);
    }
}

pub fn finish(s: &mut GameState) {
    if let Some(intro) = s.intro.take() {
        crate::voices::hush(s);
        crate::clock::set_day(s.settings.day_seconds(), intro.hour);
        leave(s, intro.replay);
    }
}

pub struct View {
    pub eye: V3,
    pub yaw: f32,
    pub pitch: f32,
    pub center: V3,
    pub ahead: V3,
}

/// Prioritise the land in front of the lens, including the subject of a long shot.
fn center((eye, target): (V3, V3)) -> V3 {
    add(eye, scale(sub(target, eye), 0.6))
}

pub fn next(s: &mut GameState, now: u32) -> Option<View> {
    let speaks = crate::voices::heard(s);
    let intro = s.intro.as_mut()?;
    if speaks && intro.duration != 0 {
        // A recording that came late is still heard to its end.
        intro.duration = intro.duration.max(now.wrapping_sub(intro.since) + 700);
    }
    if intro.duration != 0 && now.wrapping_sub(intro.since) >= intro.duration {
        intro.line += 1;
        if intro.line == LINES.len() {
            finish(s);
            return None;
        }
        intro.duration = 0;
    }
    if intro.duration == 0 {
        // The memory of Eikdal at dusk gives way to the morning of arrival.
        // Leave the game's day length and start time untouched after the film.
        let hour = match intro.line {
            0 => 15.0,
            1 => 16.0,
            2 => 17.0,
            3 => 18.8,
            4 => 7.0,
            5 => 8.0,
            _ => intro.hour,
        };
        crate::clock::set_day(3600, hour);
        let line = LINES[intro.line];
        let voice = crate::voices::speak(s, TELLER, line).unwrap_or(0);
        let intro = s.intro.as_mut()?;
        intro.duration = 9_500.max(55 * t(line).chars().count() as u32).max(voice + 700);
        intro.since = now;
    }
    let i = s.intro.as_ref()?;
    let fraction = now.wrapping_sub(i.since) as f32 / i.duration as f32;
    let (eye, target) = i.shots[i.line].view(fraction);
    let [x, y, z] = sub(target, eye);
    Some(View {
        eye,
        yaw: atan2(x, -z),
        pitch: atan2(-y, length([x, 0., z])),
        center: center((eye, target)),
        ahead: center(i.shots[(i.line + 1).min(LINES.len() - 1)].view(0.5)),
    })
}

pub fn draw(p: &Painter, i: &Intro) {
    let elapsed = anyos_std::sys::uptime_ms().wrapping_sub(i.since);
    // Dip to black at cuts, but let the final view pass directly into play.
    let left = if i.line + 1 == LINES.len() {
        u32::MAX
    } else {
        i.duration.saturating_sub(elapsed)
    };
    let fade = 420u32.saturating_sub(elapsed.min(left));
    if fade != 0 {
        p.fill(0, 0, p.w, p.h, 0, (fade * 255 / 420) << 24);
    }
    let size = if p.w < 640 {
        14
    } else if p.w < 1050 {
        17
    } else {
        20
    };
    let lines = wrap(t(LINES[i.line]), size, (p.w - 64).clamp(100, 850));
    let wide = lines.iter().map(|line| width(line, size)).max().unwrap_or(0) + 32;
    let row = size as i32 + 7;
    let h = row * lines.len() as i32 + 20;
    let y = p.h - h - p.h / 14;
    p.fill((p.w - wide) / 2, y, wide, h, 9, 0xD0101418);
    for (n, line) in lines.iter().enumerate() {
        p.text_middle(p.w / 2, y + 10 + row * n as i32, size, TEXT, line);
    }
    let skip = t("Skip");
    let w = width(skip, 14) + 24;
    p.fill(p.w - w - 16, 16, w, 32, 8, 0xCB101418);
    p.text_middle(p.w - w / 2 - 16, 23, 14, TEXT, skip);
    let progress = (i.line as f32 + elapsed as f32 / i.duration as f32) / LINES.len() as f32;
    p.fill(0, p.h - 3, (p.w as f32 * progress.min(1.0)) as i32, 3, 0, ACCENT);
}
