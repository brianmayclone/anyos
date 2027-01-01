//! --showcase --figure-study. The game shares the stag with this comparison scene.
//! --twenty repeats the same pair for timing, --previous draws the old skins.
use super::pasture::Meadow;
use super::{camera, Demo, Scene};
use crate::math::*;
use crate::story::{advice::HINTS, Who};
use crate::voices;
use crate::{block, settings::GraphicsQuality, state::GameState};
use alloc::sync::Arc;

pub struct Frame {
    pub at: V3,
    pub yaw: Turn,
    pub meadow: Option<Arc<Meadow>>,
    pub seconds: f32,
    pub twenty: bool,
    pub previous: bool,
    pub simple: bool,
    pub wet: f32,
    pub wind: f32,
    pub mouth: [f32; 2],
}

pub fn scene(s: &mut GameState, twenty: bool, previous: bool, slope: bool) -> Demo {
    let (x, y, z) = s.player.position();
    let [x, y, z] = cell([x, y, z]);
    let (meadow, at, yaw) = if slope && !twenty {
        s.sim.world.ensure_chunks_around(x, z, 4);
        let Some((field, at, yaw)) = Meadow::find(&s.sim.world, x, z) else {
            anyos_std::println!("forger: no grassy hillside for study");
            return scene(s, twenty, previous, false);
        };
        anyos_std::println!("forger: figure-study hillside {:?} yaw {:?}", at, yaw);
        (Some(Arc::new(field)), at, yaw)
    } else {
        for a in -10..=10 {
            for b in -12..=14 {
                for h in -2..=6 {
                    let id = match h {
                        -2 => block::DIRT,
                        -1 => block::GRASS,
                        _ => block::AIR,
                    };
                    s.sim.world.set_block(x + a, y + h, z + b, id);
                }
            }
        }
        (None, [x as f32 + 0.5, y as f32, z as f32 + 0.5], Turn::NONE)
    };
    let line = HINTS
        .iter()
        .find(|h| h.who == Who::Jorin && h.seek == block::COAL_ORE);
    let mut spoken = None;
    let mut turn = None;
    Demo::of(Scene::always(move |_, s, beat| {
        let seconds = (beat.ms % 16000) as f32 * 0.001;
        // Play the original localised hint once as the portrait comes into
        // view. Only its speaker moves his mouth, even if another voice cuts in.
        let cycle = beat.ms / 16000;
        if !twenty && !previous && (4.0..12.0).contains(&seconds) && spoken != Some(cycle) {
            spoken = Some(cycle);
            if let Some(hint) = line {
                let _ = voices::speak(s, hint.who.name(), hint.words);
                turn = Some(voices::turn(s));
            }
        }
        let mouth = if turn == Some(voices::turn(s)) {
            let lips = voices::mouth(s);
            [lips.open, lips.wide]
        } else {
            [0.0; 2]
        };
        let (eye, aim) = if twenty {
            ([0.0, 3.2, -8.0], [0.0, 1.0, 3.0])
        } else if seconds < 4.0 {
            ([0.0, 1.45, -3.4], [0.0, 0.93, 0.0])
        } else if seconds < 12.0 {
            (
                [0.52 + 0.06 * (seconds - 4.0), 1.62, -0.91],
                [0.8, 1.57, 0.0],
            )
        } else {
            ([-1.95, 1.03, -1.72], [-0.73, 0.93, -0.1])
        };
        let mut aim_at = add(at, yaw.apply(aim));
        let mut eye_at = add(at, yaw.apply(eye));
        if let Some(field) = meadow.as_ref() {
            let offset = field.height(aim_at[0], aim_at[2]) - at[1];
            aim_at[1] += offset;
            eye_at[1] += offset;
            if seconds < 4.0 {
                eye_at = add(at, yaw.apply([-0.55, 1.9, -5.0]));
                aim_at[1] += 0.35;
            }
        }
        camera::look(s, sub(eye_at, [0.0, 1.6, 0.0]), aim_at);
        let simple =
            cfg!(target_arch = "wasm32") || s.settings.graphics_quality == GraphicsQuality::Fast;
        let [wx, wz] = s.renderer.weather.wind();
        s.renderer.movers.study = Some(Frame {
            at,
            meadow: meadow.clone(),
            yaw,
            seconds,
            twenty,
            previous,
            simple,
            wet: s.renderer.weather.wet.clamp(0.0, 1.0),
            wind: sqrt(wx * wx + wz * wz),
            mouth,
        });
    }))
}
