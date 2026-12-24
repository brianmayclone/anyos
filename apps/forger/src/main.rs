#![no_std]
#![no_main]
#![allow(unused, dead_code, static_mut_refs)]

anyos_std::entry!(main);

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use libgl_client as gl;
use libphysics_client as physics;

mod block;
mod game;
mod inventory;
mod menu;
mod mesh;
mod noise;
mod player;
mod render;
mod save;
mod settings;
mod state;
#[path = "render/surface.rs"]
mod surface;
mod survival;
mod textures;
mod ui;
mod world;

use inventory::Inventory;
use player::Player;
use render::Renderer;
use settings::GameSettings;
use state::{world_query, AppMode, GameState, STATE};
use world::World;

fn capture_mouse(s: &mut GameState) {
    s.mouse_captured = true;
    s.window.set_cursor_visible(false);
    gl::set_cursor_captured(true);
}

fn release_mouse(s: &mut GameState) {
    s.player.clear_keys();
    s.mining_active = false;
    game::reset_mining(s);
    if !s.mouse_captured {
        return;
    }
    s.mouse_captured = false;
    s.window.set_cursor_visible(true);
    gl::set_cursor_captured(false);
}

fn place_targeted_block(s: &mut GameState) {
    let (ex, ey, ez) = s.player.eye_position();
    if let Some(hit) = player::raycast(&s.world, ex, ey, ez, s.player.yaw, s.player.pitch) {
        if let Some(block_id) = s.inventory.selected_block() {
            if s.world.can_place(hit.prev_x, hit.prev_y, hit.prev_z)
                && !survival::overlaps_player(
                    s.player.position(),
                    player::PLAYER_WIDTH,
                    player::PLAYER_HEIGHT,
                    (hit.prev_x, hit.prev_y, hit.prev_z),
                )
                && s.inventory.consume_selected()
            {
                s.world
                    .set_block(hit.prev_x, hit.prev_y, hit.prev_z, block_id);
                game::sync_selected_block(&s.inventory, &mut s.player);
            }
        }
    }
}

fn save_if_needed(s: &GameState) {
    if s.app_mode != AppMode::InGame || s.current_world_id.is_empty() {
        return;
    }
    if let Some(player) = state::current_player_snapshot(s) {
        let _ = save::save_runtime_world(
            &s.current_world_id,
            &s.current_world_name,
            &s.world,
            &player,
            &s.inventory,
        );
    }
}

fn main() {
    if !libanyui_client::init() {
        anyos_std::println!("forger: FATAL - failed to load libanyui.so");
        return;
    }
    anyos_std::i18n::init();
    anyos_std::println!("forger: anyui initialized");

    let window = libanyui_client::Window::new("Forger", 50, 50, 800, 600);
    let canvas = libanyui_client::Canvas::new(800, 600);
    canvas.set_dock(libanyui_client::DOCK_FILL);
    canvas.set_interactive(true);
    window.add(&canvas);
    window.set_visible(true);

    let settings = GameSettings::load();

    let canvas_w = canvas.get_stride();
    let canvas_h = canvas.get_height();
    let render_divisor = settings.render_divisor();
    let fb_w = (canvas_w / render_divisor).max(1);
    let fb_h = (canvas_h / render_divisor).max(1);

    if !gl::init() {
        anyos_std::println!("forger: FATAL - failed to load libgl.so");
        return;
    }
    anyos_std::println!(
        "forger: libgl loaded, canvas={}x{} render={}x{}",
        canvas_w,
        canvas_h,
        fb_w,
        fb_h
    );
    let mut args = [0u8; anyos_std::process::ARGS_MAX];
    let opts = anyos_std::process::args(&mut args);
    let fps_log = opts.split_whitespace().any(|arg| arg == "--fps-log");
    gl::gl_init(fb_w, fb_h);
    if opts.split_whitespace().any(|arg| arg == "--software") {
        gl::set_hw_backend(false);
    }
    gl::set_target_refresh_hz(60);
    gl::enable(gl::GL_DEPTH_TEST);
    gl::depth_func(gl::GL_LESS);
    gl::enable(gl::GL_CULL_FACE);
    gl::cull_face(gl::GL_BACK);

    if !physics::init() {
        anyos_std::println!("forger: FATAL - failed to load libphysics.so");
        return;
    }
    anyos_std::println!("forger: libphysics loaded");

    let mut renderer = Renderer::init();

    let mut preview_world = World::new(42);
    anyos_std::println!("forger: generating preview chunks...");
    preview_world.ensure_chunks_around(0, 0, 2);

    let keys: Vec<(i32, i32)> = preview_world.chunks.keys().copied().collect();
    let mut total_verts: u32 = 0;
    for (cx, cz) in &keys {
        let m = mesh::build_chunk_mesh(&preview_world, *cx, *cz);
        let vc = m.vertex_count;
        total_verts += vc;
        renderer.upload_chunk(*cx, *cz, m);
        if let Some(chunk) = preview_world.chunks.get_mut(&(*cx, *cz)) {
            chunk.dirty = false;
        }
    }

    let mode_label = libanyui_client::Label::new(anyos_std::i18n::t("Fly"));
    mode_label.set_position(12, 9);
    mode_label.set_size(32, 18);
    mode_label.set_text_color(0xFFFFFFFF);
    mode_label.set_font_size(13);
    window.add(&mode_label);

    let mode_toggle = libanyui_client::Toggle::new(false);
    mode_toggle.set_position(39, 6);
    mode_toggle.on_checked_changed(|e| {
        let s = unsafe { STATE.as_mut().unwrap() };
        if s.player.body_id != u32::MAX && !s.vitals.survival {
            s.player.set_flying(e.checked);
        }
    });
    window.add(&mode_toggle);

    let shadow_label = libanyui_client::Label::new(anyos_std::i18n::t("Shadows"));
    shadow_label.set_position(88, 9);
    shadow_label.set_size(56, 18);
    shadow_label.set_text_color(0xFFFFFFFF);
    shadow_label.set_font_size(13);
    window.add(&shadow_label);

    let shadow_toggle = libanyui_client::Toggle::new(settings.shadows_enabled);
    shadow_toggle.set_position(143, 6);
    shadow_toggle.on_checked_changed(|e| {
        let s = unsafe { STATE.as_mut().unwrap() };
        s.shadows_enabled = e.checked;
        s.settings.shadows_enabled = e.checked;
    });
    window.add(&shadow_toggle);

    let rt_label = libanyui_client::Label::new("RT");
    rt_label.set_position(192, 9);
    rt_label.set_size(24, 18);
    rt_label.set_font_size(13);
    rt_label.set_text_color(0xFFFFFFFF);
    window.add(&rt_label);
    let rt_toggle = libanyui_client::Toggle::new(false);
    rt_toggle.set_position(216, 6);
    rt_toggle.set_enabled(renderer.reflections_available());
    rt_toggle.set_tooltip(anyos_std::i18n::t("Water reflections by shader"));
    rt_toggle.on_checked_changed(|e| {
        let s = unsafe { STATE.as_mut().unwrap() };
        s.renderer.set_reflections(e.checked);
    });
    window.add(&rt_toggle);

    let fps_label = libanyui_client::Label::new("FPS: --");
    fps_label.set_position(265, 9);
    fps_label.set_size(210, 18);
    fps_label.set_text_color(0xFFFFFFFF);
    fps_label.set_font_size(14);
    window.add(&fps_label);

    let sun_debug_label = libanyui_client::Label::new("Zeit --:-- | Sonne --");
    sun_debug_label.set_position(500, 9);
    sun_debug_label.set_size(185, 18);
    sun_debug_label.set_text_color(0xFFFFFFFF);
    sun_debug_label.set_font_size(13);
    window.add(&sun_debug_label);

    let menu_ui = menu::build(&window, canvas_w, canvas_h, &settings);
    let world_summaries = save::load_world_summaries();

    unsafe {
        STATE = Some(GameState {
            canvas,
            window,
            mode_label,
            shadow_label,
            rt_label,
            rt_toggle,
            mode_toggle,
            shadow_toggle,
            menu_ui,
            app_mode: AppMode::MainMenu,
            settings,
            world_summaries,
            current_world_id: String::new(),
            current_world_name: String::new(),
            canvas_w,
            canvas_h,
            fb_w,
            fb_h,
            render_divisor,
            world: preview_world,
            renderer,
            player: Player::new_uninit(),
            inventory: Inventory::new(),
            fps_log,
            fps_frame_count: 0,
            fps_last_ms: anyos_std::sys::uptime_ms(),
            fps_display: 0,
            fps_label,
            sun_debug_label,
            upscale_buffer: vec![0u32; (canvas_w * canvas_h) as usize],
            clock: survival::Clock::default(),
            vitals: survival::Vitals::new(false),
            backpack: false,
            inventory_key_down: false,
            fly_key_down: false,
            rescue_notice: 0,
            mouse_captured: false,
            fullscreen: false,
            shadows_enabled: false,
            mining_active: false,
            mining_target: None,
            mining_progress: 0.0,
            autosave_at_ms: anyos_std::sys::uptime_ms().wrapping_add(4000),
        });
    }

    unsafe {
        let s = STATE.as_mut().unwrap();
        if opts.split_whitespace().any(|arg| arg == "--showcase") {
            state::load_runtime_world(s, save::fresh_world(164, false));
            s.app_mode = AppMode::InGame;
            s.settings.shadows_enabled = true;
            if opts.split_whitespace().any(|arg| arg == "--torches") {
                for (x, z) in [(4, -3), (3, -9), (9, -13), (-9, -19), (12, -22), (-2, 4)] {
                    let ground = (1..120).rev().find(|&y| s.world.get_block(x, y - 1, z) != block::AIR);
                    if let Some(y) = ground.filter(|&y| block::is_solid(s.world.get_block(x, y - 1, z))) {
                        s.world.set_block(x, y, z, block::TORCH);
                    }
                }
            }
            let number = |name: &str| {
                opts.split_whitespace().find_map(|arg| arg.strip_prefix(name)?.parse::<u32>().ok())
            };
            // --hour=18 --day=60: begin at six in the evening, a day per minute.
            let (hour, day) = (number("--hour="), number("--day="));
            if hour.is_some() || day.is_some() {
                render::set_day(day.unwrap_or(600), hour.unwrap_or(9).min(23) as f32);
            }
            let reflections = s.renderer.set_reflections(true);
            s.rt_toggle.set_state(reflections as u32);
        }
        state::apply_settings(s);
        menu::refresh_menu_state(s);
    }

    let window_ref = unsafe { &STATE.as_ref().unwrap().window };
    window_ref.on_blur(|_| {
        let s = unsafe { STATE.as_mut().unwrap() };
        s.inventory_key_down = false;
        s.fly_key_down = false;
        release_mouse(s);
    });
    window_ref.on_close(|_| {
        let s = unsafe { STATE.as_ref().unwrap() };
        save_if_needed(s);
    });

    window_ref.on_key_down(|ke| {
        let s = unsafe { STATE.as_mut().unwrap() };
        if s.app_mode != AppMode::InGame {
            if ke.keycode == libanyui_client::KEY_ESCAPE {
                s.app_mode = AppMode::MainMenu;
                menu::refresh_menu_state(s);
            }
            return;
        }

        let ch = ke.char_code;
        if ch == b'e' as u32 || ch == b'E' as u32 {
            if !s.inventory_key_down {
                s.inventory_key_down = true;
                s.backpack = !s.backpack;
                if s.backpack {
                    release_mouse(s);
                } else {
                    capture_mouse(s);
                }
            }
            return;
        }
        if s.backpack && ke.keycode == libanyui_client::KEY_ESCAPE {
            s.backpack = false;
            return;
        }
        if s.backpack && !(b'1' as u32..=b'9' as u32).contains(&ch) {
            return;
        }
        match ch {
            c if c == b'w' as u32 || c == b'W' as u32 => s.player.forward = true,
            c if c == b's' as u32 || c == b'S' as u32 => s.player.backward = true,
            c if c == b'a' as u32 || c == b'A' as u32 => s.player.left = true,
            c if c == b'd' as u32 || c == b'D' as u32 => s.player.right = true,
            c if c == b' ' as u32 => s.player.jump = true,
            c if c == b'f' as u32 || c == b'F' as u32 => s.player.ascend = true,
            c if c == b'c' as u32 || c == b'C' as u32 => s.player.descend = true,
            c if c == b'g' as u32 || c == b'G' as u32 => {
                if s.fly_key_down || s.vitals.survival {
                    return;
                }
                s.fly_key_down = true;
                s.player.toggle_fly();
                s.mode_toggle
                    .set_state(if s.player.is_flying() { 1 } else { 0 });
            }
            c if (b'1' as u32..=b'9' as u32).contains(&c) => {
                s.inventory.set_selected_slot((c - b'1' as u32) as usize);
                game::sync_selected_block(&s.inventory, &mut s.player);
            }
            _ => match ke.keycode {
                libanyui_client::KEY_ESCAPE => {
                    if s.mouse_captured {
                        release_mouse(s);
                    } else {
                        save_if_needed(s);
                        s.app_mode = AppMode::MainMenu;
                        menu::refresh_menu_state(s);
                    }
                }
                libanyui_client::KEY_LEFT => s.player.look_left = true,
                libanyui_client::KEY_RIGHT => s.player.look_right = true,
                libanyui_client::KEY_UP => s.player.look_up = true,
                libanyui_client::KEY_DOWN => s.player.look_down = true,
                _ => {}
            },
        }
    });

    window_ref.on_key_up(|ke| {
        let s = unsafe { STATE.as_mut().unwrap() };
        if s.app_mode != AppMode::InGame {
            return;
        }
        let ch = ke.char_code;
        if ch == b'e' as u32 || ch == b'E' as u32 || ke.keycode == 0x12 {
            s.inventory_key_down = false;
        }
        if ch == b'g' as u32 || ch == b'G' as u32 || ke.keycode == 0x22 {
            s.fly_key_down = false;
        }
        match ch {
            c if c == b'w' as u32 || c == b'W' as u32 => s.player.forward = false,
            c if c == b's' as u32 || c == b'S' as u32 => s.player.backward = false,
            c if c == b'a' as u32 || c == b'A' as u32 => s.player.left = false,
            c if c == b'd' as u32 || c == b'D' as u32 => s.player.right = false,
            c if c == b' ' as u32 => s.player.jump = false,
            c if c == b'f' as u32 || c == b'F' as u32 => s.player.ascend = false,
            c if c == b'c' as u32 || c == b'C' as u32 => s.player.descend = false,
            _ => match ke.keycode {
                libanyui_client::KEY_LEFT => s.player.look_left = false,
                libanyui_client::KEY_RIGHT => s.player.look_right = false,
                libanyui_client::KEY_UP => s.player.look_up = false,
                libanyui_client::KEY_DOWN => s.player.look_down = false,
                _ => {}
            },
        }
    });

    let canvas_ref = unsafe { &STATE.as_ref().unwrap().canvas };
    canvas_ref.on_mouse_down(|x, y, button| {
        let s = unsafe { STATE.as_mut().unwrap() };
        if s.app_mode != AppMode::InGame {
            return;
        }
        if s.backpack {
            if button == 1 {
                ui::inventory_click(&mut s.inventory, s.canvas_w, s.canvas_h, x, y);
                game::sync_selected_block(&s.inventory, &mut s.player);
            }
            return;
        }
        if !s.mouse_captured {
            if button == 1 {
                capture_mouse(s);
            }
            return;
        }
        match button {
            1 => {
                s.mining_active = true;
                game::reset_mining(s);
            }
            2 => place_targeted_block(s),
            _ => {}
        }
    });

    canvas_ref.on_mouse_up(|_x, _y, button| {
        let s = unsafe { STATE.as_mut().unwrap() };
        if button == 0 || button == 1 {
            s.mining_active = false;
            game::reset_mining(s);
        }
    });

    canvas_ref.on_wheel(|dz| {
        let s = unsafe { STATE.as_mut().unwrap() };
        if s.app_mode == AppMode::InGame && s.mouse_captured && dz != 0 {
            s.inventory.select_next_filled(-dz.signum());
            game::sync_selected_block(&s.inventory, &mut s.player);
        }
    });
    canvas_ref.on_mouse_delta(|dx, dy| {
        let s = unsafe { STATE.as_mut().unwrap() };
        if s.app_mode == AppMode::InGame && s.mouse_captured {
            s.player.mouse_move(dx as f32, dy as f32);
        }
    });

    window_ref.set_fullscreen_capable(false);

    window_ref.on_fullscreen_enter(|_| {
        let s = unsafe { STATE.as_mut().unwrap() };
        s.fullscreen = true;
        game::update_canvas_size(s);
        if s.app_mode == AppMode::InGame && !s.backpack {
            capture_mouse(s);
        }
    });

    window_ref.on_fullscreen_exit(|_| {
        let s = unsafe { STATE.as_mut().unwrap() };
        s.fullscreen = false;
        release_mouse(s);
        game::update_canvas_size(s);
    });

    unsafe {
        STATE.as_mut().unwrap().fps_last_ms = anyos_std::sys::uptime_ms();
    }

    anyos_std::println!("forger: entering event loop");
    // Match the existing 60 Hz simulation step on accelerated devices.
    let period_ms = if gl::get_hw_backend() { 16 } else { 33 };
    libanyui_client::set_timer(period_ms, || {
        game::game_tick();
    });
    libanyui_client::run();
}
