//! Start of the game: options, window, keys and mouse, and the timer that calls
//! `game`. The same file is the entry for the server and for the versions outside
//! of anyOS.

#![no_std]
#![no_main]
#![allow(unused, dead_code, static_mut_refs)]

anyos_std::entry!(main);

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use libgl_client as gl;

mod archery;
mod audio;
mod block;
mod campaign;
mod quiet;
mod chase;
mod circuit;
mod clock;
mod credits;
mod fire;
mod frost;
mod files;
#[cfg(any(target_os = "none", feature = "native"))]
mod saver;
mod game;
mod hearth;
mod gait;
mod goals;
mod reactor;
mod tokamak;
mod research;
mod keys;
mod held;
mod lessons;
mod icons;
mod inventory;
mod lab;
mod land;
mod angling;
mod beacon;
mod life;
mod net;
mod lines;
mod session;
mod sim;
mod machines;
mod splash;
mod menu;
mod demo;
mod diving;
mod logo;
mod materials;
mod math;
mod mesh;
mod noise;
mod physics;
mod prints;
mod relief;
mod rest;
mod slumber;
mod plants;
mod paint;
mod pasteboard;
mod player;
mod render;
mod save;
mod settings;
mod state;
mod story;
#[path = "render/surface.rs"]
mod surface;
mod survival;
mod textures;
#[cfg_attr(not(target_family = "wasm"), path = "touch/none.rs")]
mod touch;
mod ui;
mod update;
mod weather;
mod world;

use inventory::Inventory;
use player::Player;
use render::Renderer;
use settings::GameSettings;
use state::{world_query, AppMode, GameState, STATE};
use world::World;

pub(crate) fn capture_mouse(s: &mut GameState) {
    s.mouse_captured = true;
    s.window.set_cursor_visible(false);
    gl::set_cursor_captured(true);
}

pub(crate) fn release_mouse(s: &mut GameState) {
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

/// The right button: use what is in view, or put down what is in hand.
pub(crate) fn place_targeted_block(s: &mut GameState) {
    if session::reel(s, true) || session::draw(s) {
        return;
    }
    if session::speak(s) || session::care(s) {
        game::sync_selected_block(&s.inventory, &mut s.player);
        return;
    }
    if session::join_craft(s) || session::handle(s) {
        return;
    }
    if session::lift(s) {
        return;
    }
    if session::pour(s) {
        game::sync_selected_block(&s.inventory, &mut s.player);
        return;
    }
    let ([ex, ey, ez], yaw, pitch) = session::sight(s);
    if let Some(hit) = player::raycast(&s.sim.world, ex, ey, ez, yaw, pitch) {
        if session::touch(s, [hit.x, hit.y, hit.z]) {
            return;
        }
        if session::cast(s) || session::eat(s) || session::wear(s) {
            return;
        }
        let vehicle = s.inventory.selected_block().is_some_and(block::is_vehicle);
        let rail = block::item(s.sim.world.get_block(hit.x, hit.y, hit.z)) == block::RAIL;
        session::put(s, if vehicle && rail { [hit.x, hit.y, hit.z] } else { [hit.prev_x, hit.prev_y, hit.prev_z] });
        game::sync_selected_block(&s.inventory, &mut s.player);
    } else if !session::cast(s) && !session::eat(s) {
        session::wear(s);
    }
}

pub(crate) fn save_if_needed(s: &GameState) {
    // Never two at the same file, and the newest last.
    #[cfg(any(target_os = "none", feature = "native"))]
    {
        saver::settle();
        if let session::Session::Host { door, .. } = &s.session {
            door.flush();
        }
    }
    if let Some(snapshot) = state::snapshot(s) {
        save::save_world_snapshot(&snapshot);
    }
}

/// Save now and then while the game goes on. False if the last time has not
/// ended yet.
pub(crate) fn save_beside(s: &mut GameState) -> bool {
    #[cfg(any(target_os = "none", feature = "native"))]
    {
        if saver::busy() {
            return false;
        }
        if saver::outcome() == Some(false) {
            session::say(s, "", anyos_std::i18n::t("The world could not be saved. Is the disk full?"));
        }
        if let Some(snapshot) = state::snapshot(s) {
            saver::begin(snapshot);
        }
    }
    #[cfg(not(any(target_os = "none", feature = "native")))]
    save_if_needed(s);
    true
}

/// Keys while a line is written or an order chosen. False if the key is for
/// the game.
fn typed(s: &mut GameState, key: u32, ch: u32) -> bool {
    use libanyui_client::{KEY_BACKSPACE, KEY_ENTER, KEY_ESCAPE};
    if let Some(line) = &mut s.chat {
        match key {
            KEY_ESCAPE => s.chat = None,
            KEY_ENTER => {
                let line = s.chat.take().unwrap_or_default();
                session::talk(s, &line);
            }
            KEY_BACKSPACE => {
                line.pop();
            }
            _ => {
                if let Some(c) = char::from_u32(ch).filter(|c| ch != 0 && !c.is_control()) {
                    if line.len() + c.len_utf8() <= net::protocol::CHAT {
                        line.push(c);
                    }
                }
            }
        }
        return true;
    }
    if s.diary.is_some() {
        match key {
            KEY_ESCAPE => s.diary = None,
            KEY_ENTER => ui::diary::pin(s),
            libanyui_client::KEY_UP => ui::diary::step(s, -1),
            libanyui_client::KEY_DOWN => ui::diary::step(s, 1),
            _ if ch == 'j' as u32 || ch == 'J' as u32 => s.diary = None,
            // Walking goes on while one reads.
            _ => return false,
        }
        return true;
    }
    if campaign::asks(s).is_some() {
        let number = ch.wrapping_sub('1' as u32);
        if number < 9 {
            campaign::choose(s, number as u8);
            return true;
        }
    }
    if s.orders {
        let number = ch.wrapping_sub('1' as u32) as usize;
        if let Some(&order) = life::Order::ALL.get(number) {
            session::order(s, order);
        } else if number == life::Order::ALL.len() {
            session::call_helper(s);
        } else if key != KEY_ESCAPE && ch != 'h' as u32 && ch != 'H' as u32 {
            // Walking goes on while the list is open.
            return false;
        }
        s.orders = false;
        return true;
    }
    match char::from_u32(ch) {
        Some('t' | 'T') if s.session.online() => {
            s.player.clear_keys();
            s.chat = Some(String::new());
        }
        Some('j' | 'J') if s.campaign.is_some() && !s.backpack => {
            s.sheet = None;
            s.diary = Some(0);
        }
        Some('h' | 'H') if session::engine(s).is_some() => session::call(s, physics::train::Call::Whistle),
        Some('v' | 'V') if s.player.seat.is_some() || s.renderer.under && s.vitals.breath.worn || s.vitals.suit => s.outside = !s.outside,
        Some('x' | 'X') if session::engine(s).is_some() => session::call(s, physics::train::Call::Uncouple),
        Some('m' | 'M') => s.sheet = if s.sheet.is_some() { None } else { Some(ui::chart::Sheet::open(s)) },
        Some('h' | 'H') => match session::helper(s) {
            Some(_) => s.orders = true,
            None => session::call_helper(s),
        },
        _ => return false,
    }
    true
}

fn main() {
    let mut args = [0u8; anyos_std::process::ARGS_MAX];
    let opts = anyos_std::process::args(&mut args);
    if opts.split_whitespace().any(|arg| arg == "--server") {
        // Services look at the exit code.
        if !net::alone::run(opts) {
            anyos_std::process::exit(1);
        }
        return;
    }
    if let Some((_, order)) = opts.split_once("--tell=") {
        // --after=60 --tell=stop: an order for later.
        let after = opts.split_whitespace().find_map(|arg| arg.strip_prefix("--after=")).and_then(|v| v.parse::<u32>().ok());
        anyos_std::process::sleep(after.unwrap_or(0).min(86_400) * 1000);
        if !net::alone::tell(order.trim()) {
            anyos_std::process::exit(1);
        }
        return;
    }
    // --outage: a server that falls over; --outage-watch runs beside the game.
    if opts.split_whitespace().any(|arg| arg == "--outage-watch") {
        demo::outage();
        return;
    }
    if opts.split_whitespace().any(|arg| arg == "--outage") {
        anyos_std::process::spawn_here("/Applications/Forger.app/Forger", "Forger --outage-watch");
        anyos_std::process::sleep(2500);
    }
    // --crowd=12 --join=127.0.0.1 --password=...: a server full of guests.
    #[cfg(any(target_os = "none", feature = "native"))]
    {
        let of = |name: &str| opts.split_whitespace().find_map(|arg| arg.strip_prefix(name));
        if let Some(count) = of("--crowd-watch=") {
            demo::crowd::run(count.parse().unwrap_or(12));
            return;
        }
        if opts.split_whitespace().any(|arg| arg == "--night-guest") {
            demo::night::guest();
            return;
        }
        if opts.split_whitespace().any(|arg| arg == "--together-again") {
            demo::together::again();
            return;
        }
        if let Some(count) = of("--crowd=") {
            demo::crowd::begin(count);
        }
        // --visitors: three guests who keep trying to come in.
        if opts.split_whitespace().any(|arg| arg == "--visitors") {
            anyos_std::process::spawn_here("/Applications/Forger.app/Forger", "Forger --crowd-watch=3");
        }
        if opts.split_whitespace().any(|arg| arg == "--together") {
            demo::together::begin();
        }
    }
    // --company: a server and a second guest come along, for pictures. With
    // --join=127.0.0.1 this window is the guest.
    if opts.split_whitespace().any(|arg| arg == "--company") {
        demo::company(opts.contains("--join="));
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
    let fps_log = opts.split_whitespace().any(|arg| arg == "--fps-log");
    gl::gl_init(canvas_w, canvas_h);
    if opts.split_whitespace().any(|arg| arg == "--software") {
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
    let mut total_verts: u32 = 0;
    for (cx, cz) in &keys {
        let m = mesh::build_chunk_mesh(&preview_world, *cx, *cz);
        let vc = m.vertex_count;
        total_verts += vc;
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
    let world_summaries = save::load_world_summaries();

    unsafe {
        STATE = Some(GameState {
            beacons: Default::default(),
            canvas,
            window,
            menu,
            app_mode: AppMode::MainMenu,
            settings,
            world_summaries,
            current_world_id: String::new(),
            current_world_name: String::new(),
            canvas_w,
            canvas_h,
            fb_w: canvas_w,
            fb_h: canvas_h,
            render_divisor: 1,
            shadows: false,
            sim: sim::Sim::new(preview_world),
            session: session::Session::Alone,
            absent: Vec::new(),
            search: None,
            day_seconds: 600,
            talk: Vec::new(),
            sheet: None,
            diary: None,
            deal: None,
            goals: goals::Goals::default(),
            campaign: None,
            goals_in: 0,
            lessons,
            lift_hints: 0,
            chat: None,
            orders: false,
            held: Default::default(),
            rest: Default::default(),
            abed: None,
            night: Default::default(),
            feast: 0,
            struck: 0.0,
            rattle: 0.0,
            hit_at: 0,
            shake: 0.0,
            icons,
            sound: Some(audio::Sound::new()),
            demo: None,
            renderer,
            player: Player::new_uninit(),
            inventory: Inventory::new(),
            fps_log,
            quiet: quiet::Quiet::from(opts),
            fps_frame_count: 0,
            fps_worst: 0,
            fps_begin: 0,
            home: None,
            page: 0,
            lab: None,
            topic: 0,
            alarm: 0,
            ring_news: None,
            outside: false,
            chase: Default::default(),
            sway: Default::default(),
            frost: Default::default(),
            on_lift: false,
            fps_last_ms: anyos_std::sys::uptime_ms(),
            fps_display: 0,
            upscale_buffer: vec![0u32; (canvas_w * canvas_h) as usize],
            clock: survival::Clock::default(),
            vitals: survival::Vitals::new(false),
            backpack: false,
            inventory_key_down: false,
            fly_key_down: false,
            rescue_notice: 0,
            mouse_captured: false,
            fullscreen: false,
            in_world: false,
            preview_height: 0.0,
            mining_active: false,
            mining_target: None,
            mining_progress: 0.0,
            autosave_at_ms: anyos_std::sys::uptime_ms().wrapping_add(4000),
        });
    }

    unsafe {
        let s = STATE.as_mut().unwrap();
        let number = |name: &str| {
            opts.split_whitespace().find_map(|arg| arg.strip_prefix(name)?.parse::<u32>().ok())
        };
        // --open=ID: go on with a saved world.
        if let Some(id) = opts.split_whitespace().find_map(|arg| arg.strip_prefix("--open=")) {
            menu::open_world(s, id);
            anyos_std::println!("forger: opened {} in {}: known={} deeds={:?} supplies={} cores={}", id, save::data_root(), s.sim.science.research.known, s.sim.science.research.deeds, s.inventory.counts_snapshot().iter().map(|n| *n as u32).sum::<u32>(), s.sim.reactors.units.len());
        }
        if opts.split_whitespace().any(|arg| arg == "--showcase") {
            // Scenes are started from a console, where a letter may be lost.
            anyos_std::println!("forger: showcase with {}", opts);
            state::load_runtime_world(s, save::fresh_world(number("--seed=").unwrap_or(164), number("--land=").unwrap_or(0) as u8, opts.split_whitespace().any(|arg| arg == "--tasks")));
            s.app_mode = AppMode::InGame;
            s.settings.shadows_enabled = true;
            // --rays: with traced light, if the card can.
            s.settings.rays |= opts.split_whitespace().any(|arg| arg == "--rays");
            // --depth=off, light or strong: what is out of focus.
            for (name, depth) in ["off", "light", "strong"].into_iter().zip(settings::DepthBlur::ALL) {
                if opts.split_whitespace().any(|arg| arg.strip_prefix("--depth=") == Some(name)) {
                    s.settings.depth = depth;
                }
            }
            // --taa: edges from several pictures.
            if opts.split_whitespace().any(|arg| arg == "--taa") {
                s.settings.smoothing = settings::Smoothing::Pictures;
            }
            for (arg, way) in [("--dlaa", settings::Smoothing::Card), ("--dlss", settings::Smoothing::CardFine), ("--dlss-fast", settings::Smoothing::CardFast)] {
                if opts.split_whitespace().any(|a| a == arg) {
                    s.settings.smoothing = way;
                }
            }
            // --lessons: with the introduction, as at the very first time.
            let first = opts.split_whitespace().any(|arg| arg == "--lessons");
            s.lessons = lessons::Lessons::new(if first { 0 } else { lessons::ALL });
            if opts.split_whitespace().any(|arg| arg == "--ruin") {
                s.demo = Some(demo::Demo::build(s));
            }
            if opts.split_whitespace().any(|arg| arg == "--year") {
                s.demo = Some(demo::Demo::year());
            }
            if opts.split_whitespace().any(|arg| arg == "--tour") {
                s.demo = Some(demo::Demo::tour(s));
            }
            if opts.split_whitespace().any(|arg| arg == "--village") {
                s.demo = Some(demo::village(s));
            }
            if opts.split_whitespace().any(|arg| arg == "--talk") {
                s.demo = Some(demo::talk(s));
            }
            if opts.split_whitespace().any(|arg| arg == "--craft") {
                s.demo = Some(demo::ride::raft(s));
            }
            if opts.split_whitespace().any(|arg| arg == "--ship") {
                s.demo = Some(demo::ride::ship(s));
            }
            if opts.split_whitespace().any(|arg| arg == "--ice") {
                s.demo = Some(demo::ice::ice(s));
            }
            if opts.split_whitespace().any(|arg| arg == "--anchor") {
                s.demo = Some(demo::ride::anchor(s));
            }
            if opts.split_whitespace().any(|arg| arg == "--cart") {
                s.demo = Some(demo::ride::cart(s));
            }
            if opts.split_whitespace().any(|arg| arg == "--grid") {
                s.demo = Some(demo::grid(s));
            }
            #[cfg(any(target_os = "none", feature = "native"))]
            if opts.split_whitespace().any(|arg| arg == "--night") {
                s.demo = Some(demo::night::night(s));
            }
            if opts.split_whitespace().any(|arg| arg == "--shadows") {
                s.demo = Some(demo::shadows::shadows(s, opts.contains("--shadow-map=")));
            }
            if opts.split_whitespace().any(|arg| arg == "--siege") {
                s.demo = Some(demo::siege::siege(s));
            }
            if opts.split_whitespace().any(|arg| arg == "--bedside") {
                demo::bedside::bedside(s);
            }
            if opts.split_whitespace().any(|arg| arg == "--home") {
                s.demo = Some(demo::home::home(s));
            }
            if opts.split_whitespace().any(|arg| arg == "--farm") {
                s.demo = Some(demo::farm::farm(s));
            }
            if opts.split_whitespace().any(|arg| arg == "--gate") {
                s.demo = Some(demo::farm::gate(s));
            }
            if opts.split_whitespace().any(|arg| arg == "--blaze" || arg == "--camp") {
                s.demo = Some(demo::blaze::blaze(s, opts.split_whitespace().any(|arg| arg == "--camp")));
            }
            if let Some(arg) = opts.split_whitespace().find(|arg| matches!(*arg, "--hunt" | "--tracks")) {
                s.demo = Some(demo::hunt::hunt(s, arg == "--tracks"));
            }
            if opts.split_whitespace().any(|arg| arg == "--garden") {
                s.demo = Some(demo::garden::garden(s));
            }
            if opts.split_whitespace().any(|arg| arg == "--lab") {
                s.demo = Some(demo::chemistry::lab(s));
            }
            let ride = opts.split_whitespace().find_map(|arg| match arg {
                "--express" => Some(demo::express::Part::Station),
                "--express=built" => Some(demo::express::Part::Built),
                "--express=curve" => Some(demo::express::Part::Curve),
                "--express=tunnel" => Some(demo::express::Part::Tunnel),
                _ => None,
            });
            if let Some(part) = ride {
                s.demo = Some(demo::express::express(s, part));
            }
            if opts.split_whitespace().any(|arg| arg == "--coal") {
                s.demo = Some(demo::coal::coal(s));
            }
            if opts.split_whitespace().any(|arg| arg == "--plant") {
                s.demo = Some(demo::plant::plant(s));
            }
            if opts.split_whitespace().any(|arg| arg == "--way") {
                s.demo = Some(demo::way::way(s));
            }
            if opts.split_whitespace().any(|arg| arg == "--ring") {
                s.demo = Some(demo::ring::ring(s));
            }
            if opts.split_whitespace().any(|arg| arg == "--rolling") {
                s.demo = Some(demo::rolling::rolling(s));
            }
            if opts.split_whitespace().any(|arg| arg == "--works") {
                s.demo = Some(demo::works::works(s));
            }
            if opts.split_whitespace().any(|arg| arg == "--crypt") {
                s.demo = Some(demo::crypt::crypt(s));
            }
            if opts.split_whitespace().any(|arg| arg == "--cast") {
                s.demo = Some(demo::portraits::cast(s));
            }
            if opts.split_whitespace().any(|arg| arg == "--portraits") {
                s.demo = Some(demo::portraits::portraits(s));
            }
            if opts.split_whitespace().any(|arg| arg == "--apprentice") {
                s.demo = Some(demo::apprentice::apprentice(s));
            }
            if opts.split_whitespace().any(|arg| arg == "--sandbox") {
                s.demo = Some(demo::sandbox::sandbox(s));
            }
            if opts.split_whitespace().any(|arg| arg == "--burrow") {
                s.demo = Some(demo::burrow::burrow(s));
            }
            if opts.split_whitespace().any(|arg| arg == "--peaks") {
                s.demo = Some(demo::peaks::peaks(s));
            }
            if opts.split_whitespace().any(|arg| arg == "--front") {
                s.demo = Some(demo::storm::front(s));
            }
            if opts.split_whitespace().any(|arg| arg == "--storm") {
                s.demo = Some(demo::storm::storm(s));
            }
            if opts.split_whitespace().any(|arg| arg == "--chapel") {
                s.demo = Some(demo::chapel::chapel(s));
            }
            if opts.split_whitespace().any(|arg| arg == "--cave") {
                s.demo = Some(demo::cave::cave(s));
            }
            if opts.split_whitespace().any(|arg| arg == "--casting") {
                s.demo = Some(demo::casting::casting(s));
            }
            if opts.split_whitespace().any(|arg| arg == "--dive") {
                s.demo = Some(demo::diving::dive(s));
            } else if opts.split_whitespace().any(|arg| arg == "--fishing") {
                s.demo = Some(demo::fishing::fishing(s));
            }
            if opts.split_whitespace().any(|arg| arg == "--backpack" || arg == "--crafting") {
                s.backpack = true;
                s.page = opts.split_whitespace().any(|arg| arg == "--crafting") as u8;
            }
            if opts.split_whitespace().any(|arg| arg == "--fresh") {
                // As a new player finds a world made on the start page.
                if let Some(world) = save::create_world("Fresh", number("--seed=").unwrap_or(164), true) {
                    menu::open_world(s, &world.id);
                    let trains = &s.sim.rails.trains;
                    anyos_std::println!("forger: new world, land {}, {} trains with {} cars", s.sim.world.land, trains.len(), trains.iter().map(|t| t.cars.len()).sum::<usize>());
                }
            }
            if opts.split_whitespace().any(|arg| arg == "--story") {
                s.demo = Some(demo::lastrail::first_chapter(s));
            }
            if let Some(arg) = opts.split_whitespace().find(|arg| matches!(*arg, "--story=2" | "--story=ride" | "--story=3" | "--story=water" | "--story=houses" | "--story=storm")) {
                s.demo = Some(match arg {
                    "--story=3" | "--story=water" | "--story=houses" | "--story=storm" => demo::worth::third_chapter(s, arg),
                    _ => demo::lastrail::second_chapter(s, arg == "--story=ride"),
                });
            }
            if opts.split_whitespace().any(|arg| arg == "--story=light") {
                s.demo = Some(demo::light::fourth_chapter(s));
            }
            if opts.split_whitespace().any(|arg| arg == "--story=north") {
                s.demo = Some(demo::northway::fifth_chapter(s));
            }
            if opts.split_whitespace().any(|arg| arg == "--story=plant") {
                s.demo = Some(demo::fog::plant(s));
            }
            for (held, arg) in ["--story=flood", "--story=dam"].into_iter().enumerate() {
                if opts.split_whitespace().any(|o| o == arg) {
                    s.demo = Some(demo::flood::seventh_chapter(s, held as u8));
                }
            }
            for (way, arg) in ["--story=sun", "--story=meters", "--story=tower"].into_iter().enumerate() {
                if opts.split_whitespace().any(|o| o == arg) {
                    s.demo = Some(demo::sun::last_chapter(s, way as u8));
                }
            }
            for (way, arg) in ["--story=wolfhunt", "--story=flock", "--story=meat"].into_iter().enumerate() {
                if opts.split_whitespace().any(|o| o == arg) {
                    s.demo = Some(demo::wolves::wolves(s, way as u8));
                }
            }
            if opts.split_whitespace().any(|arg| arg == "--story=glass") {
                s.demo = Some(demo::glasshouse::glasshouse(s));
            }
            if opts.split_whitespace().any(|arg| arg == "--story=express") {
                s.demo = Some(demo::express::story(s));
            }
            if opts.split_whitespace().any(|arg| arg == "--story=shed") {
                s.demo = Some(demo::second::second(s));
            }
            if opts.split_whitespace().any(|arg| arg == "--story=debts") {
                s.demo = Some(demo::debts::debts(s));
            }
            if opts.split_whitespace().any(|arg| arg == "--story=mine") {
                s.demo = Some(demo::mine::mine(s));
            }
            if opts.split_whitespace().any(|arg| arg == "--story=fire") {
                s.demo = Some(demo::wildfire::wildfire(s));
            }
            if opts.split_whitespace().any(|arg| arg == "--story=cape") {
                s.demo = Some(demo::cape::cape(s));
            }
            if opts.split_whitespace().any(|arg| arg == "--story=errands") {
                s.demo = Some(demo::errands::errands(s));
            }
            if opts.split_whitespace().any(|arg| arg == "--story=stone") {
                s.demo = Some(demo::stone::sixth_chapter(s));
            }
            if opts.split_whitespace().any(|arg| arg == "--wagon") {
                s.demo = Some(demo::lastrail::wagon(s));
            }
            if opts.split_whitespace().any(|arg| arg == "--last-rail") {
                s.demo = Some(demo::lastrail::last_rail(s));
            }
            if opts.split_whitespace().any(|arg| arg == "--line") {
                s.demo = Some(demo::line::line(s));
            }
            if opts.split_whitespace().any(|arg| arg == "--portal") {
                s.demo = Some(demo::line::portal(s));
            }
            if opts.split_whitespace().any(|arg| arg == "--journey") {
                s.demo = Some(demo::line::journey(s));
            }
            if opts.split_whitespace().any(|arg| arg == "--prints") {
                s.demo = Some(demo::prints::prints(s));
            }
            s.renderer.bare = opts.split_whitespace().any(|arg| arg == "--bare");
            if opts.split_whitespace().any(|arg| arg == "--litter") {
                s.demo = Some(demo::litter::litter(s));
            }
            if opts.split_whitespace().any(|arg| arg == "--hull") {
                s.demo = Some(demo::hull::hull(s));
            }
            if opts.split_whitespace().any(|arg| arg == "--train") {
                s.demo = Some(demo::rails::train(s));
            }
            if opts.split_whitespace().any(|arg| arg == "--pond") {
                s.demo = Some(demo::pond(s));
            }
            if opts.split_whitespace().any(|arg| arg == "--reload") {
                s.demo = Some(demo::Demo::reload());
            }
            // --open=A,B: check these saved worlds.
            if let Some(ids) = opts.split_whitespace().find_map(|arg| arg.strip_prefix("--open=")) {
                demo::Demo::check_saves(s, ids);
            }
            // --by-hand: mouse and keys act. --reload-at=20: save and load then.
            if let Some(demo) = &mut s.demo {
                demo.by_hand |= opts.split_whitespace().any(|arg| arg == "--by-hand");
                demo.skip(number("--stop=").unwrap_or(0));
                demo.reload_at = number("--reload-at=").or(demo.reload_at);
            }
            if opts.split_whitespace().any(|arg| arg == "--torches") {
                for (x, z) in [(4, -3), (3, -9), (9, -13), (-9, -19), (12, -22), (-2, 4)] {
                    let ground = (1..120).rev().find(|&y| s.sim.world.get_block(x, y - 1, z) != block::AIR);
                    if let Some(y) = ground.filter(|&y| block::is_solid(s.sim.world.get_block(x, y - 1, z))) {
                        s.sim.world.set_block(x, y, z, block::TORCH);
                    }
                }
            }
            s.settings.reflections = true;
        }
        state::apply_settings(s);
        // --hour=18 --day=60: begin at six in the evening, a day per minute.
        // --hour=6:40 is possible too.
        let clock = opts.split_whitespace().find_map(|arg| arg.strip_prefix("--hour=")).and_then(|v| {
            let (h, m) = v.split_once(':').unwrap_or((v, "0"));
            Some(h.parse::<u32>().ok()?.min(23) as f32 + m.parse::<u32>().ok()?.min(59) as f32 / 60.0)
        });
        let (hour, day) = (clock, number("--day="));
        if hour.is_some() || day.is_some() {
            crate::clock::set_day(day.unwrap_or(s.settings.day_seconds()), hour.unwrap_or(9.0));
        }
        menu::refresh_menu_state(s);
        // --host opens the showcase to others, --join=ADDRESS visits a game.
        if opts.split_whitespace().any(|arg| arg == "--host") {
            session::open(s, net::rules::Rules { title: s.current_world_name.clone(), ..Default::default() });
        }
        // --passenger: a second Forger comes and steps on the craft.
        if opts.split_whitespace().any(|arg| arg == "--passenger") {
            demo::visitor();
        }
        // --season=3 --weather=2: a winter day with snowfall.
        let (season, kind) = (number("--season="), number("--weather="));
        if season.is_some() || kind.is_some() {
            let season = season.map_or(1.15, |n| n as f32 + 0.5);
            let kind = weather::Kind::from_u8(kind.unwrap_or(0) as u8).unwrap_or(weather::Kind::Clear);
            let falls = matches!(kind, weather::Kind::Rain | weather::Kind::Storm) as u32 as f32;
            let w = &mut s.sim.weather;
            w.set(season, kind, falls, if season > 3.0 { 0.45 + falls * 0.4 } else { 0.0 });
            w.settle();
        }
        // --stage=100: high water, --stage=0: a drought, --stage=50: as usual.
        if let Some(n) = number("--stage=") {
            s.sim.weather.stage = n as f32 / 50.0 - 1.0;
        }
        if let Some(n) = number("--snow=") {
            s.sim.weather.snow = n as f32 / 100.0;
        }
        // --shadow-map=2048: pixels to each side.
        if let Some(n) = number("--shadow-map=") {
            s.renderer.shadow_map = n as u32;
        }
        // --sight=500: blocks up to there.
        if let Some(n) = number("--sight=") {
            s.renderer.set_view_quality(0.0, Some(n as f32));
        }
        if opts.split_whitespace().any(|arg| arg == "--workshop") {
            demo::workshop(s);
        }
        if opts.split_whitespace().any(|arg| arg == "--zoo") {
            demo::zoo(s);
        }
        if let Some(address) = opts.split_whitespace().find_map(|arg| arg.strip_prefix("--join=")) {
            let password = opts.split_whitespace().find_map(|arg| arg.strip_prefix("--password=")).unwrap_or("");
            session::join(s, address, password, false);
            if opts.split_whitespace().any(|arg| arg == "--aboard") {
                s.demo = Some(demo::Demo::passenger());
            }
            #[cfg(any(target_os = "none", feature = "native"))]
            if opts.split_whitespace().any(|arg| arg == "--together") {
                s.demo = Some(demo::together::scene());
            }
        }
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
            if ke.keycode == libanyui_client::KEY_ESCAPE || ke.keycode == keys::F1 && s.app_mode == AppMode::Keys {
                menu::back(s);
            } else if ke.keycode == keys::F1 {
                menu::show_keys(s);
            } else if ke.ctrl() && !ke.altgr() && matches!(ke.char_code, 0x16 | 0x56 | 0x76) {
                s.menu.paste(pasteboard::paste());
            } else {
                s.menu.key(ke.keycode, ke.char_code);
            }
            return;
        }

        let ch = ke.char_code;
        if !s.backpack && typed(s, ke.keycode, ch) {
            return;
        }
        if ke.keycode == keys::F1 {
            s.backpack = false;
            s.lab = None;
            release_mouse(s);
            menu::show_keys(s);
            return;
        }
        if ke.keycode == libanyui_client::KEY_ENTER && !s.backpack && s.sheet.is_none() && s.demo.is_none() && s.lessons.next().is_some() {
            s.lessons.done = lessons::ALL;
            s.settings.keep_lessons(s.lessons.done);
            return;
        }
        if ch == b'e' as u32 || ch == b'E' as u32 {
            if !s.inventory_key_down {
                s.inventory_key_down = true;
                s.backpack = !s.backpack;
                s.lab = None;
                if s.backpack {
                    game::learn(s, lessons::Deed::Supplies);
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
            c if c == b'w' as u32 || c == b'W' as u32 => {
                s.player.gait.press(s.player.forward, anyos_std::sys::uptime_ms());
                s.player.forward = true;
            }
            c if c == b's' as u32 || c == b'S' as u32 => s.player.backward = true,
            c if c == b'a' as u32 || c == b'A' as u32 => s.player.left = true,
            c if c == b'd' as u32 || c == b'D' as u32 => s.player.right = true,
            c if c == b' ' as u32 => {
                s.player.jump = true;
                // Here, as a short tap may be over before the next step.
                game::learn(s, lessons::Deed::Jump);
            }
            c if c == b'f' as u32 || c == b'F' as u32 => s.player.ascend = true,
            c if c == b'c' as u32 || c == b'C' as u32 => s.player.descend = true,
            c if c == b'q' as u32 || c == b'Q' as u32 => session::toss(s),
            c if c == b'g' as u32 || c == b'G' as u32 => {
                if s.fly_key_down || s.vitals.survival {
                    return;
                }
                s.fly_key_down = true;
                s.player.toggle_fly();
            }
            c if (b'1' as u32..=b'9' as u32).contains(&c) => {
                s.inventory.set_selected_slot((c - b'1' as u32) as usize);
                game::sync_selected_block(&s.inventory, &mut s.player);
            }
            _ => match ke.keycode {
                libanyui_client::KEY_ESCAPE if s.sheet.is_some() => s.sheet = None,
                libanyui_client::KEY_ESCAPE if campaign::close(s) => {}
                libanyui_client::KEY_ESCAPE => {
                    release_mouse(s);
                    menu::pause(s);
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
            c if c == b'w' as u32 || c == b'W' as u32 => {
                s.player.gait.release();
                s.player.forward = false;
            }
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
            if button <= 1 {
                s.menu.click();
            }
            return;
        }
        if s.backpack {
            if button == 1 {
                if s.lab.is_some() {
                    session::operate(s, x, y);
                    return;
                }
                let (bench, known) = (session::bench(s), campaign::known(s));
                if let Some(recipe) = ui::inventory_click(&mut s.inventory, &mut s.page, bench, known, s.canvas_w, s.canvas_h, x, y) {
                    if let Some(client) = s.session.guest() {
                        client.send(net::protocol::ToServer::Craft(recipe as u8));
                    }
                }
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
            1 if session::hit(s) || session::unrail(s) => {}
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
        if button != 1 {
            session::reel(s, false);
            session::loose(s);
        }
    });

    canvas_ref.on_wheel(|dz| {
        let s = unsafe { STATE.as_mut().unwrap() };
        if s.app_mode != AppMode::InGame {
            s.menu.wheel(-dz.signum());
        } else if s.backpack && s.lab.is_none() {
            ui::table::roll(-dz.signum());
        } else if s.diary.is_some() {
            ui::diary::step(s, -dz.signum());
        } else if s.mouse_captured && dz != 0 {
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
    // The step of the simulation. A slower machine simply takes longer.
    libanyui_client::set_timer(16, || {
        game::game_tick();
    });
    libanyui_client::run();
}
