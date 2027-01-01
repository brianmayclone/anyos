//! Window or full screen, which screen and which mode it has. Versions for
//! other systems can choose, on anyOS the desktop decides.

#[cfg(feature = "native")]
pub use libanyui_client::display::{changes_modes, limit, points, screens, shape, wear, Mode, Shape};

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

    fn put_on(&self) {
        let screen = (!self.screen.is_empty()).then_some(self.screen.as_str());
        match wear(self.shape, screen, self.mode.filter(|_| self.shape == Shape::Full)) {
            Ok(now) if now != self.shape => anyos_std::println!("forger: the window is {:?} instead of {:?}", now, self.shape),
            Ok(_) => {}
            Err(why) => anyos_std::println!("forger: the window stays as it is: {}", why),
        }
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
    if s.settings.window.shape != Shape::Window && !screens().is_empty() {
        s.settings.window.put_on();
    }
}

/// The settings are others. Returns whether the player has to say that they
/// see something.
pub fn change(s: &GameState, old: &crate::settings::GameSettings) -> bool {
    if s.settings.most != old.most {
        limit(Some(s.settings.most).filter(|n| *n > 0));
    }
    let new = &s.settings.window;
    if *new == old.window {
        return false;
    }
    new.put_on();
    new.risks(&old.window)
}

/// Keys of the system turned full screen on or off.
pub fn turned(s: &mut GameState) {
    let now = shape();
    if screens().is_empty() || now == s.settings.window.shape {
        return;
    }
    // Not before somebody has said that it can be seen.
    if s.menu.doubts() {
        return;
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
