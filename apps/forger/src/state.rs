use alloc::string::String;
use alloc::vec::Vec;

use crate::inventory::Inventory;
use crate::menu::MenuUi;
use crate::player::Player;
use crate::render::Renderer;
use crate::save::{PlayerSnapshot, WorldSnapshot, WorldSummary};
use crate::settings::GameSettings;
use crate::world::World;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum AppMode {
    MainMenu,
    WorldSelect,
    Settings,
    InGame,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct MiningTarget {
    pub x: i32,
    pub y: i32,
    pub z: i32,
    pub block_id: u8,
}

pub struct GameState {
    pub canvas: libanyui_client::Canvas,
    pub window: libanyui_client::Window,
    pub mode_label: libanyui_client::Label,
    pub shadow_label: libanyui_client::Label,
    pub rt_label: libanyui_client::Label,
    pub rt_toggle: libanyui_client::Toggle,
    pub mode_toggle: libanyui_client::Toggle,
    pub shadow_toggle: libanyui_client::Toggle,
    pub menu_ui: MenuUi,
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
    pub world: World,
    pub renderer: Renderer,
    pub player: Player,
    pub inventory: Inventory,
    pub fps_log: bool,
    pub fps_frame_count: u32,
    pub fps_last_ms: u32,
    pub fps_display: u32,
    pub fps_label: libanyui_client::Label,
    pub sun_debug_label: libanyui_client::Label,
    pub upscale_buffer: Vec<u32>,
    pub clock: crate::survival::Clock,
    pub vitals: crate::survival::Vitals,
    pub backpack: bool,
    pub inventory_key_down: bool,
    pub fly_key_down: bool,
    pub rescue_notice: u32,
    pub mouse_captured: bool,
    pub fullscreen: bool,
    pub shadows_enabled: bool,
    pub mining_active: bool,
    pub mining_target: Option<MiningTarget>,
    pub mining_progress: f32,
    pub autosave_at_ms: u32,
}

pub static mut STATE: Option<GameState> = None;

pub extern "C" fn world_query(x: i32, y: i32, z: i32) -> bool {
    unsafe { STATE.as_ref().map_or(false, |s| s.world.is_solid(x, y, z)) }
}

pub fn apply_settings(s: &mut GameState) {
    // Balanced CPU rendering preserves native HUD and pointer coordinates
    // while tracing one sample for each 2x2 group of display pixels.
    s.render_divisor =
        if !libgl_client::get_hw_backend() && s.settings.graphics_quality_index() == 1 {
            2
        } else {
            s.settings.render_divisor()
        };
    s.fb_w = (s.canvas_w / s.render_divisor).max(1);
    s.fb_h = (s.canvas_h / s.render_divisor).max(1);
    s.shadows_enabled = s.settings.shadows_enabled;
    s.shadow_toggle
        .set_state(if s.settings.shadows_enabled { 1 } else { 0 });
    s.renderer.set_view_quality(s.settings.fog_distance());
    s.renderer.set_shadow_quality(
        s.settings.shadow_strength(),
        s.settings.shadow_softness_scale(),
    );
    libgl_client::gl_resize(s.fb_w, s.fb_h);
    libgl_client::viewport(0, 0, s.fb_w as i32, s.fb_h as i32);
}

pub fn load_runtime_world(s: &mut GameState, snapshot: WorldSnapshot) {
    let mut world = World::new(snapshot.summary.seed);
    world.modifications = snapshot.modifications;
    let spawn_x = snapshot.player.x as i32;
    let spawn_z = snapshot.player.z as i32;
    world.ensure_chunks_around(spawn_x, spawn_z, 2);

    s.world = world;
    s.renderer.clear_chunks();
    let keys: Vec<(i32, i32)> = s.world.chunks.keys().copied().collect();
    for (cx, cz) in keys {
        let mesh = crate::mesh::build_chunk_mesh(&s.world, cx, cz);
        s.renderer.upload_chunk(cx, cz, &mesh);
        if let Some(chunk) = s.world.chunks.get_mut(&(cx, cz)) {
            chunk.dirty = false;
        }
    }

    s.inventory.restore_snapshot(
        snapshot.inventory_counts,
        snapshot.inventory_hotbar,
        snapshot.inventory_selected_slot,
    );

    let (x, y, z) = if snapshot.player.new_spawn {
        s.world.spawn()
    } else {
        (snapshot.player.x, snapshot.player.y, snapshot.player.z)
    };
    s.vitals = snapshot.player.vitals;
    s.clock = crate::survival::Clock::default();
    s.backpack = false;
    s.rescue_notice = 0;
    s.mining_active = false;
    s.inventory_key_down = false;
    s.fly_key_down = false;
    crate::game::reset_mining(s);
    libphysics_client::physics_init(world_query);
    s.player = Player::new(x, y, z);
    s.player.yaw = snapshot.player.yaw;
    s.player.pitch = snapshot.player.pitch;
    s.player
        .set_flying(snapshot.player.flying && !s.vitals.survival);
    s.mode_toggle.set_enabled(!s.vitals.survival);
    s.mode_toggle
        .set_state(if s.player.is_flying() { 1 } else { 0 });
    crate::game::sync_selected_block(&s.inventory, &mut s.player);

    s.current_world_id = snapshot.summary.id;
    s.current_world_name = snapshot.summary.name;
    s.autosave_at_ms = anyos_std::sys::uptime_ms().wrapping_add(4000);
}

pub fn current_player_snapshot(s: &GameState) -> Option<PlayerSnapshot> {
    if s.player.body_id == u32::MAX {
        return None;
    }
    let (x, y, z) = s.player.position();
    Some(PlayerSnapshot {
        new_spawn: false,
        vitals: s.vitals,
        x,
        y,
        z,
        yaw: s.player.yaw,
        pitch: s.player.pitch,
        flying: s.player.is_flying(),
    })
}
