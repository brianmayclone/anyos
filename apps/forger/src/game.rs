//! One step and one picture of the running game: input, session, world around
//! the player, sound, and what the renderer and the pages get to see.

use crate::block;
use crate::inventory::Inventory;
use crate::mesh;
use crate::player;
use crate::state::{AppMode, MiningTarget, STATE};
use libgl_client as gl;

use crate::survival::STEP;

pub fn game_tick() {
    let s = unsafe { STATE.as_mut().unwrap() };

    update_canvas_size(s);

    match s.app_mode {
        _ if s.intro.is_some() => run_intro(s),
        AppMode::InGame => run_ingame_tick(s),
        _ if s.in_world => run_paused_tick(s),
        _ => run_menu_preview_tick(s),
    }
    crate::advice::tick(s);
    crate::reader::step(s, anyos_std::sys::uptime_ms());
    crate::voices::tick(s);
    crate::audio::tick(s);
}

pub fn sync_selected_block(inventory: &Inventory, player: &mut player::Player) {
    player.selected_block = inventory.selected_block().unwrap_or(block::AIR);
}

pub fn reset_mining(s: &mut crate::state::GameState) {
    s.mining_target = None;
    s.mining_progress = 0.0;
    s.renderer.movers.grasp.swing.rest();
    s.renderer.movers.grasp.progress = 0.0;
}

pub fn update_canvas_size(s: &mut crate::state::GameState) {
    // The logical canvas owns the row stride even in fullscreen at high DPI.
    let cur_w = s.canvas.get_stride();
    let cur_h = s.canvas.get_height();
    let was = [s.fb_w, s.fb_h];
    if cur_w > 0 && cur_h > 0 && (cur_w != s.canvas_w || cur_h != s.canvas_h) {
        s.canvas_w = cur_w;
        s.canvas_h = cur_h;
        s.upscale_buffer.resize((cur_w * cur_h) as usize, 0);
    }
    size_picture(s);
    if [s.fb_w, s.fb_h] != was {
        libgl_client::gl_resize(s.fb_w, s.fb_h);
        libgl_client::viewport(0, 0, s.fb_w as i32, s.fb_h as i32);
    }
}

/// How many points the picture of the game has below the menus.
pub fn size_picture(s: &mut crate::state::GameState) {
    let canvas = [s.canvas_w, s.canvas_h];
    s.renderer.canvas = canvas;
    [s.fb_w, s.fb_h] = crate::display::picture(canvas).map(|n| crate::touch::shrunk(n / s.render_divisor).max(1));
}

fn report_frames(s: &mut crate::state::GameState, now: u32, elapsed: u32) {
    s.fps_display = s.fps_frame_count * 1000 / elapsed;
    let worst = core::mem::take(&mut s.fps_worst);
    if s.fps_log {
        let line = alloc::format!(
            "[forger/fps] t={}ms elapsed={} frames={} fps={} hw={} game={} size={}x{} worst={} land={:?} moving={} at={:?} runs={}",
            now,
            elapsed,
            s.fps_frame_count,
            s.fps_display,
            gl::get_hw_backend() as u32,
            (s.app_mode == AppMode::InGame) as u32,
            s.fb_w,
            s.fb_h,
            worst,
            s.renderer.stock(),
            s.renderer.movers.vertices.len() / crate::mesh::FLOATS_PER_VERTEX,
            s.player.position(),
            s.player.gait.fast as u32,
        );
        s.quiet.say(line);
    }
    if let Some(line) = s.renderer.phases.report(elapsed, s.fps_frame_count) {
        s.quiet.say(line);
    }
    if s.app_mode == AppMode::InGame {
        s.quiet.second();
        s.measure.second(s.fps_frame_count, elapsed, worst, gl::get_hw_backend());
    }
    s.fps_frame_count = 0;
    s.fps_last_ms = now;
}

fn run_menu_preview_tick(s: &mut crate::state::GameState) {
    let now = anyos_std::sys::uptime_ms();
    if s.session.online() {
        crate::session::read(s);
        if s.in_world {
            return;
        }
    }
    crate::menu::look_for_games(s, now);
    s.renderer.movers.vertices.clear();
    s.renderer.movers.marks.clear();
    s.renderer.smoke.clear();
    s.renderer.fires.clear();
    // Around the village next to where players begin.
    let world = &s.sim.world;
    let village = world.site(world.start.0, world.start.1);
    let (x0, z0) = village.map_or(world.start, |v| (v.pos[0], v.pos[2]));
    let orbit = now as f32 * 0.00012;
    let cam_x = x0 as f32 + gl::cos(orbit) * 30.0;
    let cam_z = z0 as f32 + gl::sin(orbit) * 30.0;
    let (cx, cz) = (player::floor(cam_x), player::floor(cam_z));
    // A slow machine shows few pictures, so each brings more of the land.
    let spare = (now.wrapping_sub(s.preview_ms) / 3).clamp(5, 150);
    s.preview_ms = now;
    let left = move |share: u32| (now.wrapping_add(spare * share / 2)).wrapping_sub(anyos_std::sys::uptime_ms()) as i32 > 0;
    let mut first = true;
    s.sim.world.stream_while(&[(x0, z0, 4)], |x, z| s.renderer.remove_chunk(x, z), || core::mem::replace(&mut first, false) || left(1));
    // What lies before the camera comes first. The land ends well before this radius.
    while mesh_dirty(s, (cx >> 4, cz >> 4), 6) && left(2) {}
    // Stay above hills and trees on the way.
    let top = (-6..=6)
        .step_by(3)
        .flat_map(|x| (-6..=6).step_by(3).map(move |z| (cx + x, cz + z)))
        .map(|(x, z)| s.sim.world.top(x, z))
        .max()
        .unwrap_or(70);
    let goal = top.max(70) as f32 + 9.0;
    s.preview_height += (goal - s.preview_height) * if s.preview_height == 0.0 { 1.0 } else { 0.02 };
    let cam_y = s.preview_height;
    show_weather(s, [cam_x, cam_y, cam_z], now);
    // Look back toward the generated chunks as the camera orbits them.
    s.renderer.yaw = orbit - gl::PI * 0.5;
    s.renderer.pitch = 0.36;
    s.renderer.render(
        &s.sim.world,
        [cam_x, cam_y, cam_z],
        s.fb_w,
        s.fb_h,
        s.shadows && s.settings.graphics_quality_index() >= 1,
        now,
    );
    blit_frame_to_canvas(s, false);

    let elapsed = now.wrapping_sub(s.fps_last_ms);
    s.fps_frame_count += 1;
    if elapsed >= 1000 {
        report_frames(s, now, elapsed);
    }
}

/// Prepare the next view while this one plays. Keep the start loaded so
/// skipping a distant shot never leaves the player over an empty landscape.
fn run_intro(s: &mut crate::state::GameState) {
    let now = anyos_std::sys::uptime_ms();
    let Some(view) = crate::intro::next(s, now) else { return };
    let center = |p: crate::math::V3| (player::floor(p[0]), player::floor(p[2]), 3);
    let here = center(view.center);
    let next = center(view.ahead);
    let (x, z) = s.sim.world.start;
    s.sim.world.stream_around(&[here, next, (x, z, 2)], 1, |x, z| s.renderer.remove_chunk(x, z));
    let mesh = |s: &mut crate::state::GameState, (x, z, _): (i32, i32, i32), radius| {
        mesh_dirty(s, (x >> 4, z >> 4), radius)
    };
    for (place, radius) in [(here, 1), (next, 1), (here, 2), (next, 2)] {
        if mesh(s, place, radius) {
            break;
        }
    }
    s.renderer.yaw = view.yaw;
    s.renderer.pitch = view.pitch;
    s.renderer.fov = crate::render::FOV;
    s.renderer.movers.eye = view.eye;
    s.renderer.movers.gaze = crate::render::detail::Gaze {
        eye: view.eye, yaw: view.yaw, pitch: view.pitch, around: s.renderer.traced.on,
    };
    show_movers(s, now);
    show_weather(s, view.eye, now);
    s.renderer.render(&s.sim.world, view.eye, s.fb_w, s.fb_h, s.shadows, now);
    blit_frame_to_canvas(s, false);
}

/// The world below the menu. It stands still unless others are in it.
fn run_paused_tick(s: &mut crate::state::GameState) {
    let now = anyos_std::sys::uptime_ms();
    if s.session.online() {
        crate::session::read(s);
        if !s.in_world {
            return;
        }
        advance(s, now);
        stream(s);
        show_movers(s, now);
    }
    let (mut x, mut y, mut z) = s.player.eye_position();
    if let Some(berth) = s.abed.and_then(|bed| crate::sim::beds::berth(&s.sim.world, bed)) {
        [x, y, z] = berth.eye().0;
    }
    show_weather(s, [x, y, z], now);
    s.renderer.yaw = s.player.yaw;
    s.renderer.pitch = s.player.pitch;
    s.renderer.render(&s.sim.world, [x, y, z], s.fb_w, s.fb_h, s.shadows, now);
    blit_frame_to_canvas(s, false);
    if !s.session.online() {
        // Time in the menu is no time in the world.
        s.clock = crate::survival::Clock::default();
    }
}

fn simulate(s: &mut crate::state::GameState) {
    s.sim.world.swing(STEP);
    if s.vitals.dead.is_some() {
        // Nobody presses a key in a scene.
        if s.demo.is_some() {
            crate::death::end(s);
        }
        return;
    }
    crate::session::ride(s);
    crate::slumber::step(s);
    let rides = s.player.seat.is_some();
    let (x, y, z) = s.player.position();
    let wet = s
        .sim
        .world
        .is_under([x, y + 0.3, z])
        && !rides;
    let ladder = |y: f32| block::item(s.sim.world.get_block(player::floor(x), player::floor(y), player::floor(z))) == block::LADDER;
    let climbs = !rides && !wet && (ladder(y + 0.1) || ladder(y + 1.0));
    // Whoever gives the gear away does not wear it any more.
    s.vitals.breath.worn &= s.inventory.count(block::GEAR) > 0;
    s.vitals.suit &= s.inventory.count(block::SUIT) > 0;
    s.vitals.armour &= s.inventory.count(block::ARMOUR) > 0;
    s.player.fins = s.vitals.breath.worn;
    s.player.carried = s.sim.carries([x, y, z]);
    let floor = s.sim.machines.lifts.floor([x, y, z]);
    if !s.on_lift && floor.is_some() {
        crate::session::on_a_lift(s);
    }
    s.on_lift = floor.is_some();
    let hull = if rides { Default::default() } else { crate::physics::hull::meet(&s.sim.rails.seen, [x, y, z], STEP) };
    s.player.shove = hull.shove;
    if let Some((_, way)) = hull.floor {
        s.player.carried = way;
    }
    s.player.floor = floor.or(hull.floor.map(|f| f.0)).or_else(|| s.sim.world.ice_floor([x, y, z]).filter(|_| !rides));
    s.player.lid = s.sim.world.ice_lid([x, y, z]).filter(|_| !rides);
    s.player.sticks = !rides && s.sim.in_lava([x, y + 0.3, z]);
    let swims = wet || s.player.sticks;
    s.player.update(&s.sim.world, STEP, swims, climbs);
    crate::frost::step(s, wet);
    let (x, y, z) = s.player.position();
    let deck = s.sim.bodies.moored.below([x, y, z]).filter(|_| !rides);
    s.sway.follow(deck.map(|ship| crate::math::sub(ship.point([x, y, z]), [x, y, z])), STEP);
    let (x, y, z) = s.player.eye_position();
    let dives = s.sim.world.is_under([x, y, z]);
    s.vitals.stuffy = !dives && s.sim.world.lines.stale([x, y, z].map(player::floor));
    let submerged = dives || s.vitals.stuffy;
    if s.vitals.step(
        y - player::EYE_HEIGHT,
        rides || s.player.on_ground(),
        swims || climbs,
        submerged,
    ) {
        crate::death::begin(s, s.vitals.dead.unwrap_or_default());
    }
    s.rescue_notice = s.rescue_notice.saturating_sub(1);
}

/// Somebody new has done something. A finished step is remembered.
pub fn learn(s: &mut crate::state::GameState, deed: crate::lessons::Deed) {
    if s.lessons.did(deed, 1.0) {
        learnt(s);
    }
}

fn learnt(s: &mut crate::state::GameState) {
    s.settings.keep_lessons(s.lessons.done);
    if let Some(sound) = &mut s.sound {
        sound.near(crate::audio::sounds::CLICK, 0.6);
    }
}

/// See what somebody new tries. A shown scene teaches nothing.
fn watch_lessons(s: &mut crate::state::GameState) {
    if s.demo.is_some() || crate::theatre::reads(s) || s.lessons.next().is_none() {
        return;
    }
    let (x, y, z) = s.player.position();
    let now = crate::lessons::Pose {
        place: [x, y, z],
        gaze: [s.player.yaw, s.player.pitch],
        slot: s.inventory.selected_slot(),
    };
    if s.lessons.watch(now) {
        learnt(s);
    }
}

/// Run the world up to now. Returns the number of steps.
fn advance(s: &mut crate::state::GameState, now: u32) -> u32 {
    let steps = s.clock.steps(now);
    watch_lessons(s);
    // Rummaging in the supplies stops a world without others.
    if !s.backpack || s.lab.is_some() || s.session.online() {
        for _ in 0..steps {
            simulate(s);
            crate::session::step(s);
            crate::eruption::feel(s, STEP);
            crate::session::follow(s);
            crate::session::look_at_goals(s);
            crate::session::heed_alarm(s);
            crate::session::heed_ring(s);
        }
    }
    steps
}

/// Land around everybody, and meshes where the player of this machine is.
fn stream(s: &mut crate::state::GameState) {
    let (px, _, pz) = s.player.position();
    let (px, pz) = (player::floor(px), player::floor(pz));
    let view = ((s.renderer.fog_distance / 16.0) as i32 + 1).min(s.renderer.max_chunk_radius());
    // One ring more than is drawn, so that every border is known.
    let mut places = alloc::vec![(px, pz, view + 1)];
    if let crate::session::Session::Host { server, .. } = &s.session {
        places.extend(server.people().map(|p| (player::floor(p.pos[0]), player::floor(p.pos[2]), 3)));
    }
    // Whoever wants to see far has a fast machine, its spare time builds land.
    let start = anyos_std::sys::uptime_ms();
    let until = start.wrapping_add(if view > 8 { 5 } else { 0 });
    let mut first = true;
    let spare = move || {
        let left = until.wrapping_sub(anyos_std::sys::uptime_ms()) as i32;
        core::mem::replace(&mut first, false) || left > 0
    };
    s.sim.world.stream_while(&places, |x, z| s.renderer.remove_chunk(x, z), spare);
    // At least one, however long the land took, and more while there is time.
    let until = start.wrapping_add(5);
    while mesh_dirty(s, (px >> 4, pz >> 4), view) && until.wrapping_sub(anyos_std::sys::uptime_ms()) as i32 > 0 {}
}

/// A new mesh for the nearest changed chunk. False if nothing is left to do.
fn mesh_dirty(s: &mut crate::state::GameState, (px, pz): (i32, i32), view: i32) -> bool {
    let world = &s.sim.world;
    let next = world
        .chunks
        .iter()
        .filter_map(|(&key, chunk)| chunk.dirty.then_some(key))
        .chain(s.renderer.rooms_changed((px, pz)))
        .map(|(x, z)| ((x - px).pow(2) + (z - pz).pow(2), x, z))
        .filter(|&(_, x, z)| (x - px).abs().max((z - pz).abs()) <= view && world.enclosed(x, z))
        .min();
    let Some((_, cx, cz)) = next else { return false };
    let mut m = mesh::viewed(world, cx, cz, mesh::within_reach((px, pz), (cx, cz)));
    if s.renderer.shades_far() {
        let (first, count) = m.ranges.all(mesh::Kind::Terrain);
        let own = first as usize * mesh::FLOATS_PER_VERTEX..(first + count) as usize * mesh::FLOATS_PER_VERTEX;
        mesh::sunlight::mark(&s.sim.world, cx, cz, &mut m.vertices[own]);
    }
    s.renderer.upload_chunk(cx, cz, m);
    if let Some(chunk) = s.sim.world.chunks.get_mut(&(cx, cz)) {
        chunk.dirty = false;
    }
    true
}

/// A place behind the own vehicle, the swimmer or somebody in a suit or armour, before any wall.
fn look_from_outside(s: &mut crate::state::GameState, now: u32) -> [f32; 3] {
    use crate::math::{scale, sin_cos};
    let (x, y, z) = s.player.eye_position();
    let [ox, oy, oz] = [x, y, z];
    let world = &s.sim.world;
    if let Some((_, course)) = s.player.seat {
        s.player.yaw = s.chase.turn(|x, y, z| world.is_solid(x, y, z), [x, y, z], [s.player.yaw, s.player.pitch], course, now);
    }
    let (up, level) = sin_cos(-s.player.pitch);
    let (side, ahead) = sin_cos(s.player.yaw);
    let back = scale([side * level, up, -ahead * level], -1.0);
    // Beside the wire, not in it, where there is room.
    let electric = crate::session::engine(s).is_some_and(|e| e.kind == block::EXPRESS);
    let beside = [x + ahead * 1.9, y + 0.9, z + side * 1.9];
    let [bx, by, bz] = beside.map(player::floor);
    let [x, y, z] = if electric && !world.is_solid(bx, by, bz) { beside } else { [x, y, z] };
    let most = if s.player.seat.is_some() { 8.0 } else { 3.25 };
    // Below water it stays there, else it would show the land with the sight of a diver.
    let [cx, cy, cz] = [x, y, z].map(player::floor);
    let air = (cy..cy + 40).find(|&up| world.get_block(cx, up, cz) == block::AIR);
    let roof = air.filter(|&up| up > cy && s.player.seat.is_none()).map_or(f32::MAX, |up| up as f32 - 0.4);
    let at = s.chase.follow(|x, y, z| world.is_solid(x, y, z), [x, y, z], back, most, roof, now);
    // Between walls the camera would end up in the vehicle.
    if s.chase.cramped() && s.player.seat.is_some() { [ox, oy, oz] } else { at }
}

fn show_movers(s: &mut crate::state::GameState, now: u32) {
    let (x, y, z) = s.player.position();
    let [x, y, z] = crate::math::add([x, y, z], s.sway.shift);
    let mut others = crate::session::others(s);
    // Nobody wants to look into a head that stands in the same place.
    others.retain(|o| crate::math::length(crate::math::sub(o.pos, [x, y, z])) > 0.7);
    // In a narrow tunnel the eye comes so close that only a neck would show.
    let far = crate::math::length(crate::math::sub(s.renderer.movers.eye, [x, y + player::EYE_HEIGHT, z]));
    if s.outside && far > 1.6 {
        let (id, name) = (crate::session::own(s), alloc::string::String::new());
        others.push(crate::session::Shown { id, name, pos: [x, y, z], yaw: s.player.yaw, pitch: 0.0, stride: 0.0, gear: s.vitals.outfit(), bed: s.abed });
    }
    let me = (crate::session::own(s), [x, y, z], crate::net::server::turned(s.player.yaw));
    // Rods of everybody who fishes, and the own one as soon as it is in the hand.
    let mut rods: alloc::vec::Vec<_> = others.iter().filter(|o| s.sim.angling.line(o.id).is_some()).map(|o| (o.id, o.pos, crate::net::server::turned(o.yaw))).collect();
    // Digging takes both hands.
    let digs = s.renderer.movers.grasp.swing.shown() && !s.outside;
    if s.inventory.selected_block() == Some(block::ROD) && (!digs || s.sim.angling.line(me.0).is_some()) && s.player.seat.is_none() && !crate::angling::dives(&s.sim.world, me.1) {
        rods.push(me);
    }
    // Those at the lake: in the hands of who sits there, or in their forks.
    let cove = s.sim.world.lines.cove().filter(|c| crate::math::length(crate::math::sub(c.pos.map(|v| v as f32), [x, y, z])) < 90.0);
    if let Some(cove) = cove {
        for i in 0..2 {
            let there = |at: [f32; 3]| cove.sits(at) == Some(i);
            if there(me.1) {
                rods.push(me);
            } else if let Some(o) = others.iter().find(|o| there(o.pos)) {
                rods.retain(|r| r.0 != o.id);
                rods.push((o.id, o.pos, crate::net::server::turned(o.yaw)));
            } else {
                rods.push((crate::sim::pair::RESTS + i as u32, cove.rest(i), crate::land::cove::AHEAD));
            }
        }
    }
    // Bows of everybody who aims, and the own one in the hand.
    let look = |yaw: f32, pitch: f32| {
        let ((sy, cy), (sp, cp)) = (crate::math::sin_cos(yaw), crate::math::sin_cos(pitch));
        [sy * cp, -sp, -cy * cp]
    };
    let mut bowmen: alloc::vec::Vec<_> = others.iter().filter(|o| s.sim.archery.pull(o.id) > 0.0).map(|o| ([o.pos[0], o.pos[1] + player::EYE_HEIGHT, o.pos[2]], look(o.yaw, o.pitch), s.sim.archery.pull(o.id))).collect();
    if s.inventory.selected_block() == Some(block::BOW) && !digs && s.player.seat.is_none() {
        bowmen.push(([x, y + player::EYE_HEIGHT, z], look(s.player.yaw, s.player.pitch), s.sim.archery.pull(me.0)));
    }
    let grasp = &mut s.renderer.movers.grasp;
    grasp.look = (!s.outside && s.player.seat.is_none()).then(|| look(s.player.yaw, s.player.pitch));
    (grasp.gear, grasp.own) = (s.vitals.outfit(), me.0);
    let mood = crate::plants::swarm::Mood { hour: crate::clock::hour(now), ..s.sim.mood() };
    let mood = if s.settings.weather { mood } else { crate::plants::swarm::Mood { season: 1.4, cold: 0.0, fall: 0.0, wind: 0.0, ..mood } };
    let angry: alloc::vec::Vec<_> = s.sim.plants.bees.angry.iter().map(|a| crate::sim::middle(a.0)).collect();
    s.renderer.swarm(&s.sim.world, &mood, s.renderer.movers.eye, &angry, now);
    s.renderer.movers.damp.land = if s.settings.weather { s.sim.weather.wet } else { 0.0 };
    s.renderer.movers.build(&s.sim.world, &s.sim.bodies, &s.sim.machines.lifts, &s.sim.life, &others, &s.sim.rails.seen, &s.sim.angling, &rods, &s.sim.archery, &bowmen, me, now);
    let wind = s.sim.weather.wind().map(|v| v * 1.3);
    s.renderer.movers.wind = s.sim.weather.wind();
    let falls = matches!(s.sim.weather.kind, crate::weather::Kind::Rain | crate::weather::Kind::Storm);
    s.renderer.movers.sky = crate::prints::Sky { white: s.sim.weather.snow > 0.3, falls };
    let fires: alloc::vec::Vec<_> = s.sim.world.engines.iter().filter(|c| block::fuel(s.sim.world.get_block(c[0], c[1], c[2])).is_some_and(|n| n > 0)).map(|c| [0, 1, 2].map(|k| c[k] as f32 + crate::mesh::furniture::CHIMNEY[k])).collect();
    s.renderer.smoke.step(&s.sim.rails.seen, &fires, [x, y, z], wind, now);
    show_fires(s, [x, y, z], wind, now);
    crate::eruption::show(s, wind);
    show_feast(s, [x, y, z], wind, now);
    show_breath(s, &others, now);
    crate::wake::show(s, &others, now);
}

/// Rockets over the village while the end of the story is told.
fn show_feast(s: &mut crate::state::GameState, eye: [f32; 3], wind: [f32; 2], now: u32) {
    let feast = s.campaign.as_ref().and_then(|c| c.sun.finale.as_ref()).is_some_and(|f| f.feast());
    let well = s.sim.world.village(eye[0] as i32, eye[2] as i32).map(|v| v.pos.map(|c| c as f32)).unwrap_or(eye);
    let dt = (now.wrapping_sub(core::mem::replace(&mut s.feast, now)) as f32 * 0.001).min(0.1);
    for (at, amount, force) in s.sim.bodies.sprays.drain(..) {
        s.renderer.spray.burst(at, amount, force, &mut s.renderer.smoke);
    }
    for (id, at, amount) in s.sim.bodies.clouds.drain(..) {
        s.renderer.spray.cloud(id, at, amount);
    }
    s.renderer.spray.step(&s.sim.world, dt);
    crate::caverns::step(s, dt);
    crate::tinkle::step(s, dt);
    crate::treesnow::step(s, dt);
    s.renderer.fireworks.step(feast.then_some(well), wind, dt);
    if let Some(sound) = &mut s.sound {
        for at in &s.renderer.fireworks.bangs {
            sound.at(crate::audio::sounds::EXPLOSION, *at, 0.5, 220.0);
        }
    }
}

/// Bubbles of all who dive, and what a diver sees.
fn show_breath(s: &mut crate::state::GameState, others: &[crate::session::Shown], now: u32) {
    use crate::render::bubbles::Diver;
    let me = crate::session::own(s);
    let world = &s.sim.world;
    let ahead = crate::net::server::turned;
    let mut divers: alloc::vec::Vec<_> = others
        .iter()
        .filter(|o| crate::angling::dives(world, o.pos))
        .map(|o| Diver { id: o.id, mouth: crate::render::figures::mouth(o.pos, ahead(o.yaw)), bottle: o.gear == crate::survival::Outfit::Diving })
        .collect();
    let breath = s.vitals.breath;
    let (x, y, z) = s.player.position();
    let dives = crate::angling::dives(world, [x, y, z]);
    if dives && !s.outside {
        let mouth = crate::math::add([x, y + player::EYE_HEIGHT - 0.32, z], crate::math::scale(ahead(s.player.yaw), 0.42));
        divers.push(Diver { id: me, mouth, bottle: breath.worn && breath.bottle > 0.0 });
    }
    let out = s.renderer.bubbles.step(world, &divers, now);
    s.renderer.mask = (breath.worn && dives || s.vitals.suit) && !s.outside;
    s.renderer.faint = if s.vitals.survival { breath.faint() } else { 0.0 };
    if let Some(sound) = s.sound.as_mut().filter(|_| out.contains(&me)) {
        sound.near(crate::audio::sounds::BUBBLES, 0.5);
    }
}

/// Flames, their light, and food over a campfire.
fn show_fires(s: &mut crate::state::GameState, eye: [f32; 3], wind: [f32; 2], now: u32) {
    let world = &s.sim.world;
    let mut fires: alloc::vec::Vec<([f32; 3], f32, f32)> = alloc::vec::Vec::new();
    // Neighbours share one light, so it does not jump from cell to cell.
    let mut lights = alloc::collections::BTreeMap::new();
    for at in s.sim.life.creatures.iter().filter_map(crate::life::errand::lantern) {
        lights.insert([-1, at[0] as i32, at[2] as i32], at);
    }
    for (&[x, y, z], flame) in &s.sim.fire.flames {
        let covered = world.is_solid(x, y + 1, z);
        let id = world.get_block(x, y, z);
        if block::is_solid(id) && !block::is_shaped(id) && !block::is_leaves(id) && id != block::GRASS {
            s.renderer.movers.mark(crate::render::motion::Whose::Still);
            mesh::furniture::charring(&mut s.renderer.movers.vertices, [x, y, z], flame.charred(), crate::math::length(crate::math::sub([x as f32, y as f32, z as f32], eye)));
        }
        let foot = [x as f32 + 0.5, y as f32 + if covered { 0.35 } else { 0.85 }, z as f32 + 0.5];
        let size = flame.size() * if id == block::GRASS { 0.55 } else { 1.0 };
        if covered {
            // It licks up the open sides.
            for [dx, dz] in [[1, 0], [-1, 0], [0, 1], [0, -1]] {
                if !world.is_solid(x + dx, y, z + dz) {
                    let side = [foot[0] + dx as f32 * 0.6, y as f32 + 0.15, foot[2] + dz as f32 * 0.6];
                    fires.push((side, 0.3, size));
                }
            }
        } else {
            fires.push((foot, 0.42, size));
        }
        lights.entry([x >> 2, y >> 2, z >> 2]).or_insert([foot[0], y as f32 + 1.4, foot[2]]);
    }
    if let Some(cove) = world.lines.cove().filter(|c| crate::math::length(crate::math::sub(c.pos.map(|v| v as f32), eye)) < 160.0) {
        let lit = crate::render::cove::lit(crate::clock::hour(now));
        let at = s.renderer.movers.lantern(cove.lantern(), lit, now);
        if lit {
            lights.insert([-2, 0, 0], at);
        }
    }
    if let Some([x, y, z]) = world.lines.cove().map(|c| c.castle()).filter(|c| crate::math::length(crate::math::sub(c.map(|v| v as f32), eye)) < 260.0) {
        let floor = [x as f32 + 0.5, y as f32 + 1.0, z as f32 + 0.5];
        for shoe in crate::mesh::hall::shoes() {
            s.renderer.smoke.reek(crate::math::add(floor, shoe), crate::render::cove::lit(crate::clock::hour(now)));
        }
        if s.terminal.since.is_some() {
            let spots = crate::terminal::glimpse(s, now);
            s.renderer.movers.picture(floor, &spots);
        }
        for ([a, b], _, tall, roof) in crate::land::castle::TOWERS {
            s.renderer.movers.flag([(x + a) as f32 + 0.5, (y + tall + roof) as f32 + 2.3, (z - b) as f32 + 0.5], now);
        }
    }
    s.renderer.fires = lights.into_values().collect();
    // Lights on board move along.
    let ships = s.sim.bodies.bodies.iter().filter(|b| b.tips.is_none()).chain(s.sim.bodies.moored.ships.iter().map(|m| &m.body));
    s.renderer.fires.extend(ships.flat_map(|b| b.parts.iter().filter(|p| matches!(p.1, block::TORCH | block::LAMP_ON)).map(|p| b.point([p.0[0] as f32 + 0.5, p.0[1] as f32 + 0.8, p.0[2] as f32 + 0.5]))));
    for &[x, y, z] in &world.hearths {
        let Some(block::Logs::Burning(n)) = block::logs(world.get_block(x, y, z)) else { continue };
        fires.push(([x as f32 + 0.5, y as f32 + 0.12, z as f32 + 0.5], 0.17, 0.45 + n as f32 * 0.1));
        s.renderer.fires.push([x as f32 + 0.5, y as f32 + 0.6, z as f32 + 0.5]);
    }
    for a in s.sim.archery.arrows.iter().filter(|a| a.burns) {
        if let Some((pos, _)) = crate::archery::place(a, &s.sim.life) {
            fires.push((pos, 0.05, 0.22));
            s.renderer.fires.push(pos);
        }
    }
    for (&cell, v) in s.sim.labs.vessels.iter().filter(|v| crate::math::length(crate::math::sub(v.0.map(|k| k as f32), eye)) < 40.0) {
        use crate::render::glassware::{BURNER, FLASK};
        let at = |p: [f32; 3], up: f32| [cell[0] as f32 + p[0], cell[1] as f32 + p[1] + up, cell[2] as f32 + p[2]];
        s.renderer.movers.mark(crate::render::motion::Whose::Cell(1, cell));
        s.renderer.movers.flask(cell, v, now);
        if v.burner > 0 {
            fires.push((at(BURNER, 0.0), 0.02, 0.1 + v.burner as f32 * 0.06));
            s.renderer.fires.push(at(BURNER, 0.3));
        }
        let steam = v.fizz.max(((v.heat - 60.0) / 60.0).clamp(0.0, 0.6) * (v.wet() > 0.0) as u8 as f32);
        s.renderer.smoke.vapour(at(FLASK, 0.27), steam);
    }
    // Steam over the turbines and over what has molten.
    for (&cell, &power) in &s.sim.world.power {
        if power > 5.0 {
            s.renderer.smoke.vapour([cell[0] as f32 + 0.3, cell[1] as f32 + 1.0, cell[2] as f32 + 0.5], 0.4 + power / 300.0);
        }
    }
    for (&cell, u) in s.sim.boilers.units.iter().filter(|(_, u)| u.fire.fire > 0.02) {
        let top = [cell[0] as f32 + 0.5, (cell[1] + 1 + u.flue.high as i32) as f32 + 0.1, cell[2] as f32 + 0.5];
        if crate::math::length(crate::math::sub(top, eye)) < 260.0 {
            s.renderer.smoke.plume(top, u.fire.fire, wind);
        }
        for z in [-0.35, 1.35] {
            s.renderer.fires.push([cell[0] as f32 + 0.5, cell[1] as f32 + 0.35, cell[2] as f32 + z]);
        }
    }
    s.beacons.look(&s.sim.world, now);
    s.renderer.smoke.beams = crate::render::lighthouse::beams(&s.beacons, eye, crate::clock::hour(now), now);
    if let Some([x, y, z]) = s.sim.world.lines.cove().map(|c| c.castle()).filter(|c| crate::math::length(crate::math::sub(c.map(|v| v as f32), eye)) < 26.0) {
        let floor = [x as f32 + 0.5, y as f32 + 1.0, z as f32 + 0.5];
        s.renderer.smoke.beams.extend(crate::render::cove::daylight(floor, eye, s.renderer.movers.sun, now));
    }
    let (px, py, pz) = s.player.position();
    let eye = [px, py + crate::player::EYE_HEIGHT, pz];
    let shining = s.sim.reactors.units.iter().map(|(c, u)| {
        let molten = u.core.damage >= 1.0;
        (*c, if molten { ((u.core.heat - 400.0) / 1200.0).clamp(0.0, 1.0) } else { u.core.flux.min(1.0) }, molten)
    });
    s.renderer.smoke.rings = s.sim.rings.units.iter().map(|(c, u)| (crate::sim::middle(*c), u.glow())).filter(|(at, glow)| *glow > 0.02 && crate::math::length(crate::math::sub(*at, eye)) < 120.0).collect();
    // The cold falls out of the coolers as mist.
    for unit in s.sim.rings.units.iter().filter(|(c, u)| u.parts.coolers[1] > 0 && crate::math::length(crate::math::sub(crate::sim::middle(**c), eye)) < 50.0) {
        for place in s.sim.rings.coolers(unit.0) {
            s.renderer.smoke.vapour([place[0] as f32 + 0.42, place[1] as f32 + 1.4, place[2] as f32 + 0.5], 0.7);
        }
    }
    // What has molten is a flame among the others and lights as one.
    let cores = shining.clone().filter(|c| !c.2).map(|(c, strength, _)| (crate::sim::middle(c), strength));
    let rings = s.sim.rings.units.iter().map(|(c, u)| (crate::sim::middle(*c), u.glow()));
    s.renderer.traced.glows = crate::render::traced::glows(cores, rings, eye);
    s.renderer.smoke.shines = shining.filter(|(c, strength, _)| *strength > 0.02 && crate::sim::plant::seen_from(&s.sim.world, *c, eye)).map(|(c, strength, molten)| (crate::sim::middle(c), strength, molten)).collect();
    for (&cell, unit) in s.sim.reactors.units.iter().filter(|(_, u)| u.core.heat > 420.0) {
        // It boils the water above, the steam rises from its surface.
        let top = (1..6).find(|i| s.sim.world.get_block(cell[0], cell[1] + i, cell[2]) != block::WATER).unwrap_or(1);
        s.renderer.smoke.vapour([cell[0] as f32 + 0.5, (cell[1] + top) as f32 + 0.1, cell[2] as f32 + 0.5], (unit.core.heat / 500.0).min(3.0));
    }
    for (cell, _) in &s.sim.uses.acid {
        s.renderer.smoke.vapour([cell[0] as f32 + 0.5, cell[1] as f32 + 1.05, cell[2] as f32 + 0.5], 2.0);
    }
    fires.extend(s.renderer.torches(&s.sim.world, eye).into_iter().map(|p| (p, 0.03, 0.16)));
    s.renderer.smoke.burn(&fires, eye, wind);
    if let Some(blown) = &mut s.renderer.blown {
        let w = &s.sim.weather;
        let autumn = (1.0 - (w.season - 2.5).abs()).clamp(0.0, 1.0);
        let sand = s.renderer.air.sand() * (1.0 - w.wet);
        blown.step(&s.sim.world, &crate::render::blown::Air { eye, wind, tone: w.tones()[1], autumn, sand, fires: &fires }, now);
    }
    for (&cell, &(id, done)) in &s.sim.hearths.spits {
        let id = if done > 0.6 { crate::hearth::roasted(id).unwrap_or(id) } else { id };
        s.renderer.movers.mark(crate::render::motion::Whose::Cell(2, cell));
        mesh::furniture::roasting(&mut s.renderer.movers.vertices, cell, id, (now % 6283) as f32 * 0.001);
    }
}

fn run_ingame_tick(s: &mut crate::state::GameState) {
    let now = anyos_std::sys::uptime_ms();
    crate::session::read(s);
    if !s.in_world {
        return;
    }
    s.renderer.phases.mark(8);
    let steps = advance(s, now);
    s.renderer.phases.mark(9);
    crate::session::forget_old_talk(s, now);
    if let Some(sheet) = &mut s.sheet {
        sheet.draw_on();
    }
    stream(s);
    s.renderer.phases.mark(10);

    let (ex, ey, ez) = s.player.eye_position();
    s.outside &= s.player.seat.is_some() || s.renderer.under && s.vitals.breath.worn || s.vitals.suit || s.vitals.armour;
    let ([hx, hy, hz], yaw, pitch) = crate::session::sight(s);
    let ray_hit = player::raycast(&s.sim.world, hx, hy, hz, yaw, pitch);
    let ice = player::ice_ahead(&s.sim.world, [hx, hy, hz], yaw, pitch, ray_hit.as_ref());
    update_mining(s, ice.as_ref().or(ray_hit.as_ref()), STEP * steps as f32);
    sync_selected_block(&s.inventory, &mut s.player);
    if let Some(mut demo) = s.demo.take() {
        demo.play(s, now);
        s.demo = Some(demo);
    }
    let [ex, ey, ez] = if s.outside {
        look_from_outside(s, now)
    } else {
        s.chase.forget();
        crate::math::add([ex, ey, ez], s.sway.shift)
    };
    s.renderer.movers.eye = [ex, ey, ez];
    s.renderer.movers.gaze = crate::render::detail::Gaze { eye: [ex, ey, ez], yaw: s.player.yaw, pitch: s.player.pitch, around: s.renderer.traced.on };
    show_movers(s, now);
    show_weather(s, [ex, ey, ez], now);
    // From outside the own vehicle is what one looks at, not a wall ahead.
    let seen = ray_hit.as_ref().filter(|_| !s.outside).map(|hit| crate::math::length(crate::math::sub([hit.x, hit.y, hit.z].map(|v| v as f32 + 0.5), [ex, ey, ez])));
    s.renderer.focus.look(seen, now);
    let tremble = s.shake * s.shake * 0.035;
    s.renderer.fov = crate::render::FOV * s.player.gait.view();
    s.renderer.yaw = s.player.yaw + tremble * gl::sin(now as f32 * 0.071 % 6.283);
    s.renderer.pitch = s.player.pitch + tremble * gl::sin(now as f32 * 0.093 % 6.283);
    s.renderer
        .render(&s.sim.world, [ex, ey, ez], s.fb_w, s.fb_h, s.shadows, now);
    blit_frame_to_canvas(s, true);

    s.renderer.phases.next();
    let begin = core::mem::replace(&mut s.fps_begin, now);
    if begin != 0 {
        s.fps_worst = s.fps_worst.max(now.wrapping_sub(begin));
    }
    s.fps_frame_count += 1;
    let elapsed = now.wrapping_sub(s.fps_last_ms);
    if elapsed >= 1000 {
        report_frames(s, now, elapsed);
        s.renderer.adapt_view_distance(crate::render::strain::felt(s.fps_display as f32, crate::display::most(s)));
    }

    if now.wrapping_sub(s.autosave_at_ms) >= 1 << 31 || s.current_world_id.is_empty() {
        return;
    }
    if crate::state::save_beside(s) {
        s.autosave_at_ms = now.wrapping_add(15_000);
    }
}

/// Hand the weather of the world to the picture.
fn show_weather(s: &mut crate::state::GameState, eye: [f32; 3], now: u32) {
    let [x, _, z] = eye;
    let weather = s.settings.weather.then_some(&s.sim.weather);
    let under = s.sim.world.is_under(eye);
    s.renderer.submerge(under.then(|| s.sim.world.daylight_below(eye)), now);
    s.renderer.molten = s.sim.world.get_block(player::floor(eye[0]), player::floor(eye[1]), player::floor(eye[2])) == block::LAVA;
    // Another way of drawing: waves and distant shadows come with the card.
    if s.sim.world.sea.fine != s.renderer.shows_waves() {
        s.sim.world.sea.fine = s.renderer.shows_waves();
        s.sim.world.chunks.values_mut().for_each(|c| c.dirty = true);
    }
    s.renderer.set_weather(weather, &s.sim.world, x, z, now);
    s.renderer.set_mist(crate::theatre::mist(s, eye));
    s.renderer.look_far(&s.sim.world, x, z);
    crate::almanac::step(s, now);
    s.terminal.step(now);
    s.renderer.spread_light(&s.sim.world, eye, s.player.position().into(), now);
}

fn blit_frame_to_canvas(s: &mut crate::state::GameState, draw_hud: bool) {
    let fb_ptr = libgl_client::swap_buffers();
    s.renderer.phases.mark(14);
    if fb_ptr.is_null() {
        return;
    }

    if libgl_client::picture_stays() {
        s.canvas.clear(0);
        draw_overlay_if_needed(s, draw_hud);
        s.renderer.phases.mark(7);
        return;
    }

    let src = unsafe { core::slice::from_raw_parts(fb_ptr, (s.fb_w * s.fb_h) as usize) };
    let cw = s.canvas_w as usize;
    let ch = s.canvas_h as usize;
    let rw = s.fb_w as usize;
    let rh = s.fb_h as usize;
    if rw == cw && rh == ch {
        s.canvas.copy_pixels_from(src);
        draw_overlay_if_needed(s, draw_hud);
        s.renderer.phases.mark(7);
        return;
    }

    if s.upscale_buffer.len() != cw * ch {
        s.upscale_buffer.resize(cw * ch, 0);
    }

    if rw * 2 == cw && rh * 2 == ch {
        for sy in 0..rh {
            let src_row = sy * rw;
            let dst_row0 = sy * 2 * cw;
            let dst_row1 = dst_row0 + cw;
            for sx in 0..rw {
                let px = src[src_row + sx];
                let dx = sx * 2;
                s.upscale_buffer[dst_row0 + dx] = px;
                s.upscale_buffer[dst_row0 + dx + 1] = px;
                s.upscale_buffer[dst_row1 + dx] = px;
                s.upscale_buffer[dst_row1 + dx + 1] = px;
            }
        }
    } else {
        for cy in 0..ch {
            let sy = (cy * rh / ch).min(rh - 1);
            let src_row = sy * rw;
            let dst_row = cy * cw;
            for cx in 0..cw {
                let sx = (cx * rw / cw).min(rw - 1);
                s.upscale_buffer[dst_row + cx] = src[src_row + sx];
            }
        }
    }
    s.canvas.copy_pixels_from(&s.upscale_buffer);
    draw_overlay_if_needed(s, draw_hud);
    s.renderer.phases.mark(7);
}

fn draw_overlay_if_needed(s: &mut crate::state::GameState, draw_hud: bool) {
    crate::touch::clear_fields();
    if let Some(intro) = &s.intro {
        return crate::intro::draw(&crate::paint::Painter::new(&s.canvas), intro);
    }
    // Nothing else is shown over the end of the story.
    if let Some(end) = s.campaign.as_ref().and_then(|c| c.sun.finale.as_ref()).filter(|_| draw_hud) {
        return crate::ui::finale::draw(&crate::paint::Painter::new(&s.canvas), s.canvas_w as i32, s.canvas_h as i32, end);
    }
    if let Some(cause) = s.vitals.dead.filter(|_| draw_hud) {
        let p = crate::paint::Painter::new(&s.canvas);
        crate::ui::death::shade(&p);
        crate::ui::draw_company(s);
        return crate::ui::death::draw(&p, cause, s.vitals.deaths, crate::death::ready(s));
    }
    if draw_hud && s.terminal.open {
        return crate::ui::terminal::draw(s);
    }
    if let Some(at) = s.tome.filter(|_| draw_hud) {
        return crate::ui::tome::draw(s, at);
    }
    if draw_hud {
        crate::ui::draw_company(s);
        if !s.backpack && s.diary.is_none() && s.sheet.is_none() {
            crate::ui::crosshair::draw(&crate::paint::Painter::new(&s.canvas), s.canvas_w as i32 / 2, s.canvas_h as i32 / 2);
        }
        let lesson = s.lessons.next().filter(|_| s.demo.is_none() && !crate::theatre::reads(s));
        let mining_block = s.mining_target.map(|target| block::item(target.block_id));
        let (bench, known) = (crate::session::bench(s), crate::theatre::known(s));
        crate::ui::pull(s);
        crate::ui::follow(&mut s.seek, s.backpack && s.lab.is_none(), s.page, &s.inventory, bench, known);
        crate::ui::draw_hud(
            &s.canvas,
            s.canvas_w,
            s.canvas_h,
            &s.inventory,
            s.mining_progress,
            mining_block,
            s.backpack && s.lab.is_none(),
            &s.vitals,
            s.renderer.under,
            s.mouse_captured || s.terminal.open || s.tome.is_some() || s.chat.is_some() || s.diary.is_some() || s.campaign.as_ref().is_some_and(|c| c.tale.is_some()) || s.demo.is_some() || lesson.is_some_and(|(number, _)| number == 0),
            s.campaign.is_some(),
            s.rescue_notice > 0 && s.campaign.as_ref().is_none_or(|c| c.tale.is_none()),
            s.settings.show_fps.then_some(s.fps_display),
            &s.icons,
            bench,
            known,
            s.page,
            &s.seek,
            s.settings.bag,
            s.grip,
            s.goals.next().filter(|_| s.sheet.is_none() && s.campaign.is_none() && s.vitals.survival && s.settings.tasks && lesson.is_none()),
        );
        if let Some((number, lesson)) = lesson.filter(|_| !s.backpack && s.sheet.is_none() && s.diary.is_none()) {
            crate::ui::lesson::draw(&s.canvas, number, lesson);
        }
        if let Some(at) = s.lab.filter(|_| s.backpack) {
            match s.sim.world.get_block(at[0], at[1], at[2]) {
                block::DESK => crate::ui::desk::draw(&s.canvas, s.canvas_w, s.canvas_h, &s.sim.science.research, s.topic, &s.inventory, &s.icons),
                block::PANEL => crate::ui::panel::draw(&s.canvas, s.canvas_w, s.canvas_h, s.sim.reactors.of(at).and_then(|c| s.sim.reactors.units.get(&c)), anyos_std::sys::uptime_ms()),
                block::CONSOLE => crate::ui::ring::draw(&s.canvas, s.canvas_w, s.canvas_h, s.sim.rings.of(at).and_then(|c| s.sim.rings.units.get(&c)), anyos_std::sys::uptime_ms()),
                _ => {
                    let empty = crate::lab::Vessel::default();
                    let vessel = s.sim.labs.vessels.get(&at).unwrap_or(&empty);
                    crate::ui::bench::draw(&s.canvas, s.canvas_w, s.canvas_h, vessel, &s.inventory, &s.icons, anyos_std::sys::uptime_ms());
                }
            }
        }
        let now = anyos_std::sys::uptime_ms();
        s.held.watch(s.inventory.selected_slot(), s.inventory.selected_block(), now);
        let p = crate::paint::Painter::new(&s.canvas);
        if let Some(id) = s.inventory.selected_block().filter(|_| !s.backpack) {
            let low = s.canvas_h as i32 - if s.vitals.survival { 106 } else { 66 };
            crate::ui::chosen::name(&p, s.canvas_w as i32 / 2, low, id, s.held.seen(now));
        }
        if let Some(rays) = s.sound.as_ref().map(|a| a.rays).filter(|rays| crate::ui::panel::shows(&s.inventory, *rays) && !s.backpack) {
            crate::ui::panel::draw_counter(&s.canvas, s.canvas_w, s.canvas_h, rays);
        }
        if let Some(text) = crate::slumber::waiting(s) {
            crate::ui::chosen::line(&p, &text);
        }
        crate::ui::chosen::lids(&p, s.rest.lids(now));
    } else {
        crate::menu::draw(s);
    }
}

fn update_mining(s: &mut crate::state::GameState, ray_hit: Option<&player::RayHit>, dt: f32) {
    if !s.mining_active {
        reset_mining(s);
        return;
    }

    let Some(hit) = ray_hit else {
        reset_mining(s);
        return;
    };
    let block_id = s.sim.world.get_block(hit.x, hit.y, hit.z);
    let target = MiningTarget {
        x: hit.x,
        y: hit.y,
        z: hit.z,
        block_id,
    };
    // A changed line of sight starts a fresh strike. Never collect through
    // another block or continue breaking something behind the player.
    if s.mining_target != Some(target) {
        s.mining_target = Some(target);
        s.mining_progress = 0.0;
    }

    if block_id != block::SUNFLOWER && s.sim.world.keeps([target.x, target.y, target.z]) {
        reset_mining(s);
        return;
    }
    let tool = s.inventory.tool();
    let ice = s.sim.world.ice_time([target.x, target.y, target.z], tool == block::ToolKind::Pick);
    let Some(break_time) = ice.or_else(|| block::break_time_seconds(target.block_id, tool)) else {
        reset_mining(s);
        return;
    };

    s.mining_progress = (s.mining_progress + dt / break_time).min(1.0);
    s.renderer.movers.grasp.dig([target.x, target.y, target.z], target.block_id, tool, break_time, s.mining_progress);
    if s.mining_progress >= 1.0 {
        crate::session::dig(s, [target.x, target.y, target.z]);
        learn(s, crate::lessons::Deed::Dig);
        reset_mining(s);
    }
}
