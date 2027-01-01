//! Window or full screen, which screen and which mode it has. Versions for
//! other systems can choose, on anyOS the desktop decides.

#[cfg(feature = "native")]
pub use libanyui_client::display::{changes_modes, limit, magnify, points, refresh_millihertz, screens, shape, wear, Mode, Shape};

#[cfg(not(feature = "native"))]
mod desktop {
    use alloc::string::String;
    use alloc::vec::Vec;

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Shape {
        Window,
        Borderless,
        Full,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct Mode {
        pub size: [u32; 2],
        pub hertz: u32,
    }

    #[derive(Clone)]
    pub struct Screen {
        pub key: String,
        pub name: String,
        pub size: [u32; 2],
        pub modes: Vec<Mode>,
    }

    /// Empty where the desktop decides alone.
    pub fn screens() -> Vec<Screen> {
        Vec::new()
    }
    pub fn changes_modes() -> bool {
        false
    }
    pub fn wear(_: Shape, _: Option<&str>, _: Option<Mode>) -> Result<Shape, String> {
        Ok(Shape::Window)
    }
    pub fn shape() -> Shape {
        Shape::Window
    }
    /// Points of the window on the screen.
    pub fn points() -> [u32; 2] {
        [0; 2]
    }
    pub fn limit(_: Option<u32>) {}
    pub fn refresh_millihertz() -> u32 {
        0
    }
    /// Points of the screen for one of the menus, 0 for what suits it.
    pub fn magnify(_: u32) {}
}
#[cfg(not(feature = "native"))]
pub use desktop::*;

use alloc::format;
use alloc::string::String;

use crate::state::GameState;

/// Points of the picture for a canvas of this size. Where it stays on the
/// graphics card it has those of the screen, and the canvas lies above.
pub fn picture(canvas: [u32; 2]) -> [u32; 2] {
    let real = points();
    let fine = libgl_client::picture_stays() && cfg!(not(target_family = "wasm")) && real[0] >= canvas[0] && real[1] >= canvas[1];
    if fine { real } else { canvas }
}

/// A browser and the desktop of anyOS know only a window or all of the screen.
/// Both answer later with an event.
pub const ONE_SWITCH: bool = cfg!(any(target_family = "wasm", not(feature = "native")));

pub fn is_full(_s: &GameState) -> bool {
    #[cfg(feature = "native")]
    return shape() == Shape::Full;
    #[cfg(not(feature = "native"))]
    return _s.fullscreen;
}

pub fn set_full(_s: &GameState, on: bool) {
    #[cfg(feature = "native")]
    if let Err(why) = wear(if on { Shape::Full } else { Shape::Window }, None, None) {
        anyos_std::println!("forger: the window stays as it is: {}", why);
    }
    #[cfg(not(feature = "native"))]
    if on {
        _s.window.enter_fullscreen_with_escape();
    } else {
        _s.window.exit_fullscreen();
    }
}

/// Seconds to say that a new mode of the screen can be seen.
pub const DOUBT: u32 = 15;
/// Pictures per second at most, 0 follows the screen.
pub const LIMITS: [u32; 4] = [0, 30, 60, 120];

/// What the player wants of the window. It stays as chosen if a screen is
/// gone for a while.
#[derive(Clone, PartialEq, Eq)]
pub struct Wish {
    pub shape: Shape,
    /// The first screen, if empty.
    pub screen: String,
    /// As the desktop has it, if none.
    pub mode: Option<Mode>,
}

impl Wish {
    pub const SHAPES: [(&'static str, Shape, &'static str); 3] = [("window", Shape::Window, "Window"), ("borderless", Shape::Borderless, "Borderless window"), ("full", Shape::Full, "Full screen")];

    pub fn named(key: &str) -> Shape {
        Self::SHAPES.iter().find(|s| s.0 == key).map_or(Shape::Window, |s| s.1)
    }

    pub fn key(&self) -> &'static str {
        Self::SHAPES.iter().find(|s| s.1 == self.shape).map_or("window", |s| s.0)
    }

    /// The screen gets a mode that it may not be able to show.
    fn risks(&self, old: &Self) -> bool {
        self.shape == Shape::Full && self.mode.is_some() && self != old
    }

    /// Whether the window is as it was wished. A screen that is gone is no
    /// failure, the wish stays for the next time.
    fn put_on(&self) -> Worn {
        let screen = (!self.screen.is_empty()).then_some(self.screen.as_str());
        match wear(self.shape, screen, self.mode.filter(|_| self.shape == Shape::Full)) {
            Ok(now) if now != self.shape => {
                anyos_std::println!("forger: the window is {:?} instead of {:?}", now, self.shape);
                Worn::Other
            }
            Ok(_) => Worn::Asked,
            Err(why) => {
                anyos_std::println!("forger: the window stays as it is: {}", why);
                Worn::Refused
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Worn {
    Asked,
    Other,
    Refused,
}

/// What came of other settings.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Done,
    /// Somebody has to say that they see something.
    Doubt,
    /// The screen does not take it, the old one is back.
    Refused,
}

/// Pictures per second that the player or the monitor allows, 0 if nobody knows.
pub fn most(s: &GameState) -> u32 {
    let monitor = refresh_millihertz() / 1000;
    match (s.settings.most, monitor) {
        (0, n) | (n, 0) => n,
        (a, b) => a.min(b),
    }
}

/// A mode as it is kept and shown, such as 2560x1440@60.
pub fn written(mode: Option<Mode>) -> String {
    mode.map_or_else(|| "monitor".into(), |m| format!("{}x{}@{}", m.size[0], m.size[1], m.hertz))
}

pub fn read(text: &str) -> Option<Mode> {
    let (size, hertz) = text.split_once('@')?;
    let (w, h) = size.split_once('x')?;
    Some(Mode { size: [w.parse().ok()?, h.parse().ok()?], hertz: hertz.parse().ok()? })
}

/// The window as it was the last time.
pub fn begin(s: &mut GameState) {
    limit(Some(s.settings.most).filter(|n| *n > 0));
    magnify(s.settings.menu_size);
    if s.settings.window.shape == Shape::Window {
        return;
    }
    if !screens().is_empty() {
        s.settings.window.put_on();
    } else if cfg!(not(feature = "native")) {
        set_full(s, true);
    }
}

/// The settings are others.
pub fn change(s: &mut GameState, old: &crate::settings::GameSettings) -> Outcome {
    if s.settings.menu_size != old.menu_size {
        magnify(s.settings.menu_size);
    }
    if s.settings.most != old.most {
        limit(Some(s.settings.most).filter(|n| *n > 0));
    }
    let new = &s.settings.window;
    if *new == old.window {
        return Outcome::Done;
    }
    if ONE_SWITCH {
        set_full(s, new.shape != Shape::Window);
        return Outcome::Done;
    }
    match new.put_on() {
        Worn::Asked if new.risks(&old.window) => Outcome::Doubt,
        Worn::Refused => {
            old.window.put_on();
            s.settings.window = old.window.clone();
            Outcome::Refused
        }
        _ => Outcome::Done,
    }
}

/// Keys of the system turned full screen on or off.
pub fn turned(s: &mut GameState) {
    let now = shape();
    if screens().is_empty() || now == s.settings.window.shape {
        return;
    }
    // Whoever reaches for the keys does not see the new mode.
    if s.menu.doubts() {
        return crate::menu::back(s);
    }
    // Without the mode or the screen that was chosen it is borderless, and the
    // choice stays for the next time.
    if now == Shape::Borderless && s.settings.window.shape == Shape::Full {
        return;
    }
    let old = s.settings.clone();
    s.settings.window.shape = now;
    s.settings.save(&old);
}
