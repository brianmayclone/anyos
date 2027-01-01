//! Power button, lid, special keys and rest after a while without input.
use super::volume_hud::Symbol;
use super::window::EVENT_KEY_DOWN;
use super::Desktop;
use anyos_std::{audio, power, power::event, process, sys};

/// Anything that takes longer than this is no normal start.
const START_MS: u32 = 60_000;
const SETTINGS: &str = "/Applications/Settings.app";

pub(crate) struct State {
    last_input: u32,
    /// When the kernel was told last that somebody is there
    told: Option<u32>,
    /// The same for rest of the whole computer, which programs can delay
    last_need: u32,
    last_check: u32,
    dark: bool,
    /// Since when there is neither a session nor a sign-in screen
    starting: Option<u32>,
    /// Level of the microphone before it was muted
    microphone: u8,
    /// When the key of the touchpad was last pressed
    touchpad_key: Option<u32>,
}
impl State {
    pub(crate) fn new() -> Self {
        Self { last_input: sys::uptime_ms(), told: None, last_need: sys::uptime_ms(), last_check: 0, dark: false, starting: Some(sys::uptime_ms()), microphone: 80, touchpad_key: None }
    }
}

/// Is it time, after this many minutes? Zero is never.
fn due(minutes: u8, idle_ms: u32) -> bool {
    minutes != 0 && idle_ms >= u32::from(minutes) * 60_000
}

impl Desktop {
    /// Somebody is there. True if this input only lights the display.
    pub(crate) fn note_input(&mut self) -> bool {
        self.note_use();
        self.power.last_input = sys::uptime_ms();
        if !self.power.dark {
            return false;
        }
        self.power.dark = false;
        power::display_rest(false);
        true
    }

    /// Input of this computer or of a remote viewer. Once a second is enough.
    pub(super) fn note_use(&mut self) {
        let now = sys::uptime_ms();
        if self.power.told.is_none_or(|told| now.wrapping_sub(told) >= 1000) {
            self.power.told = Some(now);
            process::publish_use();
        }
    }

    pub(super) fn power_note_unlock(&mut self) {
        self.power.last_input = sys::uptime_ms();
    }

    pub(crate) fn power_event(&mut self, kind: u32, value: u32) {
        match kind {
            // These open a window of the session.
            event::WIRELESS | event::BLUETOOTH | event::DISPLAY | event::SETTINGS if self.locked() => {}
            event::LOCK => self.lock_session(false),
            // While anyOS starts, there is nobody to ask and nothing to wake up to.
            event::POWER_BUTTON | event::SLEEP_BUTTON if self.starting() => {
                // A start that got stuck can still be ended in order.
                let since = self.power.starting.unwrap_or_else(sys::uptime_ms);
                if kind == event::POWER_BUTTON && sys::uptime_ms().wrapping_sub(since) >= START_MS {
                    self.shutdown_mode = 1;
                }
            }
            event::POWER_BUTTON => self.power_action(power::Policy::current().button),
            event::SLEEP_BUTTON => self.power_action(power::Action::Sleep),
            // With another display attached the computer stays in use.
            event::LID if value == 0 && self.compositor.outputs.len() < 2 => {
                self.power_action(power::Policy::current().lid)
            }
            event::BRIGHTNESS_UP | event::BRIGHTNESS_DOWN => {
                let Some(now) = power::brightness() else { return };
                let new = if kind == event::BRIGHTNESS_UP {
                    (now / 10 * 10 + 10).min(100)
                } else {
                    ((now + 9) / 10 * 10).saturating_sub(10).max(5)
                };
                power::set_brightness(new);
                self.show_level(Symbol::Sun, new as u8, false);
            }
            event::MIC_MUTE => {
                let Some((_, level)) = audio::input_gain(None) else { return };
                let new = if level > 0 {
                    self.power.microphone = level;
                    0
                } else {
                    self.power.microphone.max(10)
                };
                audio::input_gain(Some(new));
                self.show_level(Symbol::Microphone, new, new == 0);
            }
            event::TOUCHPAD => self.touchpad_key(),
            event::WIRELESS => {
                crate::app::disk::ask(SETTINGS, "--network");
            }
            event::BLUETOOTH => {
                crate::app::disk::ask(SETTINGS, "--bluetooth");
            }
            event::DISPLAY => {
                crate::app::disk::ask(SETTINGS, "--display");
            }
            event::SETTINGS => {
                crate::app::disk::ask(SETTINGS, "settings");
            }
            event::WOKE => {
                self.power.dark = false;
                self.power.last_input = sys::uptime_ms();
                // Buttons and keys released meanwhile did not get here.
                self.mouse_buttons = 0;
                self.mouse_down_capture = None;
                self.current_modifiers = 0;
                self.dragging = None;
                self.resizing = None;
                self.compositor.damage_all();
                // Normally locked before. This covers any other way to sleep.
                if power::Policy::current().lock {
                    self.lock_session(false);
                }
            }
            _ => {}
        }
    }

    /// Some notebooks report one press as a key and by the firmware as well.
    pub(crate) fn touchpad_key(&mut self) {
        const SAME_PRESS_MS: u32 = 250;
        let now = sys::uptime_ms();
        if self.power.touchpad_key.replace(now).is_some_and(|last| now.wrapping_sub(last) < SAME_PRESS_MS) {
            return;
        }
        let Some(on) = power::touchpad().and_then(|on| power::switch_touchpad(!on)) else { return };
        self.show_level(Symbol::Touchpad, if on { 100 } else { 0 }, !on);
    }

    /// Neither a session nor the sign-in screen or the installer is there yet.
    fn starting(&self) -> bool {
        !self.session && self.windows.is_empty()
    }

    fn rest(&mut self) {
        if self.visit {
            return;
        }
        if power::Policy::current().lock {
            self.lock_session(true);
        } else {
            power::sleep();
        }
    }

    pub(crate) fn power_action(&mut self, action: power::Action) {
        match action {
            // The system menu holds every choice. Without a menu bar there is
            // no way to ask.
            power::Action::Ask if self.menubar_effective_visible() => {
                self.menu_bar.close_dropdown_with_compositor(&mut self.compositor);
                self.menu_bar.open_system_menu(&mut self.compositor);
                self.draw_menubar();
                self.compositor.damage_all();
            }
            // Nobody can be asked. The next start goes on with the visit.
            power::Action::Ask if self.visit => self.shutdown_mode = 1,
            // The sign-in screen has a menu of its own.
            power::Action::Ask if !self.session => {
                if let Some(id) = self.focused_window {
                    self.push_event(id, [EVENT_KEY_DOWN, crate::keys::KEY_POWER, 0, 0, 0]);
                }
            }
            power::Action::Ask | power::Action::Sleep => self.rest(),
            power::Action::ShutDown => self.shutdown_mode = 1,
            power::Action::Nothing => {}
        }
    }

    pub(crate) fn show_level(&mut self, symbol: Symbol, level: u8, muted: bool) {
        let (width, menubar) = (self.screen_width, self.menubar_layer_id);
        self.volume_hud.show(&mut self.compositor, width, symbol, level, muted, menubar);
    }

    /// Once per second is enough.
    pub(crate) fn power_tick(&mut self) {
        let now = sys::uptime_ms();
        if now.wrapping_sub(self.power.last_check) < 1000 {
            return;
        }
        self.power.last_check = now;
        self.power.starting = self.starting().then(|| self.power.starting.unwrap_or(now));
        let sources = sys::power_sources();
        let battery = sources.is_some_and(|s| s.slots > 0 && s.plugged_in == Some(false));
        // Better shut down in order than lose power in a minute.
        if battery && sources.is_some_and(|s| matches!(s.present, Some(1..)) && s.percent.is_some_and(|p| p <= 2)) {
            self.shutdown_mode = 1;
            return;
        }
        let awake = sys::keep_awake();
        if awake.system {
            self.power.last_need = now;
        }
        if awake.display {
            if core::mem::take(&mut self.power.dark) {
                power::display_rest(false);
            }
            self.power.last_input = now;
        }
        // A film or music goes on without any input.
        if self.fullscreen_window.is_some() || audio::audio_is_playing() {
            self.power.last_input = now;
            return;
        }
        let idle = now.wrapping_sub(self.power.last_input);
        if idle < 60_000 {
            return;
        }
        let policy = power::Policy::current();
        let column = !battery as usize;
        // Somebody watches the showcase without touching anything.
        let watched = cfg!(feature = "desktop-proof");
        if !watched && !self.power.dark && due(policy.display_off[column], idle) {
            self.power.dark = power::display_rest(true);
        }
        // Only computers with a battery rest by themselves. Others may serve
        // somebody over the network.
        if sources.is_some_and(|s| s.slots > 0) && due(policy.sleep[column], idle.min(now.wrapping_sub(self.power.last_need))) {
            self.power.last_input = now;
            self.rest();
        }
    }
}
