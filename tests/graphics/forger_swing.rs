//! Hands, axe and pickaxe while a block is dug.
#![allow(dead_code)]
extern crate alloc;
#[path = "../../libs/libforger/src/block.rs"]
mod block;
#[path = "../../libs/libforger/src/math.rs"]
mod math;
#[path = "../../apps/forger/src/render/swing.rs"]
mod swing;
#[path = "../../apps/forger/src/render/limb.rs"]
mod limb;

use block::ToolKind::{Hand, Pick};
use limb::{Limb, Reach};
use math::*;
use swing::*;

const CELL: [i32; 3] = [1, 2, 3];

/// Dig a whole block at a frame rate. Tells the height of the arms at every
/// picture with the progress.
fn whole(s: &mut Swing, id: block::Id, tool: block::ToolKind, rate: f32) -> Vec<(f32, [f32; 2])> {
    let seconds = block::break_time_seconds(id, tool).unwrap();
    let (mut progress, mut seen) = (0.0f32, Vec::new());
    while progress < 1.0 {
        progress = (progress + 1.0 / rate / seconds).min(1.0);
        s.dig(CELL, id, tool, seconds, progress);
        if progress >= 1.0 {
            s.rest();
        }
        s.step(1.0 / rate);
        seen.push((progress, s.lifts));
    }
    seen
}

#[test]
fn each_material_has_its_tool() {
    for id in [block::WOOD_LOG, block::WOOD_PLANKS, block::CHEST] {
        assert_eq!(held(id, Pick), Held::Axe);
    }
    for id in [block::STONE, block::COBBLESTONE, block::IRON_ORE, block::OBSIDIAN, block::DIRT, block::WATER] {
        assert_eq!(held(id, Pick), Held::Pick);
    }
    for id in [block::LEAVES, block::TORCH] {
        assert_eq!(held(id, Pick), Held::Hands);
    }
    for id in [block::WOOD_LOG, block::STONE, block::DIRT, block::LEAVES] {
        assert_eq!(held(id, Hand), Held::Hands);
    }
}

#[test]
fn the_last_blow_breaks_the_block() {
    for (id, tool) in [(block::STONE, Pick), (block::WOOD_LOG, Pick), (block::DIRT, Hand), (block::STONE, Hand), (block::LEAVES, Hand)] {
        for rate in [20.0, 60.0, 144.0] {
            let mut s = Swing::default();
            for _ in 0..3 {
                let before = s.met;
                let seen = whole(&mut s, id, tool, rate);
                assert_eq!(s.met - before, blows(block::break_time_seconds(id, tool).unwrap()), "{id} at {rate}");
                let last = seen.last().unwrap().1;
                assert!(last[0].min(last[1]) < 0.001, "{id} at {rate}: {last:?}");
            }
        }
    }
}

#[test]
fn every_blow_begins_with_a_raised_arm() {
    let mut s = Swing::default();
    let seen = whole(&mut s, block::WOOD_LOG, Pick, 144.0);
    let n = blows(block::break_time_seconds(block::WOOD_LOG, Pick).unwrap()) as f32;
    for blow in 0..n as u32 {
        let part: Vec<_> = seen.iter().filter(|(p, _)| (p * n) as u32 == blow).collect();
        assert!(part.iter().any(|(_, l)| l[0] > 0.95), "blow {blow}");
    }
    assert_eq!((s.held, s.out), (Held::Axe, 1.0));
}

#[test]
fn hands_take_turns() {
    let mut s = Swing::default();
    let mut low = Vec::new();
    for _ in 0..4 {
        whole(&mut s, block::LEAVES, Hand, 60.0);
        low.push(s.lifts[1] < s.lifts[0]);
    }
    assert!(low.windows(2).all(|w| w[0] != w[1]), "{low:?}");
}

#[test]
fn breaking_off_strikes_nothing_and_ends_out_of_sight() {
    let mut s = Swing::default();
    for i in 1..=10 {
        s.dig(CELL, block::STONE, Pick, 0.5, i as f32 * 0.03);
        s.step(0.016);
    }
    assert!(s.shown());
    let mut before = s.lifts[0];
    for i in 0..90 {
        s.rest();
        s.step(0.016);
        assert!((s.lifts[0] - before).abs() < 0.15, "it jumps at {i}");
        before = s.lifts[0];
    }
    assert_eq!((s.met, s.shown()), (0, false));
}

#[test]
fn changing_the_tool_or_pace_does_not_replay_old_hits() {
    let mut swing = Swing::default();
    let mut dig = |cell, tool, seconds, progress| {
        swing.dig(cell, block::STONE, tool, seconds, progress);
        swing.step(0.016);
        swing.met
    };
    assert_eq!(dig(CELL, Hand, 3.0, 0.62), 6);
    assert_eq!(dig(CELL, Pick, 1.2, 0.62), 6);
    assert_eq!(dig(CELL, Pick, 1.8, 0.63), 6);
    assert_eq!(dig(CELL, Pick, 1.8, 0.67), 7);
    assert_eq!(dig(CELL, Hand, 3.0, 0.71), 8);
    assert_eq!(dig(CELL, Pick, 0.6, 1.0), 9);
    assert_eq!(dig([2, 2, 3], Hand, 0.3, 1.0), 10);
}

#[test]
fn a_tool_goes_down_before_the_next_comes_up() {
    let mut s = Swing::default();
    whole(&mut s, block::WOOD_LOG, Pick, 60.0);
    assert_eq!(s.held, Held::Axe);
    let mut least = 1.0f32;
    for i in 1..=20 {
        s.dig([4, 5, 6], block::STONE, Pick, 0.5, i as f32 * 0.03);
        let before = s.held;
        s.step(0.016);
        if before != s.held {
            assert!(least == 0.0, "changed in sight at {least}");
        }
        least = least.min(s.out);
    }
    assert_eq!(s.held, Held::Pick);
}

#[test]
fn a_new_block_never_makes_the_arm_jump() {
    let mut s = Swing::default();
    let mut before = None;
    for block in 0..5 {
        for (_, lifts) in whole(&mut s, if block % 2 == 0 { block::DIRT } else { block::LEAVES }, Hand, 144.0) {
            if let Some(b) = before.replace(lifts) {
                assert!((0..2).all(|i| (b[i] - lifts[i]).abs() < 0.25), "{b:?} {lifts:?}");
            }
        }
    }
}

#[test]
fn blows_meet_beside_the_middle_and_leave_the_target_in_sight() {
    // On the picture, whose half is this high.
    let on = |p: V3| [p[0] / -p[2] / 0.7002, p[1] / -p[2] / 0.7002];
    for (held, tip) in [(Held::Axe, AXE_TIP), (Held::Pick, PICK_TIP)] {
        let [x, y] = on(tool(held, 0.0).point(tip));
        assert!(x > 0.0 && y < 0.0 && x.abs().max(y.abs()) < 0.12, "{held:?} {x} {y}");
        // All of the way back the head stays off the middle and in narrow
        // windows the end of the blow is still to be seen.
        for i in 4..=10 {
            let [x, y] = on(tool(held, i as f32 * 0.1).point([LONG, 0.0, 0.0]));
            assert!(x.abs().max(y.abs()) > 0.1, "{held:?} {i}: {x} {y}");
        }
        // The hands hold on below the middle, the end is out of the picture.
        assert!(on(tool(held, 0.0).at)[1] < -0.6);
    }
    for side in [1.0f32, -1.0] {
        let [x, y] = on(hand(side, 0.0).point(FINGERS));
        assert!(x * side > 0.0 && y < 0.0 && x.abs().max(y.abs()) < 0.12);
    }
}

#[test]
fn frames_stay_right_handed_and_even() {
    let sound = |t: Turn| {
        let [x, y, z] = t.0;
        assert!(length(sub(cross(x, y), z)) < 0.001 && (length(x) - 1.0).abs() < 0.001 && dot(x, z).abs() < 0.001);
    };
    for i in 0..=20 {
        let lift = i as f32 * 0.05;
        sound(tool(Held::Axe, lift).turn);
        sound(tool(Held::Pick, lift).turn);
        sound(hand(1.0, lift).turn);
        sound(hand(-1.0, lift).turn);
    }
}

#[test]
fn nothing_reaches_into_a_wall() {
    let points = [[0.05, -0.05, -1.1], [0.4, 0.3, -0.6], [0.3, -0.4, -0.7]];
    assert_eq!(nearness(&points, |_| true), 1.0);
    for wall in [0.9f32, 0.6, 0.35] {
        let k = nearness(&points, |p| -p[2] < wall);
        assert!(1.1 * k < wall && 1.1 * k > wall - 0.06, "{wall} {k}");
    }
    // As near as one can get, still before the nearest drawn plane.
    assert!(nearness(&points, |_| false) >= 0.2);
}

/// Both arms at a height of the tool.
fn arms(held: Held, lift: f32) -> ([Reach; 2], Pose) {
    let pose = tool(held, lift);
    (limb::holding(pose.at, pose.turn.0[0], LONG, [0.0; 3]), pose)
}

#[test]
fn fists_close_around_the_handle_with_the_thumb_to_its_head() {
    for (fist, held) in [true, false].into_iter().flat_map(|card| [Held::Axe, Held::Pick].map(|held| (Limb::new(true, card), held))) {
        for i in 0..=10 {
            let (arms, pose) = arms(held, i as f32 * 0.1);
            let head = pose.turn.0[0];
            for arm in &arms {
                // Distances of the skin to the middle of the handle, by the
                // place around it.
                let mut around = [1.0f32; 8];
                for &(p, out, _) in fist.skin.iter().filter(|c| c.0[2] < -0.05) {
                    let p = sub(arm.place(p, out).0, pose.at);
                    let across = sub(p, scale(head, dot(p, head)));
                    let (y, z) = (dot(across, pose.turn.0[1]), dot(across, pose.turn.0[2]));
                    let part = ((atan2(y, z) / core::f32::consts::TAU + 1.0) * 8.0) as usize % 8;
                    around[part] = around[part].min(length(across));
                }
                let near = around.iter().filter(|d| **d < 0.03).count();
                assert!(near >= 6, "{held:?} {i}: the fist is open, {around:?}");
                assert!(around.iter().all(|d| *d > 0.008), "{held:?} {i}: the handle goes through the hand, {around:?}");
                let thumb = arm.place([-0.045, -0.02, -0.05], [0.0, 1.0, 0.0]).0;
                let little = arm.place([0.033, 0.0, -0.08], [0.0, 1.0, 0.0]).0;
                assert!(dot(sub(thumb, little), head) > 0.05, "{held:?} {i}: the thumb is at the wrong end");
            }
        }
    }
}

#[test]
fn wrists_bend_as_far_as_wrists_do() {
    for i in 0..=20 {
        let lift = i as f32 * 0.05;
        let open = [1.0f32, -1.0].map(|side| hand(side, lift));
        for all in [arms(Held::Axe, lift).0, arms(Held::Pick, lift).0, limb::scooping(open.map(|p| (p.at, p.turn)), [0.0; 3])] {
            for arm in all {
                assert!(arm.straight() > 0.8, "{lift}: {}", arm.straight());
                // Right-handed frames, or the skin would be inside out.
                let [x, y, z] = arm.turn.0;
                assert!(length(sub(cross(x, y), z)) < 0.001);
            }
        }
    }
}

#[test]
fn arms_come_from_below_and_leave_the_picture_free() {
    let on = |p: V3| [p[0] / -p[2] / 0.7002, p[1] / -p[2] / 0.7002];
    for held in [Held::Axe, Held::Pick] {
        for i in 0..=10 {
            let (arms, _) = arms(held, i as f32 * 0.1);
            for arm in &arms {
                assert!(on(arm.wrist)[1] < -0.45, "{held:?} {i}: {:?}", on(arm.wrist));
                // The end of the sleeve is never seen.
                let end = arm.place([0.0, 0.03, 0.4], [0.0, 1.0, 0.0]).0;
                assert!(end[2] > -0.1 || on(end)[1] < -1.0, "{held:?} {i}: {:?}", on(end));
            }
        }
    }
}

#[test]
fn hands_do_not_roll_around_the_handle() {
    for held in [Held::Axe, Held::Pick] {
        for i in 0..40 {
            let [a, b] = [i, i + 1].map(|i| arms(held, i as f32 * 0.025).0.map(|arm| arm.turn.0[1]));
            for side in 0..2 {
                assert!(dot(a[side], b[side]) > 0.98, "{held:?} {i} {side}");
            }
            // The right arm stays at the right of the left one, and each palm
            // on its own side.
            assert!(a[0][0] > 0.2 && a[1][0] < 0.2, "{held:?} {i}: {a:?}");
        }
    }
}

#[test]
fn skin_and_sleeve_are_closed_and_look_outwards() {
    for (closed, card) in [(false, true), (true, true), (false, false), (true, false)] {
        let limb = Limb::new(closed, card);
        for (what, mesh, most) in [("skin", &limb.skin, if card { 9000 } else { 6000 }), ("sleeve", &limb.sleeve, if card { 6000 } else { 3000 })] {
            let count = mesh.len() / 3;
            assert!((1000..most).contains(&count), "{what}: {count}");
            let wrong = mesh.chunks_exact(3).filter(|t| {
                let n = cross(sub(t[1].0, t[0].0), sub(t[2].0, t[0].0));
                dot(n, t[0].1) + dot(n, t[1].1) + dot(n, t[2].1) < 0.0
            });
            assert!(wrong.count() * 200 < count, "{what}");
        }
    }
}
