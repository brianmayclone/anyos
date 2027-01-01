//! anySky in a window of anyOS: picture, letters, mouse, keys, time and files.
//! The game itself is in `libs/libanysky`.

#![no_std]
#![no_main]

mod courier;
mod gl;
mod speaker;
mod store;

use alloc::rc::Rc;
use alloc::boxed::Box;
use alloc::vec::Vec;
use core::cell::RefCell;

use anyos_std::sys::uptime_ms;
use libanysky::play::{Button, Input, Key, Session};
use libanysky::view::letters::Pen;
use libanysky::words::Tongue;
use libanyui_client as ui;
use libanyui_client::Widget;

anyos_std::entry!(main);

struct Fonts([u32; 2]);

impl Pen for Fonts {
    fn measure(&mut self, bold: bool, size: u16, text: &str) -> [i32; 2] {
        let (w, h) = libfont_client::measure(self.0[usize::from(bold)], size, text);
        [w as i32, h as i32]
    }
    fn draw(&mut self, bold: bool, size: u16, text: &str, picture: &mut [u32], width: usize, at: [i32; 2]) {
        let high = picture.len() / width;
        libfont_client::draw_string_buf(picture.as_mut_ptr(), width as u32, high as u32, at[0], at[1], 0xFFFF_FFFF, self.0[usize::from(bold)], size, text);
    }
}

fn key(k: &ui::KeyEvent) -> Option<Key> {
    Some(match k.keycode {
        ui::KEY_LEFT => Key::Left,
        ui::KEY_RIGHT => Key::Right,
        ui::KEY_UP => Key::Up,
        ui::KEY_DOWN => Key::Down,
        ui::KEY_ESCAPE => Key::Escape,
        ui::KEY_TAB => Key::Tab,
        ui::KEY_SPACE => Key::Space,
        ui::KEY_DELETE => Key::Delete,
        ui::KEY_ENTER => Key::Enter,
        ui::KEY_BACKSPACE => Key::Back,
        ui::KEY_F1 => Key::Char('?'),
        ui::KEY_F3 => Key::Rate,
        code => {
            // Released keys may come without a character.
            let c = [k.char_code, code].into_iter().find(|c| (0x21..0x7F).contains(c)).and_then(char::from_u32)?;
            Key::Char(c.to_ascii_lowercase())
        }
    })
}

/// The letter that was typed, if it was one.
fn letter(k: &ui::KeyEvent) -> Option<char> {
    char::from_u32(k.char_code).filter(|c| *c >= ' ' && k.modifiers & (ui::MOD_CTRL | ui::MOD_ALT) == 0)
}

/// A letter while Alt is held. AltGr only makes other signs.
fn chord(k: &ui::KeyEvent) -> Option<char> {
    let held = k.modifiers & (ui::MOD_ALT | ui::MOD_CTRL | ui::MOD_ALTGR) == ui::MOD_ALT;
    char::from_u32(k.char_code).filter(|c| held && c.is_ascii_alphabetic()).map(|c| c.to_ascii_lowercase())
}

fn main() {
    if !ui::init() || !libfont_client::init() || !libgl_client::init() {
        anyos_std::println!("anySky: a library is missing");
        return;
    }
    let window = ui::Window::new("anySky", -1, -1, 1000, 620);
    window.set_min_size(800, 600);
    let canvas = ui::Canvas::new(1000, 620);
    canvas.set_interactive(true);
    canvas.set_console_input();
    canvas.set_dock(ui::DOCK_FILL);
    window.add(&canvas);
    window.set_visible(true);

    let font = |name: &str| libfont_client::load(name);
    let regular = font("/System/fonts/inter-regular.ttf").unwrap_or(0);
    let mut pen = Fonts([regular, font("/System/fonts/inter-bold.ttf").unwrap_or(regular)]);

    let mut size = [canvas.get_stride().max(320), canvas.get_height().max(240)];
    let mut screen = gl::Screen::new(size);
    let mut session = Session::open(Box::new(store::Disk::new()), &mut screen, &mut pen, size.map(|n| n as f32));
    session.weak = !libgl_client::get_hw_backend();
    anyos_std::i18n::init();
    // Whoever reads one kind of German reads the other as well.
    session.tongue = if matches!(anyos_std::i18n::lang(), "de" | "gsw") { Tongue::German } else { Tongue::English };

    let inputs: Rc<RefCell<Vec<Input>>> = Rc::default();
    let push = |inputs: &Rc<RefCell<Vec<Input>>>| {
        let inputs = inputs.clone();
        move |i: Input| inputs.borrow_mut().push(i)
    };
    let send = push(&inputs);
    canvas.on_mouse_move(move |x, y| send(Input::Move(x as f32, y as f32)));
    let held = Rc::new(RefCell::new(Vec::new()));
    let (send, now_held) = (push(&inputs), held.clone());
    canvas.on_mouse_down(move |x, y, button| {
        let button = if button & 2 != 0 { Button::Right } else if button & 4 != 0 { Button::Middle } else { Button::Left };
        now_held.borrow_mut().push(button);
        send(Input::Move(x as f32, y as f32));
        send(Input::Press(button));
    });
    let send = push(&inputs);
    canvas.on_mouse_up(move |x, y, _| {
        send(Input::Move(x as f32, y as f32));
        // The event does not say reliably which button it was.
        held.borrow_mut().drain(..).for_each(|b| send(Input::Release(b)));
    });
    let send = push(&inputs);
    canvas.on_wheel(move |d| send(Input::Wheel(d as f32)));
    let send = push(&inputs);
    window.on_key_down(move |k| {
        key(k).into_iter().for_each(|k| send(Input::Key(k, true)));
        letter(k).into_iter().for_each(|c| send(Input::Text(c)));
        chord(k).into_iter().for_each(|c| send(Input::Chord(c)));
    });
    let send = push(&inputs);
    window.on_key_up(move |k| key(k).into_iter().for_each(|k| send(Input::Key(k, false))));

    let session = Rc::new(RefCell::new(session));
    let last_session = session.clone();
    // Not in the timer of the pictures, which has to go on behind the window
    // for files. It asks for one file at a time.
    let (asking, owner) = (session.clone(), window.id());
    ui::set_timer(50, move || {
        let parcel = asking.borrow_mut().parcel.take();
        if let Some(parcel) = parcel {
            let reply = courier::carry(parcel, owner);
            asking.borrow_mut().arrived(reply);
        }
    });
    let mut last = uptime_ms();
    let mut speaker = speaker::Speaker::new();
    ui::set_timer(16, move || {
        let mut s = session.borrow_mut();
        let new = [canvas.get_stride().max(320), canvas.get_height().max(240)];
        if new != size {
            size = new;
            s.input(Input::Size(size[0] as f32, size[1] as f32));
        }
        let list = core::mem::take(&mut *inputs.borrow_mut());
        // Repeated keys arrive as presses without a release.
        let mut down: Vec<Key> = Vec::new();
        for i in list {
            match i {
                // Only the letters before the mark go one after the other.
                Input::Key(Key::Back, true) => s.input(i),
                Input::Key(k, true) if s.holds(k) || down.contains(&k) => {}
                Input::Key(k, true) => {
                    down.push(k);
                    s.input(i);
                }
                _ => s.input(i),
            }
        }
        let now = uptime_ms();
        let dt = now.wrapping_sub(last) as f32 / 1000.0;
        last = now;
        s.frame(&mut screen, &mut pen, dt);
        speaker.feed(&mut s.sound, dt);
        let picture = libgl_client::swap_buffers();
        if libgl_client::picture_stays() {
            canvas.clear(0);
        } else if !picture.is_null() {
            // The library keeps the picture until the next one is finished.
            canvas.copy_pixels_from(unsafe { core::slice::from_raw_parts(picture, (size[0] * size[1]) as usize) });
        }
        if s.quit {
            ui::quit();
        }
    });
    ui::run();
    anyos_std::audio::audio_stop();
    // The window may have been closed in the middle of a game.
    let mut s = last_session.borrow_mut();
    if !s.quit && !s.keep() {
        anyos_std::println!("anySky: the game could not be saved");
    }
}
