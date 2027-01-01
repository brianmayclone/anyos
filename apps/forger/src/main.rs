//! Start of the game: loads what it needs, opens the window and sets the timer
//! that calls `game`. The same file is the entry for the server and for the versions outside
//! of anyOS.

#![no_std]
#![no_main]
#![allow(static_mut_refs)]

anyos_std::entry!(main);

use alloc::vec::Vec;

use libgl_client as gl;

// The core, under the names it had when it was a part of this program.
use libforger::{angling, archery, beacon, block, campaign, chimes, circuit, clock, diving, fire, gait, goals, hearth, held, hollows, inventory, lab, land, life, machines, math, music, noise, outside, physics, plants, prints, reactor, relief, research, rest, sim, story, survival, tokamak, weather, world};

mod advice;
mod almanac;
mod audio;
mod quiet;
mod caverns;
mod chase;
mod credits;
mod death;
mod display;
mod eruption;
mod frost;
mod files;
mod saver;
mod game;
mod input;
mod intro;
mod options;
mod keys;
mod lessons;
mod icons;
mod net;
mod lines;
mod session;
mod splash;
mod wake;
mod menu;
#[cfg_attr(not(feature = "scenes"), allow(dead_code))]
mod demo;
mod logo;
mod materials;
mod mesh;
mod slumber;
mod paint;
mod pasteboard;
mod player;
mod render;
mod save;
mod settings;
mod state;
#[path = "render/surface.rs"]
mod surface;
#[allow(dead_code)] // The tool that paints them uses more of it.
mod textures;
mod terminal;
mod treesnow;
mod reader;
mod tinkle;
mod tome;
mod theatre;
#[cfg_attr(not(target_family = "wasm"), path = "touch/none.rs")]
mod touch;
mod ui;
mod update;
mod voices;

use render::Renderer;
use settings::GameSettings;
use state::{AppMode, GameState, STATE};
use world::World;







/// What the rules get from anyOS.
static ANYOS: outside::Outside = outside::Outside {
    uptime: anyos_std::sys::uptime_ms,
    note: |line| anyos_std::println!("{}", line),
};

fn main() {
    outside::set(&ANYOS);
    let mut args = [0u8; anyos_std::process::ARGS_MAX];
    let opts = anyos_std::process::args(&mut args);
    if options::beside(opts) {
        return;
    }
    if !libanyui_client::init() {
        anyos_std::println!("forger: FATAL - failed to load libanyui.so");
        return;
    }
    anyos_std::i18n::init();
    anyos_std::println!("forger: anyui initialized");

    // Tests and pictures may ask for another size.
    let size = opts.split_whitespace().find_map(|arg| arg.strip_prefix("--size=")?.split_once('x'));
    let (wide, high) = size.and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?))).unwrap_or((800, 600));
    let window = libanyui_client::Window::new("Forger", 50, 50, wide, high);
    let canvas = libanyui_client::Canvas::new(wide, high);
    canvas.set_dock(libanyui_client::DOCK_FILL);
    canvas.set_console_input();
    window.add(&canvas);
    window.set_visible(true);

    let canvas_w = canvas.get_stride();
    let canvas_h = canvas.get_height();

    splash::begin(canvas);
    splash::stage("Heating the forge", 0.12, 1);
    if !gl::init() {
        anyos_std::println!("forger: FATAL - failed to load libgl.so");
        return;
    }
    anyos_std::println!(
        "forger: libgl loaded, canvas={}x{}",
        canvas_w,
        canvas_h
    );
    let fps_log = options::has(opts, "--fps-log");
    gl::gl_init(canvas_w, canvas_h);
    if options::has(opts, "--software") {
        gl::set_hw_backend(false);
    }
    // apply_settings brings the picture to its size.
    let settings = GameSettings::load(gl::get_hw_backend());
    if settings.updates {
        update::look();
    }
    gl::set_target_refresh_hz(60);
    gl::enable(gl::GL_DEPTH_TEST);
    gl::depth_func(gl::GL_LESS);
    gl::enable(gl::GL_CULL_FACE);
    gl::cull_face(gl::GL_BACK);

    if !libphysics_client::init() {
        anyos_std::println!("forger: FATAL - failed to load libphysics.so");
        return;
    }
    anyos_std::println!("forger: libphysics loaded");

    splash::stage("Mixing the materials", 0.8, 24);
    let reader = materials::Reader::start(materials::Pictures::choose(gl::get_hw_backend()));
    let atlas = reader.small(splash::rest);
    let mut renderer = Renderer::init(&atlas, reader);
    renderer.phases.on = fps_log;

    let mut preview_world = World::with_land(42, land::NEWEST);
    anyos_std::println!("forger: generating preview chunks...");
    splash::stage("Laying out the land", 0.7, 26);
    preview_world.load_start();

    let keys: Vec<(i32, i32)> = preview_world.chunks.keys().copied().collect();
    for (cx, cz) in &keys {
        let m = mesh::build_chunk_mesh(&preview_world, *cx, *cz);
        renderer.upload_chunk(*cx, *cz, m);
        splash::tick();
        if let Some(chunk) = preview_world.chunks.get_mut(&(*cx, *cz)) {
            chunk.dirty = false;
        }
    }

    splash::linger("Polishing the surfaces", || {
        renderer.refine();
        renderer.refining()
    });
    let lessons = lessons::Lessons::new(settings.lessons);
    let menu = menu::Menu::new(&settings, splash::end());
    let icons = icons::Icons::new(&atlas.color);
    let parts = state::Parts { window, canvas, size: [canvas_w, canvas_h], menu, settings, lessons, icons, renderer, world: preview_world, fps_log, quiet: quiet::Quiet::from(opts), measure: quiet::Measure::from(opts) };
    unsafe {
        STATE = Some(GameState::new(parts));
        options::begin(STATE.as_mut().unwrap(), opts);
    }

    input::listen();
    let window_ref = unsafe { &STATE.as_ref().unwrap().window };
    window_ref.on_close(|_| {
        let s = unsafe { STATE.as_ref().unwrap() };
        state::save_if_needed(s);
    });

    window_ref.set_fullscreen_capable(false);

    window_ref.on_fullscreen_enter(|_| {
        let s = unsafe { STATE.as_mut().unwrap() };
        s.fullscreen = true;
        display::turned(s);
        game::update_canvas_size(s);
        if s.app_mode == AppMode::InGame && s.intro.is_none() && !s.backpack {
            input::capture_mouse(s);
        }
    });

    window_ref.on_fullscreen_exit(|_| {
        let s = unsafe { STATE.as_mut().unwrap() };
        s.fullscreen = false;
        display::turned(s);
        input::release_mouse(s);
        game::update_canvas_size(s);
    });

    unsafe {
        display::begin(STATE.as_mut().unwrap());
        STATE.as_mut().unwrap().fps_last_ms = anyos_std::sys::uptime_ms();
    }

    anyos_std::println!("forger: entering event loop");
    // The step of the simulation. A slower machine simply takes longer.
    libanyui_client::set_timer(16, || {
        game::game_tick();
    });
    libanyui_client::run();
}
