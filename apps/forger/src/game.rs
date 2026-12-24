use crate::block;
use crate::inventory::Inventory;
use crate::mesh;
use crate::player;
use crate::save;
use crate::state::{AppMode, MiningTarget, STATE};
use libgl_client as gl;

use crate::survival::STEP;

pub fn game_tick() {
    let s = unsafe { STATE.as_mut().unwrap() };

    update_canvas_size(s);

    match s.app_mode {
        AppMode::InGame => run_ingame_tick(s),
        _ => run_menu_preview_tick(s),
    }
}

pub fn sync_selected_block(inventory: &Inventory, player: &mut player::Player) {
    player.selected_block = inventory.selected_block().unwrap_or(block::AIR);
}

pub fn reset_mining(s: &mut crate::state::GameState) {
    s.mining_target = None;
    s.mining_progress = 0.0;
}

pub fn update_canvas_size(s: &mut crate::state::GameState) {
    // The logical canvas owns the row stride even in fullscreen at high DPI.
    let cur_w = s.canvas.get_stride();
    let cur_h = s.canvas.get_height();
    if cur_w > 0 && cur_h > 0 && (cur_w != s.canvas_w || cur_h != s.canvas_h) {
        s.canvas_w = cur_w;
        s.canvas_h = cur_h;
        s.upscale_buffer.resize((cur_w * cur_h) as usize, 0);
        s.fb_w = (cur_w / s.render_divisor).max(1);
        s.fb_h = (cur_h / s.render_divisor).max(1);
        libgl_client::gl_resize(s.fb_w, s.fb_h);
        libgl_client::viewport(0, 0, s.fb_w as i32, s.fb_h as i32);
        crate::menu::layout(&s.menu_ui, s.canvas_w, s.canvas_h);
    }
}

fn report_frames(s: &mut crate::state::GameState, now: u32, elapsed: u32) {
    s.fps_display = s.fps_frame_count * 1000 / elapsed;
    if s.fps_log {
        anyos_std::println!(
            "[forger/fps] t={}ms elapsed={} frames={} fps={} hw={} game={} size={}x{}",
            now,
            elapsed,
            s.fps_frame_count,
            s.fps_display,
            gl::get_hw_backend() as u32,
            (s.app_mode == AppMode::InGame) as u32,
            s.fb_w,
            s.fb_h
        );
    }
    s.fps_frame_count = 0;
    s.fps_last_ms = now;
}

fn run_menu_preview_tick(s: &mut crate::state::GameState) {
    let now = anyos_std::sys::uptime_ms();
    let orbit = now as f32 * 0.00012;
    let cam_x = gl::cos(orbit) * 24.0;
    let cam_z = gl::sin(orbit) * 24.0;
    let cam_y = 78.0 + gl::sin(orbit * 0.37) * 4.0;
    // Look back toward the generated chunks as the camera orbits them.
    s.renderer.yaw = orbit - gl::PI * 0.5;
    s.renderer.pitch = 0.36;
    s.renderer.render(
        cam_x,
        cam_y,
        cam_z,
        s.fb_w,
        s.fb_h,
        s.settings.shadows_enabled && s.settings.graphics_quality_index() >= 1,
        now,
    );
    blit_frame_to_canvas(s, false);

    let elapsed = now.wrapping_sub(s.fps_last_ms);
    s.fps_frame_count += 1;
    if elapsed >= 1000 {
        report_frames(s, now, elapsed);
        s.window
            .set_title(&alloc::format!("Forger | {} FPS", s.fps_display));
    }
}

fn simulate(s: &mut crate::state::GameState) {
    let (x, y, z) = s.player.position();
    let wet = s
        .world
        .get_block(player::floor(x), player::floor(y + 0.3), player::floor(z))
        == block::WATER;
    s.player.update(STEP, wet);
    let (x, y, z) = s.player.eye_position();
    let submerged = s
        .world
        .get_block(player::floor(x), player::floor(y), player::floor(z))
        == block::WATER;
    if s.vitals.step(
        y - player::EYE_HEIGHT,
        libphysics_client::is_on_ground(s.player.body_id),
        wet,
        submerged,
    ) {
        s.world.ensure_chunks_around(0, 0, 2);
        let (x, y, z) = s.world.spawn();
        libphysics_client::physics_init(crate::state::world_query);
        s.player = player::Player::new(x, y, z);
        sync_selected_block(&s.inventory, &mut s.player);
        s.vitals.rescue();
        s.rescue_notice = 180;
        s.mining_active = false;
        reset_mining(s);
    }
    s.rescue_notice = s.rescue_notice.saturating_sub(1);
}

fn run_ingame_tick(s: &mut crate::state::GameState) {
    let now = anyos_std::sys::uptime_ms();
    let steps = s.clock.steps(now);
    if !s.backpack {
        for _ in 0..steps {
            simulate(s);
        }
    }

    let (px, _, pz) = s.player.position();
    let view_chunks = (s.renderer.fog_distance / 16.0) as i32 + 1;
    s.world.stream(
        player::floor(px),
        player::floor(pz),
        view_chunks.min(s.renderer.max_chunk_radius()),
        |x, z| {
            s.renderer.remove_chunk(x, z);
        },
    );

    let mut dirty_keys = [None; 2];
    let mut dirty_count = 0usize;
    for (&key, chunk) in &s.world.chunks {
        if chunk.dirty {
            dirty_keys[dirty_count] = Some(key);
            dirty_count += 1;
            if dirty_count >= dirty_keys.len() {
                break;
            }
        }
    }
    for key in dirty_keys.iter().copied() {
        let Some((cx, cz)) = key else {
            break;
        };
        let m = mesh::build_chunk_mesh(&s.world, cx, cz);
        s.renderer.upload_chunk(cx, cz, m);
        if let Some(chunk) = s.world.chunks.get_mut(&(cx, cz)) {
            chunk.dirty = false;
        }
    }

    let (ex, ey, ez) = s.player.eye_position();
    let ray_hit = player::raycast(&s.world, ex, ey, ez, s.player.yaw, s.player.pitch);
    update_mining(s, ray_hit.as_ref(), STEP * steps as f32);
    s.renderer.yaw = s.player.yaw;
    s.renderer.pitch = s.player.pitch;
    s.renderer
        .render(ex, ey, ez, s.fb_w, s.fb_h, s.shadows_enabled, now);
    blit_frame_to_canvas(s, true);

    s.fps_frame_count += 1;
    let elapsed = now.wrapping_sub(s.fps_last_ms);
    if elapsed >= 1000 {
        report_frames(s, now, elapsed);
        s.renderer.adapt_view_distance(s.fps_display as f32);

        let title = crate::ui::format_title(
            s.fps_display,
            ex,
            ey,
            ez,
            selected_block_name(&s.inventory),
            s.renderer.fog_distance / 16.0,
        );
        s.window.set_title(&title);
        let backend = if gl::get_hw_backend() { "GPU" } else { "CPU" };
        s.fps_label.set_text(&alloc::format!(
            "{} FPS   {}   {}x",
            s.fps_display,
            backend,
            s.render_divisor
        ));
        let sun = crate::render::compute_sun_debug(now);
        s.sun_debug_label.set_visible(s.canvas_w >= 644);
        s.sun_debug_label.set_position(s.canvas_w as i32 - 178, 9);
        s.sun_debug_label.set_text(&alloc::format!(
            "{:02}:{:02}     {}",
            sun.hour,
            sun.minute,
            anyos_std::i18n::t("E   Inventory")
        ));
    }

    if now.wrapping_sub(s.autosave_at_ms) >= 1 << 31 || s.current_world_id.is_empty() {
        return;
    }
    if let Some(player) = crate::state::current_player_snapshot(s) {
        let _ = save::save_runtime_world(
            &s.current_world_id,
            &s.current_world_name,
            &s.world,
            &player,
            &s.inventory,
        );
        s.autosave_at_ms = now.wrapping_add(4000);
    }
}

fn blit_frame_to_canvas(s: &mut crate::state::GameState, draw_hud: bool) {
    let fb_ptr = libgl_client::swap_buffers();
    if fb_ptr.is_null() {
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
}

fn draw_overlay_if_needed(s: &mut crate::state::GameState, draw_hud: bool) {
    if draw_hud {
        let mining_block = s.mining_target.map(|target| target.block_id);
        crate::ui::draw_hud(
            &s.canvas,
            s.canvas_w,
            s.canvas_h,
            &s.inventory,
            s.mining_progress,
            mining_block,
            s.backpack,
            &s.vitals,
            s.mouse_captured,
            s.rescue_notice > 0,
        );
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
    let block_id = s.world.get_block(hit.x, hit.y, hit.z);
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

    let Some(break_time) = block::break_time_seconds(target.block_id, block::ToolKind::Hand) else {
        reset_mining(s);
        return;
    };

    s.mining_progress = (s.mining_progress + dt / break_time).min(1.0);
    if s.mining_progress >= 1.0 {
        if !s.inventory.add_block(target.block_id) {
            reset_mining(s);
            return;
        }
        sync_selected_block(&s.inventory, &mut s.player);
        s.world.set_block(target.x, target.y, target.z, block::AIR);
        reset_mining(s);
    }
}

fn selected_block_name(inventory: &Inventory) -> &'static str {
    inventory
        .selected_block()
        .map(|block_id| anyos_std::i18n::t(block::BLOCK_NAMES[block_id as usize]))
        .unwrap_or(anyos_std::i18n::t("Hands"))
}
