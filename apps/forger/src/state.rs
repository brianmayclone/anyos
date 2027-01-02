//! The running game at this machine: world, player, session, windows and what
//! is open now. Enters and leaves worlds and collects what has to be saved.

use alloc::string::String;
use alloc::vec::Vec;

use crate::inventory::Inventory;
use crate::menu::Menu;
use crate::player::Player;
use crate::render::Renderer;
use crate::save::{PlayerSnapshot, WorldSnapshot, WorldSummary};
use crate::settings::GameSettings;
use crate::world::World;
use crate::sim::Sim;
use crate::session::Session;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum AppMode {
    MainMenu,
    WorldSelect,
    /// The page of the campaign.
    Campaign,
    Settings,
    /// Looking for the games of others.
    Together,
    /// The own world for others.
    Hosting,
    /// The list of all keys.
    Keys,
    /// Who made the game.
    About,
    /// The world stands still behind a menu.
    Paused,
    InGame,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct MiningTarget {
    pub x: i32,
    pub y: i32,
    pub z: i32,
    pub block_id: crate::block::Id,
}

pub struct GameState {
    pub beacons: crate::beacon::Beacons,
    pub canvas: libanyui_client::Canvas,
    pub window: libanyui_client::Window,
    pub menu: Menu,
    pub app_mode: AppMode,
    pub settings: GameSettings,
    pub world_summaries: Vec<WorldSummary>,
    pub current_world_id: String,
    pub current_world_name: String,
    pub canvas_w: u32,
    pub canvas_h: u32,
    pub fb_w: u32,
    pub fb_h: u32,
    pub render_divisor: u32,
    /// Whether shadows are on the picture now.
    pub shadows: bool,
    pub sim: Sim,
    pub session: Session,
    /// Guests of earlier games in this world.
    pub absent: Vec<crate::net::server::Absent>,
    pub search: Option<crate::net::lan::Search>,
    /// Length of a day in the game of somebody else.
    pub day_seconds: u32,
    /// Lines of the talk and when they came.
    pub talk: Vec<(String, u32)>,
    /// What somebody of a village has offered, and when.
    /// The map, while it is open.
    pub sheet: Option<crate::ui::chart::Sheet>,
    /// The chosen row of the open diary.
    pub diary: Option<usize>,
    pub deal: Option<(crate::life::village::Speech, u32)>,
    pub goals: crate::goals::Goals,
    /// The story, in a world that has one.
    pub intro: Option<crate::intro::Intro>,
    pub campaign: Option<crate::campaign::Campaign>,
    /// Steps until the tasks are looked at again.
    pub goals_in: u32,
    /// What somebody of the story calls out.
    pub called: Option<crate::voices::Called>,
    /// Help for whoever gets stuck in the story.
    pub advice: crate::advice::Advice,
    /// The first steps of somebody new.
    pub lessons: crate::lessons::Lessons,
    /// How often it was said how a lift works.
    pub lift_hints: u8,
    /// The line being written.
    pub chat: Option<String>,
    pub past: crate::session::console::Past,
    /// The orders for the helper are open.
    pub orders: bool,
    /// The name of what was chosen last.
    pub held: crate::held::Held,
    /// Asleep in a bed.
    pub rest: crate::rest::Rest,
    /// The bed the player lies in, and how far the shared night is.
    pub abed: Option<[i32; 3]>,
    pub night: crate::rest::Night,
    /// Last look at the rockets of a feast.
    pub feast: u32,
    pub wakes: crate::wake::Wakes,
    pub wake_luck: crate::math::Random,
    /// When somebody last looked at the calendar.
    pub almanac: u32,
    pub terminal: crate::terminal::Terminal,
    /// The open pages of the book in the hall.
    pub tome: Option<usize>,
    pub reader: crate::reader::Reader,
    /// Its pages as a picture, made when they are first seen.
    pub paper: core::cell::RefCell<crate::ui::tome::Paper>,
    pub caverns: crate::caverns::Caverns,
    pub chimes: crate::chimes::Chimes,
    pub treesnow: crate::treesnow::Treesnow,
    /// Fades from one after a blow.
    pub struck: f32,
    /// Until the next click of the reel.
    pub rattle: f32,
    pub hit_at: u32,
    /// Trembling of the picture, from one to zero.
    pub shake: f32,
    /// Volcanoes that were awake a step ago.
    pub eruptions: crate::eruption::Known,
    pub icons: crate::icons::Icons,
    /// None only while it listens.
    pub sound: Option<crate::audio::Sound>,
    pub demo: Option<crate::demo::Demo>,
    pub renderer: Renderer,
    pub player: Player,
    pub inventory: Inventory,
    pub fps_log: bool,
    pub quiet: crate::quiet::Quiet,
    pub measure: crate::quiet::Measure,
    pub fps_frame_count: u32,
    /// The longest wait for a picture since the last report, and when the
    /// last one began.
    pub fps_worst: u32,
    pub fps_begin: u32,
    pub fps_last_ms: u32,
    /// The bed to wake up in.
    pub home: Option<[i32; 3]>,
    /// Page of the backpack: supplies, crafting or technology.
    pub page: u8,
    /// What is searched for in it.
    pub seek: crate::ui::seek::Seek,
    /// The edge of it that is pulled.
    pub grip: Option<crate::ui::grip::Grip>,
    /// The laboratory, desk or panel somebody works at, instead of the
    /// backpack.
    pub lab: Option<[i32; 3]>,
    /// The topic that is open on the desk.
    pub topic: u8,
    /// The worst alarm of a reactor nearby.
    pub alarm: u8,
    /// How much has happened to a Tokamak nearby.
    pub ring_news: Option<u8>,
    /// The own vehicle is seen from outside.
    pub outside: bool,
    pub chase: crate::chase::Chase,
    /// What a ship at anchor below the feet adds to the place.
    pub sway: crate::player::Sway,
    pub frost: crate::frost::Watch,
    pub on_lift: bool,
    pub fps_display: u32,
    pub upscale_buffer: Vec<u32>,
    pub clock: crate::survival::Clock,
    pub vitals: crate::survival::Vitals,
    pub backpack: bool,
    pub inventory_key_down: bool,
    pub fly_key_down: bool,
    pub rescue_notice: u32,
    /// When the player died, while `vitals.dead` is set.
    pub died_at: u32,
    pub mouse_captured: bool,
    pub fullscreen: bool,
    /// A world is loaded, whatever menu lies over it.
    pub in_world: bool,
    /// Height of the camera behind the start page, zero before the first picture.
    pub preview_height: f32,
    /// When the last picture behind the menu began.
    pub preview_ms: u32,
    pub mining_active: bool,
    pub mining_target: Option<MiningTarget>,
    pub mining_progress: f32,
    pub autosave_at_ms: u32,
}

pub static mut STATE: Option<GameState> = None;

pub extern "C" fn world_query(x: i32, y: i32, z: i32) -> bool {
    unsafe { STATE.as_ref().map_or(false, |s| crate::relief::blocks(&s.sim.world, x, y, z)) }
}

/// What a new state is made of.
pub struct Parts {
    pub window: libanyui_client::Window,
    pub canvas: libanyui_client::Canvas,
    pub size: [u32; 2],
    pub menu: Menu,
    pub settings: GameSettings,
    pub lessons: crate::lessons::Lessons,
    pub icons: crate::icons::Icons,
    pub renderer: Renderer,
    /// The land behind the start page.
    pub world: World,
    pub fps_log: bool,
    pub quiet: crate::quiet::Quiet,
    pub measure: crate::quiet::Measure,
}

impl GameState {
    /// The game at its start page.
    pub fn new(parts: Parts) -> Self {
        let Parts { window, canvas, size: [canvas_w, canvas_h], menu, settings, lessons, icons, renderer, world, fps_log, quiet, measure } = parts;
        Self {
            beacons: Default::default(),
            canvas,
            window,
            menu,
            app_mode: AppMode::MainMenu,
            settings,
            world_summaries: crate::save::load_world_summaries(),
            current_world_id: String::new(),
            current_world_name: String::new(),
            canvas_w,
            canvas_h,
            fb_w: canvas_w,
            fb_h: canvas_h,
            render_divisor: 1,
            shadows: false,
            sim: Sim::new(world),
            session: Session::Alone,
            absent: Vec::new(),
            search: None,
            day_seconds: 600,
            talk: Vec::new(),
            sheet: None,
            diary: None,
            deal: None,
            goals: crate::goals::Goals::default(),
            intro: None,
            campaign: None,
            goals_in: 0,
            called: None,
            advice: Default::default(),
            lessons,
            lift_hints: 0,
            chat: None,
            past: Default::default(),
            orders: false,
            held: Default::default(),
            rest: Default::default(),
            abed: None,
            night: Default::default(),
            feast: 0,
            wakes: Default::default(),
            wake_luck: crate::math::Random(7),
            almanac: 0,
            terminal: Default::default(),
            tome: None,
            reader: Default::default(),
            paper: Default::default(),
            caverns: Default::default(),
            chimes: Default::default(),
            treesnow: Default::default(),
            struck: 0.0,
            rattle: 0.0,
            hit_at: 0,
            shake: 0.0,
            eruptions: Vec::new(),
            icons,
            sound: Some(crate::audio::Sound::new()),
            demo: None,
            renderer,
            player: Player::new_uninit(),
            inventory: Inventory::new(),
            fps_log,
            quiet,
            measure,
            fps_frame_count: 0,
            fps_worst: 0,
            fps_begin: 0,
            home: None,
            page: 0,
            seek: Default::default(),
            grip: None,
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
            upscale_buffer: alloc::vec![0u32; (canvas_w * canvas_h) as usize],
            clock: crate::survival::Clock::default(),
            vitals: crate::survival::Vitals::new(false),
            backpack: false,
            inventory_key_down: false,
            fly_key_down: false,
            rescue_notice: 0,
            died_at: 0,
            mouse_captured: false,
            fullscreen: false,
            in_world: false,
            preview_height: 0.0,
            preview_ms: anyos_std::sys::uptime_ms(),
            mining_active: false,
            mining_target: None,
            mining_progress: 0.0,
            autosave_at_ms: anyos_std::sys::uptime_ms().wrapping_add(4000),
        }
    }
}

pub fn apply_settings(s: &mut GameState) {
    // Phones may need less than what was chosen.
    let set = crate::touch::spared(&s.settings);
    s.shadows = set.shadows_enabled;
    // Balanced CPU rendering preserves native HUD and pointer coordinates
    // while tracing one sample for each 2x2 group of display pixels.
    s.render_divisor =
        if !libgl_client::get_hw_backend() && set.graphics_quality_index() == 1 {
            2
        } else {
            set.render_divisor()
        };
    crate::game::size_picture(s);
    s.renderer.set_reflections(set.reflections);
    s.renderer.set_rays(set.rays);
    s.renderer.set_smoothing(set.smoothing, set.detail);
    s.renderer.set_splendour(set.effects_off);
    s.renderer.blur = set.depth.blur();
    s.renderer.leaves = crate::touch::leaves();
    s.player.look_speed = set.look_speed();
    if s.session.guest().is_none() {
        crate::clock::set_day_length(set.day_seconds());
    }
    s.renderer.set_view_quality(set.fog_distance(), crate::touch::sight(&set));
    s.renderer.set_shadow_quality(
        set.shadow_strength(),
        set.shadow_softness_scale(),
        set.shadow_map(),
    );
    libgl_client::gl_resize(s.fb_w, s.fb_h);
    libgl_client::viewport(0, 0, s.fb_w as i32, s.fb_h as i32);
}

pub fn load_runtime_world(s: &mut GameState, mut snapshot: WorldSnapshot) {
    let mut world = snapshot.world();
    let (spawn_x, spawn_z) = if snapshot.player.new_spawn { world.start } else { (snapshot.player.x as i32, snapshot.player.z as i32) };
    world.ensure_chunks_around(spawn_x, spawn_z, 2);

    s.sim = Sim::new(world);
    snapshot.wake(&mut s.sim);
    s.home = snapshot.home;
    crate::slumber::reset(s);
    s.absent = snapshot.guests;
    if let Some(old) = snapshot.helper {
        let helper = s.sim.life.add(crate::life::Species::Helper, old.pos);
        helper.master = crate::net::server::HOST;
        helper.order = old.order;
        helper.load = old.load;
    }
    s.sim.charts = [(crate::net::server::HOST, snapshot.charts)].into_iter().collect();
    s.goals = snapshot.goals;
    s.campaign = snapshot.story.map(crate::campaign::Campaign::new);
    show_land(s);

    s.inventory.restore_snapshot(
        snapshot.inventory_counts,
        snapshot.inventory_hotbar,
        snapshot.inventory_selected_slot,
    );

    let (x, y, z) = if snapshot.player.new_spawn {
        s.sim.world.spawn()
    } else {
        (snapshot.player.x, snapshot.player.y, snapshot.player.z)
    };
    begin(s, snapshot.player.vitals, [x, y, z]);
    s.reader.rested = Some(snapshot.player.rested);
    s.player.yaw = snapshot.player.yaw;
    s.player.pitch = snapshot.player.pitch;
    if let Some([sx, _, sz]) = s.sim.world.lines.home().filter(|_| snapshot.player.new_spawn) {
        // The train is the first thing a new player sees.
        s.player.yaw = crate::math::atan2(sx as f32 - x, z - sz as f32);
        s.player.pitch = 0.0;
    }
    s.player
        .set_flying(snapshot.player.flying && !s.vitals.survival);
    crate::clock::set_day(s.settings.day_seconds(), snapshot.player.hour);
    s.current_world_id = snapshot.summary.id;
    s.current_world_name = snapshot.summary.name;
    s.autosave_at_ms = anyos_std::sys::uptime_ms().wrapping_add(4000);
}

/// Meshes of all land that is there.
fn show_land(s: &mut GameState) {
    s.renderer.clear_chunks();
    let keys: Vec<(i32, i32)> = s.sim.world.chunks.keys().copied().collect();
    let (x, _, z) = s.player.position();
    let center = (crate::player::floor(x) >> 4, crate::player::floor(z) >> 4);
    for (cx, cz) in keys {
        let rooms = crate::mesh::within_reach(center, (cx, cz));
        let mesh = crate::mesh::viewed(&s.sim.world, cx, cz, rooms);
        s.renderer.upload_chunk(cx, cz, mesh);
        if let Some(chunk) = s.sim.world.chunks.get_mut(&(cx, cz)) {
            chunk.dirty = false;
        }
    }
}

/// Put the player into the world that is there.
fn begin(s: &mut GameState, vitals: crate::survival::Vitals, [x, y, z]: crate::math::V3) {
    s.vitals = vitals;
    s.clock = crate::survival::Clock::default();
    s.backpack = false;
    s.lab = None;
    s.orders = false;
    s.called = None;
    s.advice = Default::default();
    s.deal = None;
    s.sheet = None;
    s.diary = None;
    s.terminal = Default::default();
    s.tome = None;
    s.reader = Default::default();
    s.chat = None;
    s.talk.clear();
    s.struck = 0.0;
    s.rescue_notice = 0;
    s.died_at = anyos_std::sys::uptime_ms();
    s.mining_active = false;
    s.inventory_key_down = false;
    s.fly_key_down = false;
    crate::game::reset_mining(s);
    libphysics_client::physics_init(world_query);
    s.player = Player::new(x, y, z);
    s.player.look_speed = s.settings.look_speed();
    crate::game::sync_selected_block(&s.inventory, &mut s.player);
    s.in_world = true;
}

/// The server let us in, its world is already in `sim`.
pub fn enter_as_guest(s: &mut GameState, survival: bool, pos: crate::math::V3) {
    s.current_world_id.clear();
    s.current_world_name.clear();
    s.sim.world.ensure_chunks_around(pos[0] as i32, pos[2] as i32, 2);
    show_land(s);
    s.inventory = Inventory::new();
    s.goals = crate::goals::Goals::default();
    s.campaign = None;
    begin(s, crate::survival::Vitals::new(survival), pos);
    s.search = None;
    s.app_mode = AppMode::InGame;
    crate::menu::refresh_menu_state(s);
    s.canvas.focus();
}

/// Everything of the world and the player that is kept.
pub fn snapshot(s: &GameState) -> Option<WorldSnapshot> {
    // A new campaign is already on disk. A film has no game progress to save.
    if s.intro.is_some() || s.current_world_id.is_empty() || !s.in_world {
        return None;
    }
    let helper = s.sim.life.creatures.iter().find(|c| {
        c.species == crate::life::Species::Helper && c.master == crate::net::server::HOST
    });
    let mut all = WorldSnapshot {
        summary: WorldSummary {
            id: s.current_world_id.clone(),
            name: s.current_world_name.clone(),
            seed: s.sim.world.seed,
            land: s.sim.world.land,
        },
        lake: None,
        kept: Some(Vec::new()),
        trodden: Some(Vec::new()),
        cities: None,
        player: current_player_snapshot(s)?,
        inventory_counts: s.inventory.counts_snapshot(),
        inventory_hotbar: s.inventory.hotbar_snapshot(),
        inventory_selected_slot: s.inventory.selected_slot(),
        home: s.home,
        guests: match &s.session {
            Session::Host { server, .. } => crate::net::alone::everybody(server),
            _ => s.absent.clone(),
        },
        goals: s.goals,
        story: s.campaign.as_ref().map(|c| c.story.clone()),
        charts: s.sim.charts.get(&crate::net::server::HOST).cloned().unwrap_or_default(),
        rain: Default::default(),
        modifications: Default::default(),
        trains: Vec::new(),
        weather: None,
        favours: Default::default(),
        lore: Default::default(),
        markets: Default::default(),
        lifts: Default::default(),
        labs: Default::default(),
        fires: Default::default(),
        science: Default::default(),
        cores: Default::default(),
        boilers: Default::default(),
        rings: Default::default(),
        shoots: Vec::new(),
        animals: Vec::new(),
        helper: helper.map(|c| crate::save::HelperSnapshot { pos: c.pos, order: c.order, load: c.load }),
    };
    all.keep(&s.sim);
    Some(all)
}

pub fn current_player_snapshot(s: &GameState) -> Option<PlayerSnapshot> {
    if s.player.body_id == u32::MAX {
        return None;
    }
    let (x, mut y, z) = s.player.position();
    if s.player.seat.is_some() {
        // The craft is put down below, leave it some room.
        y += 1.0;
    }
    Some(PlayerSnapshot {
        new_spawn: false,
        hour: crate::clock::hour(anyos_std::sys::uptime_ms()),
        vitals: s.vitals,
        x,
        y,
        z,
        yaw: s.player.yaw,
        pitch: s.player.pitch,
        flying: s.player.is_flying(),
        rested: s.reader.rested == Some(true),
    })
}

pub fn save_if_needed(s: &GameState) {
    // Never two at the same file, and the newest last.
    crate::saver::settle();
    if let Session::Host { door, .. } = &s.session {
        door.flush();
    }
    if let Some(snapshot) = snapshot(s) {
        crate::save::save_world_snapshot(&snapshot);
    }
}

/// Save now and then while the game goes on. False if the last time has not
/// ended yet.
pub fn save_beside(s: &mut GameState) -> bool {
    if crate::saver::busy() {
        return false;
    }
    if crate::saver::outcome() == Some(false) {
        crate::session::say(s, "", anyos_std::i18n::t("The world could not be saved. Is the disk full?"));
    }
    if let Some(snapshot) = snapshot(s) {
        crate::saver::begin(snapshot);
    }
    true
}
