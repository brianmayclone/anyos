// SPDX-License-Identifier: MIT
//! An accent key prints nothing at first and changes the next letter: ´ and
//! then a give á. Only the Spanish layout has such keys so far.
use super::keyboard::{Key, KeyEvent};
use super::layout::{get_layout, LayoutId};
use crate::sync::spinlock::Spinlock;

struct State {
    /// The press of the accent key that waits for a letter
    waiting: Option<(KeyEvent, char)>,
    /// What held keys were reported as. Their release must tell the same, and
    /// who types fast presses the letter before the accent key is up.
    held: [Option<(u8, KeyEvent)>; 4],
}

impl State {
    fn take(&mut self, scancode: u8) -> Option<KeyEvent> {
        let slot = self.held.iter_mut().find(|h| h.is_some_and(|(code, _)| code == scancode))?;
        slot.take().map(|(_, seen)| seen)
    }

    fn hold(&mut self, scancode: u8, seen: KeyEvent) {
        let free = self.held.iter().position(|h| h.is_none()).unwrap_or(0);
        self.held[free] = Some((scancode, seen));
    }
}

static STATE: Spinlock<State> = Spinlock::new(State { waiting: None, held: [None; 4] });

/// A click, the Windows key, a new layout or the lock screen ends a waiting accent.
pub fn forget() {
    STATE.lock().waiting = None;
}

/// Takes a new press of a key that is no modifier. Changes what is reported,
/// and returns the accent to deliver before it if the two do not go together.
pub(super) fn press(event: &mut KeyEvent) -> Option<KeyEvent> {
    let mut state = STATE.lock();
    let before = state.waiting.take();
    state.take(event.scancode);
    let mods = event.modifiers;
    if !mods.altgr && (mods.ctrl || mods.alt) || get_layout() != LayoutId::EsEs {
        return None;
    }
    let scancode = event.scancode;
    let typed = match event.key {
        Key::Char(c) => c,
        Key::Space => ' ',
        // Takes back the accent and nothing else. Programs know Backspace by
        // its code, so tell the accent key once more.
        Key::Backspace => {
            if let Some((mut key, _)) = before {
                key.key = Key::Unknown;
                *event = key;
                state.hold(scancode, key);
            }
            return None;
        }
        _ => return None,
    };
    if let Some((mut key, accent)) = before {
        key.key = Key::Char(accent);
        match libkeymap::compose(accent, typed) {
            // Programs know the space bar by its code, so tell the accent key.
            Some(_) if typed == ' ' => *event = key,
            Some(letter) => event.key = Key::Char(letter),
            None => return Some(key),
        }
    } else if libkeymap::is_accent(typed) {
        state.waiting = Some((*event, typed));
        event.key = Key::Unknown;
    } else {
        return None;
    }
    state.hold(scancode, *event);
    None
}

/// Makes the release of a key tell the same as its press.
pub(super) fn release(event: &mut KeyEvent) {
    if let Some(seen) = STATE.lock().take(event.scancode) {
        *event = KeyEvent { pressed: false, modifiers: event.modifiers, ..seen };
    }
}

#[cfg(feature = "kunit")]
pub(crate) fn test_accents(ctx: &mut crate::kunit::TestContext) {
    use super::keyboard::Modifiers;
    use super::layout::set_layout;
    let event = |key| KeyEvent { scancode: 0x28, key, pressed: true, modifiers: Modifiers::default() };
    // What arrives for these keys, with '-' for a key without a character
    let text = |keys: &[Key]| {
        let mut out = alloc::string::String::new();
        for &key in keys {
            let mut now = event(key);
            let before = press(&mut now);
            for e in before.iter().chain(core::iter::once(&now)) {
                out.push(match e.key {
                    Key::Char(c) => c,
                    Key::Space => ' ',
                    _ => '-',
                });
            }
        }
        out
    };
    use Key::{Backspace, Char, Enter, Space};
    let layout = get_layout();
    set_layout(LayoutId::EsEs);
    forget();
    let key = |scancode, key| KeyEvent { scancode, ..event(key) };
    let up = |mut e: KeyEvent| {
        e.pressed = false;
        release(&mut e);
        e
    };
    let (accent, a, space) = (key(0x28, Key::Char('´')), key(0x1E, Key::Char('a')), key(0x39, Key::Space));
    press(&mut accent.clone());
    press(&mut a.clone());
    ctx.expect_true(up(accent).key == Key::Unknown, "the accent key goes up after the letter was pressed");
    let seen = up(a);
    ctx.expect_true(seen.key == Key::Char('á') && !seen.pressed, "a release tells the letter of the press");
    ctx.expect_true(up(a).key == Key::Char('a'), "only once");
    press(&mut accent.clone());
    let mut seen = space;
    press(&mut seen);
    let gone = up(space);
    ctx.expect_true(seen.key == Key::Char('´') && seen.scancode == 0x28, "space becomes the accent key");
    ctx.expect_true(gone.key == Key::Char('´') && gone.scancode == 0x28, "and is released as such");
    up(accent);
    press(&mut accent.clone());
    let mut seen = key(0x0E, Backspace);
    press(&mut seen);
    let code = super::keyboard::program_code(&seen);
    ctx.expect_true(code == 0x28 && seen.key == Key::Unknown, "Backspace deletes no letter");
    ctx.expect_true(up(key(0x0E, Backspace)).scancode == 0x28, "nor when it goes up");
    let mut seen = key(0x0E, Backspace);
    press(&mut seen);
    ctx.expect_true(seen.key == Backspace && seen.scancode == 0x0E, "the next one does");
    for (accent, letter, both) in [('´', 'a', "-á"), ('´', 'U', "-Ú"), ('¨', 'u', "-ü"), ('`', 'e', "-è"), ('^', 'o', "-ô")] {
        ctx.expect_true(text(&[Char(accent), Char(letter)]) == both, "accent and letter");
    }
    ctx.expect_true(text(&[Char('´'), Space, Space]) == "-´ ", "space gives the accent once");
    ctx.expect_true(text(&[Char('´'), Char('x'), Char('a')]) == "-´xa", "a letter without this accent");
    ctx.expect_true(text(&[Char('´'), Char('´'), Char('a')]) == "-´´a", "the accent twice");
    ctx.expect_true(text(&[Char('´'), Backspace, Char('a')]) == "--a", "Backspace takes it back");
    ctx.expect_true(text(&[Char('´'), Enter, Char('a')]) == "--a", "Enter ends it");
    text(&[Char('´')]);
    let mut copy = event(Char('c'));
    copy.modifiers.ctrl = true;
    ctx.expect_true(press(&mut copy).is_none() && copy.key == Char('c'), "a shortcut stays");
    ctx.expect_true(text(&[Char('a')]) == "a", "a shortcut ends it");
    text(&[Char('´')]);
    let mut switch = event(Key::Tab);
    switch.modifiers.alt = true;
    press(&mut switch);
    ctx.expect_true(text(&[Char('a')]) == "a", "Alt+Tab ends it");
    #[cfg(target_arch = "x86_64")]
    {
        use super::mouse::{MouseButtons, MouseEvent, MouseEventType, MOUSE_BUFFER, OUTPUT_AGNOSTIC};
        for (event_type, both) in [(MouseEventType::Move, "á"), (MouseEventType::ButtonDown, "a")] {
            text(&[Char('´')]);
            let buttons = MouseButtons::default();
            MOUSE_BUFFER.lock().push_back(MouseEvent { dx: 0, dy: 0, dz: 0, buttons, event_type, output_id: OUTPUT_AGNOSTIC });
            ctx.expect_true(text(&[Char('a')]) == both, "only a click ends it");
        }
        MOUSE_BUFFER.lock().clear();
    }
    text(&[Char('´')]);
    forget();
    ctx.expect_true(text(&[Char('a')]) == "a", "forgotten");
    set_layout(LayoutId::DeDe);
    ctx.expect_true(text(&[Char('´'), Char('a')]) == "´a", "other layouts as before");
    set_layout(layout);
}
