//! What the player can choose, and how it is kept in the registry of the
//! system. A new setting raises the number in the manifest. What a choice means
//! for picture or sound is decided where it is used.

use alloc::string::String;
use crate::display::{Wish, LIMITS};
use crate::render::size::{Detail, Part};
use libconf_schema::{default_bool, default_int, default_string, manifest, RegistryScope, ServiceSchema};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum GraphicsQuality {
    Fast,
    Balanced,
    Fancy,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ShadowQuality {
    Soft,
    Balanced,
    Crisp,
}

/// How edges get smooth.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Smoothing {
    /// What suits the graphics card.
    Auto,
    Off,
    /// FXAA: along the edges of the finished picture.
    Fast,
    /// SMAA: knows the shapes of edges.
    Shapes,
    /// TAA: from several pictures in a row.
    Pictures,
    /// MSAA: several samples for each point.
    Samples2,
    Samples4,
    Samples8,
    /// FSR: TAA of a smaller picture that is made larger.
    Small,
    Smaller,
    /// DLSS: the same by the graphics card. The first in full size, the
    /// others draw smaller pictures and make them large.
    Card,
    CardFine,
    CardFast,
}

impl Smoothing {
    pub const ALL: [Self; 13] = [Self::Auto, Self::Off, Self::Fast, Self::Shapes, Self::Pictures, Self::Samples2, Self::Samples4, Self::Samples8, Self::Small, Self::Smaller, Self::Card, Self::CardFine, Self::CardFast];
    const KEYS: [&'static str; 13] = ["auto", "off", "fast", "smaa", "pictures", "msaa2", "msaa4", "msaa8", "fsr", "fsr-fast", "dlaa", "dlss", "dlss-fast"];

    pub fn named(key: &str) -> Option<Self> {
        Self::KEYS.iter().position(|k| *k == key).map(|i| Self::ALL[i])
    }

    /// Its name for the player, to be translated.
    pub fn name(self) -> &'static str {
        ["Auto", "Off", "FXAA", "SMAA", "TAA", "MSAA 2x", "MSAA 4x", "MSAA 8x", "FSR Quality", "FSR Performance", "DLAA", "DLSS Quality", "DLSS Performance"][self as usize]
    }

    /// What the player gets from it, to be translated.
    pub fn effect(self) -> &'static str {
        match self {
            Self::Auto => "Chosen for your graphics card",
            Self::Off => "Sharp, with jagged edges",
            Self::Fast => "Very fast, a little soft",
            Self::Shapes => "Fast and sharp, fine edges may shimmer",
            Self::Pictures => "Calm picture, also far away and in motion",
            Self::Samples2 | Self::Samples4 | Self::Samples8 => "Sharp and clean edges, needs more power",
            Self::Small => "More pictures per second, almost as sharp",
            Self::Smaller => "Many more pictures per second, softer",
            Self::Card => "Best picture on NVIDIA RTX",
            Self::CardFine => "Very good picture and more speed on NVIDIA RTX",
            Self::CardFast => "Most speed on NVIDIA RTX",
        }
    }

    /// Whether it mixes several pictures and so needs to know where each
    /// point was before.
    pub fn mixes(self) -> bool {
        self.gathers() || self.quality().is_some()
    }

    /// The same, if the game does it itself.
    pub fn gathers(self) -> bool {
        matches!(self, Self::Pictures | Self::Small | Self::Smaller)
    }

    /// The same way for a part of the points. Only FSR and DLSS draw less than
    /// the window has. What the player `asked` for counts, else it is a limit.
    pub fn at(self, part: Part, asked: bool) -> (Self, Part) {
        let small = part.0 * 5 < part.1 * 3;
        let full = part.0 == part.1;
        match self {
            // DLSS knows only some sizes, FSR takes any.
            Self::Card | Self::CardFine | Self::CardFast if part.0 * 2 < part.1 || asked && !full && part != (2, 3) && part != (1, 2) => (if small { Self::Smaller } else { Self::Small }, part),
            Self::Card | Self::CardFine | Self::CardFast => match (self, full) {
                _ if small => (Self::CardFast, (1, 2)),
                (_, true) if asked => (Self::Card, part),
                (Self::CardFast, _) if !asked => (self, (1, 2)),
                (Self::Card, true) => (self, part),
                _ => (Self::CardFine, (2, 3)),
            },
            Self::Small | Self::Smaller if full && asked => (Self::Pictures, part),
            Self::Small | Self::Smaller if !asked => {
                let own = if self == Self::Small { (2, 3) } else { (1, 2) };
                (self, if own.0 * part.1 < part.0 * own.1 { own } else { part })
            }
            _ if full => (self, part),
            _ => (if small { Self::Smaller } else { Self::Small }, part),
        }
    }

    /// How many steps finer the pictures of materials are taken. Where several
    /// pictures are mixed each may be too sharp, smaller ones need it more.
    pub fn finer(self) -> f32 {
        match self {
            Self::Pictures | Self::Card => -0.5,
            Self::Small | Self::CardFine => -1.1,
            Self::Smaller | Self::CardFast => -1.5,
            _ => 0.0,
        }
    }

    /// Samples for each point.
    pub fn samples(self) -> u32 {
        match self {
            Self::Samples2 => 2,
            Self::Samples4 => 4,
            Self::Samples8 => 8,
            _ => 1,
        }
    }

    /// How much smaller the picture is drawn, 0 for not at all. `None` if
    /// the graphics card does not make it larger.
    pub fn quality(self) -> Option<u8> {
        (self as u8).checked_sub(Self::Card as u8)
    }
}

/// How soft things look that are out of focus.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum DepthBlur {
    Off,
    Light,
    Strong,
}

impl DepthBlur {
    pub const ALL: [Self; 3] = [Self::Off, Self::Light, Self::Strong];
    const KEYS: [&'static str; 3] = ["off", "light", "strong"];

    /// In parts of the height of the picture.
    pub fn blur(self) -> f32 {
        [0.0, 0.0045, 0.0085][self as usize]
    }
}

/// How far the land is drawn block by block.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Sight {
    /// As far as the frame rate allows, up to a limit.
    Auto,
    Far,
    Wide,
    Extreme,
}

impl Sight {
    pub const ALL: [Self; 4] = [Self::Auto, Self::Far, Self::Wide, Self::Extreme];
    const KEYS: [&'static str; 4] = ["auto", "far", "wide", "extreme"];

    /// Blocks, if somebody has decided.
    pub fn blocks(self) -> Option<f32> {
        [None, Some(200.0), Some(320.0), Some(500.0)][self as usize]
    }
}

#[derive(Clone)]
pub struct GameSettings {
    pub graphics_quality: GraphicsQuality,
    pub shadows_enabled: bool,
    pub shadow_quality: ShadowQuality,
    pub reflections: bool,
    /// Light that follows rays, where the card can.
    pub rays: bool,
    pub smoothing: Smoothing,
    /// How many of the points of the window the land gets.
    pub detail: Detail,
    pub depth: DepthBlur,
    pub sight: Sight,
    /// A bit for each effect of a strong card that is switched off.
    pub effects_off: u32,
    pub day_length: DayLength,
    /// Speed of the view, 50 is the middle.
    pub mouse_speed: u32,
    /// Volume of the game, 0 to 100.
    pub volume: u32,
    /// Landscape music and its volume, 0 to 100.
    pub music: bool,
    pub music_volume: u32,
    /// Spoken lines and their volume, 0 to 100.
    pub speech: bool,
    pub speech_volume: u32,
    pub show_fps: bool,
    /// Window or full screen, and pictures per second at most, 0 for as many
    /// as the screen shows.
    pub window: Wish,
    pub most: u32,
    /// Points of the screen for one of the menus, 0 for what suits the window.
    pub menu_size: u32,
    /// Leave out details where a phone gets too slow, only with fingers.
    pub sparing: bool,
    /// Pictures per second at most, only with fingers.
    pub pace: u32,
    /// Seasons, clouds, rain and snow. Without them it is always summer.
    pub weather: bool,
    /// Show the next task.
    pub tasks: bool,
    /// People of the story help whoever gets stuck.
    pub hints: bool,
    /// Load newer versions by itself, where the game can.
    pub updates: bool,
    /// Steps of the introduction that are over, one bit each.
    pub lessons: u8,
    /// Width and height of the bag, zero where it fits by itself.
    pub bag: [i32; 2],
    /// Name in games with others, empty for the name of the user.
    pub player_name: String,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum DayLength {
    Short,
    Normal,
    Long,
}

const FORGER_SETTINGS_DEFAULTS: &[libconf_schema::DefaultEntry<'static>] = &[
    default_string("config/graphics_quality", "balanced"),
    // "auto" follows the graphics card until the player decides.
    default_string("config/shadows", "auto"),
    default_string("config/shadow_quality", "balanced"),
    default_string("config/reflections", "auto"),
    default_bool("config/rays", false),
    default_string("config/smoothing", "auto"),
    default_string("config/world_detail", "auto"),
    default_string("config/depth_blur", "light"),
    default_string("config/sight", "auto"),
    default_int("config/effects_off", 0),
    default_string("config/day_length", "normal"),
    default_int("config/mouse_speed", 50),
    default_int("config/volume", 70),
    default_bool("config/music", true),
    default_int("config/music_volume", 45),
    default_bool("config/speech", true),
    default_int("config/speech_volume", 90),
    default_bool("config/show_fps", false),
    default_bool("config/sparing", true),
    default_int("config/pace", 30),
    default_string("config/window", "window"),
    default_string("config/screen", ""),
    default_string("config/resolution", "monitor"),
    default_int("config/most_pictures", 60),
    default_int("config/menu_size", 0),
    default_bool("config/weather", true),
    default_bool("config/tasks", true),
    default_bool("config/hints", true),
    default_bool("config/updates", true),
    default_int("config/lessons", 0),
    default_int("config/bag_width", 0),
    default_int("config/bag_height", 0),
    default_string("config/player_name", ""),
];
const BAG: [&str; 2] = ["config/bag_width", "config/bag_height"];
const FORGER_SETTINGS_MIGRATIONS: &[libconf_schema::MigrationStep<'static>] = &[];
const FORGER_SETTINGS_MANIFEST: libconf_schema::RegistryManifest<'static> = manifest(
    "apps/forger",
    RegistryScope::User,
    14,
    &["config"],
    FORGER_SETTINGS_DEFAULTS,
    FORGER_SETTINGS_MIGRATIONS,
);

fn schema() -> ServiceSchema<'static> {
    ServiceSchema::new("forger", &FORGER_SETTINGS_MANIFEST)
}

/// A name for somebody who has not chosen one yet. It is kept, so that the
/// next server knows them by the same.
fn first_name() -> String {
    let been = crate::net::keys::read(crate::net::keys::PLAYER).is_some();
    let mut buf = [0u8; 64];
    let len = anyos_std::env::get("USER", &mut buf) as usize;
    let login = buf.get(..len).and_then(|b| core::str::from_utf8(b).ok()).unwrap_or("");
    let mut dice = [0; 4];
    anyos_std::sys::random(&mut dice);
    let name = crate::net::naming::first(been, login, anyos_std::i18n::t("Player"), u32::from_le_bytes(dice));
    let _ = schema().write_string("config/player_name", &name);
    name
}

impl GameSettings {
    /// `gpu` decides what stays on where the player has not chosen.
    pub fn load(gpu: bool) -> Self {
        let _ = schema().register();
        let text = |path| schema().read_string(path).unwrap_or_default();
        let choice = |path| match text(path).as_str() {
            "on" => true,
            "off" => false,
            _ => gpu,
        };
        Self {
            graphics_quality: match text("config/graphics_quality").as_str() {
                "fast" => GraphicsQuality::Fast,
                "fancy" => GraphicsQuality::Fancy,
                _ => GraphicsQuality::Balanced,
            },
            shadows_enabled: choice("config/shadows"),
            shadow_quality: match text("config/shadow_quality").as_str() {
                "soft" => ShadowQuality::Soft,
                "crisp" => ShadowQuality::Crisp,
                _ => ShadowQuality::Balanced,
            },
            reflections: choice("config/reflections"),
            smoothing: Smoothing::named(&text("config/smoothing")).unwrap_or(Smoothing::Auto),
            detail: Detail::named(&text("config/world_detail")).unwrap_or(Detail::Auto),
            depth: {
                let key = text("config/depth_blur");
                DepthBlur::KEYS.iter().position(|k| *k == key.as_str()).map_or(DepthBlur::Light, |i| DepthBlur::ALL[i])
            },
            sight: {
                let key = text("config/sight");
                Sight::KEYS.iter().position(|k| *k == key.as_str()).map_or(Sight::Auto, |i| Sight::ALL[i])
            },
            effects_off: schema().read_i64("config/effects_off").unwrap_or(0) as u32,
            rays: schema().read_bool("config/rays").unwrap_or(false),
            day_length: match text("config/day_length").as_str() {
                "short" => DayLength::Short,
                "long" => DayLength::Long,
                _ => DayLength::Normal,
            },
            mouse_speed: schema().read_i64("config/mouse_speed").unwrap_or(50).clamp(0, 100) as u32,
            volume: schema().read_i64("config/volume").unwrap_or(70).clamp(0, 100) as u32,
            music: schema().read_bool("config/music").unwrap_or(true),
            music_volume: schema().read_i64("config/music_volume").unwrap_or(45).clamp(0, 100) as u32,
            speech: schema().read_bool("config/speech").unwrap_or(true),
            speech_volume: schema().read_i64("config/speech_volume").unwrap_or(90).clamp(0, 100) as u32,
            show_fps: schema().read_bool("config/show_fps").unwrap_or(false),
            sparing: schema().read_bool("config/sparing").unwrap_or(true),
            window: Wish { shape: Wish::named(&text("config/window")), screen: text("config/screen"), mode: crate::display::read(&text("config/resolution")) },
            menu_size: schema().read_i64("config/menu_size").map_or(0, |n| n.clamp(0, 4) as u32),
            most: schema().read_i64("config/most_pictures").and_then(|n| LIMITS.into_iter().find(|l| *l as i64 == n)).unwrap_or(60),
            pace: schema().read_i64("config/pace").unwrap_or(30).clamp(30, 60) as u32,
            tasks: schema().read_bool("config/tasks").unwrap_or(true),
            hints: schema().read_bool("config/hints").unwrap_or(true),
            updates: schema().read_bool("config/updates").unwrap_or(true),
            lessons: schema().read_i64("config/lessons").unwrap_or(0) as u8,
            bag: BAG.map(|path| schema().read_i64(path).unwrap_or(0).clamp(0, 16384) as i32),
            weather: schema().read_bool("config/weather").unwrap_or(true),
            player_name: Some(text("config/player_name")).filter(|n| !n.is_empty()).unwrap_or_else(first_name),
        }
    }

    /// Keep what differs from `old`, so untouched choices stay automatic.
    pub fn save(&self, old: &Self) {
        let switch = |on| if on { "on" } else { "off" };
        let _ = schema().register();
        if self.graphics_quality != old.graphics_quality {
            let _ = schema().write_string("config/graphics_quality", self.graphics_quality_key());
        }
        if self.shadows_enabled != old.shadows_enabled {
            let _ = schema().write_string("config/shadows", switch(self.shadows_enabled));
        }
        if self.shadow_quality != old.shadow_quality {
            let _ = schema().write_string("config/shadow_quality", self.shadow_quality_key());
        }
        if self.reflections != old.reflections {
            let _ = schema().write_string("config/reflections", switch(self.reflections));
        }
        if self.smoothing != old.smoothing {
            let _ = schema().write_string("config/smoothing", Smoothing::KEYS[self.smoothing as usize]);
        }
        if self.detail != old.detail {
            let _ = schema().write_string("config/world_detail", Detail::KEYS[self.detail as usize]);
        }
        if self.depth != old.depth {
            let _ = schema().write_string("config/depth_blur", DepthBlur::KEYS[self.depth as usize]);
        }
        if self.sight != old.sight {
            let _ = schema().write_string("config/sight", Sight::KEYS[self.sight as usize]);
        }
        if self.effects_off != old.effects_off {
            let _ = schema().write_i64("config/effects_off", self.effects_off as i64);
        }
        if self.rays != old.rays {
            let _ = schema().write_bool("config/rays", self.rays);
        }
        if self.day_length != old.day_length {
            let key = ["short", "normal", "long"][self.day_length as usize];
            let _ = schema().write_string("config/day_length", key);
        }
        if self.mouse_speed != old.mouse_speed {
            let _ = schema().write_i64("config/mouse_speed", self.mouse_speed as i64);
        }
        if self.player_name != old.player_name {
            let _ = schema().write_string("config/player_name", &self.player_name);
        }
        if self.weather != old.weather {
            let _ = schema().write_bool("config/weather", self.weather);
        }
        if self.tasks != old.tasks {
            let _ = schema().write_bool("config/tasks", self.tasks);
        }
        if self.hints != old.hints {
            let _ = schema().write_bool("config/hints", self.hints);
        }
        if self.updates != old.updates {
            let _ = schema().write_bool("config/updates", self.updates);
        }
        if self.volume != old.volume {
            let _ = schema().write_i64("config/volume", self.volume as i64);
        }
        if self.music != old.music {
            let _ = schema().write_bool("config/music", self.music);
        }
        if self.music_volume != old.music_volume {
            let _ = schema().write_i64("config/music_volume", self.music_volume as i64);
        }
        if self.speech != old.speech {
            let _ = schema().write_bool("config/speech", self.speech);
        }
        if self.speech_volume != old.speech_volume {
            let _ = schema().write_i64("config/speech_volume", self.speech_volume as i64);
        }
        if self.sparing != old.sparing {
            let _ = schema().write_bool("config/sparing", self.sparing);
        }
        if self.window.shape != old.window.shape {
            let _ = schema().write_string("config/window", self.window.key());
        }
        if self.window.screen != old.window.screen {
            let _ = schema().write_string("config/screen", &self.window.screen);
        }
        if self.window.mode != old.window.mode {
            let _ = schema().write_string("config/resolution", &crate::display::written(self.window.mode));
        }
        if self.menu_size != old.menu_size {
            let _ = schema().write_i64("config/menu_size", self.menu_size as i64);
        }
        if self.most != old.most {
            let _ = schema().write_i64("config/most_pictures", self.most as i64);
        }
        if self.pace != old.pace {
            let _ = schema().write_i64("config/pace", self.pace as i64);
        }
        if self.show_fps != old.show_fps {
            let _ = schema().write_bool("config/show_fps", self.show_fps);
        }
    }

    /// Remember how far the introduction is.
    pub fn keep_lessons(&mut self, done: u8) {
        self.lessons = done;
        let _ = schema().write_i64("config/lessons", done as i64);
    }

    /// Remember the size of the bag.
    pub fn keep_bag(&self) {
        for (path, size) in BAG.into_iter().zip(self.bag) {
            let _ = schema().write_i64(path, size as i64);
        }
    }

    /// Name others see.
    pub fn name(&self) -> String {
        if self.player_name.is_empty() {
            return String::from(anyos_std::i18n::t("Player"));
        }
        self.player_name.clone()
    }

    pub fn day_seconds(&self) -> u32 {
        match self.day_length {
            DayLength::Short => 300,
            DayLength::Normal => 600,
            DayLength::Long => 1800,
        }
    }

    /// Factor on the ordinary speed of the view, 0.25 to 4.
    pub fn look_speed(&self) -> f32 {
        let x = self.mouse_speed as f32 / 50.0;
        if x < 1.0 { 0.25 + 0.75 * x } else { 1.0 + 3.0 * (x - 1.0) }
    }

    pub fn graphics_quality_index(&self) -> u32 {
        match self.graphics_quality {
            GraphicsQuality::Fast => 0,
            GraphicsQuality::Balanced => 1,
            GraphicsQuality::Fancy => 2,
        }
    }

    pub fn shadow_quality_index(&self) -> u32 {
        match self.shadow_quality {
            ShadowQuality::Soft => 0,
            ShadowQuality::Balanced => 1,
            ShadowQuality::Crisp => 2,
        }
    }

    pub fn render_divisor(&self) -> u32 {
        match self.graphics_quality {
            GraphicsQuality::Fast => 2,
            GraphicsQuality::Balanced => 1,
            GraphicsQuality::Fancy => 1,
        }
    }

    pub fn fog_distance(&self) -> f32 {
        match self.graphics_quality {
            GraphicsQuality::Fast => 26.0,
            GraphicsQuality::Balanced => 38.0,
            GraphicsQuality::Fancy => 54.0,
        }
    }

    pub fn shadow_strength(&self) -> f32 {
        match self.shadow_quality {
            ShadowQuality::Soft => 0.58,
            ShadowQuality::Balanced => 0.72,
            ShadowQuality::Crisp => 0.86,
        }
    }

    pub fn shadow_softness_scale(&self) -> f32 {
        match self.shadow_quality {
            ShadowQuality::Soft => 2.25,
            ShadowQuality::Balanced => 1.5,
            ShadowQuality::Crisp => 0.95,
        }
    }

    /// Pixels of the shadow map, where a card draws it.
    pub fn shadow_map(&self) -> u32 {
        match self.shadow_quality {
            ShadowQuality::Soft => 1024,
            ShadowQuality::Balanced => 2048,
            ShadowQuality::Crisp => 4096,
        }
    }

    pub fn set_graphics_quality_from_index(&mut self, index: u32) {
        self.graphics_quality = match index {
            0 => GraphicsQuality::Fast,
            2 => GraphicsQuality::Fancy,
            _ => GraphicsQuality::Balanced,
        };
    }

    pub fn set_shadow_quality_from_index(&mut self, index: u32) {
        self.shadow_quality = match index {
            0 => ShadowQuality::Soft,
            2 => ShadowQuality::Crisp,
            _ => ShadowQuality::Balanced,
        };
    }

    fn graphics_quality_key(&self) -> &'static str {
        match self.graphics_quality {
            GraphicsQuality::Fast => "fast",
            GraphicsQuality::Balanced => "balanced",
            GraphicsQuality::Fancy => "fancy",
        }
    }

    fn shadow_quality_key(&self) -> &'static str {
        match self.shadow_quality {
            ShadowQuality::Soft => "soft",
            ShadowQuality::Balanced => "balanced",
            ShadowQuality::Crisp => "crisp",
        }
    }
}
