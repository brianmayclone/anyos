//! The game in a window of Linux: files, mouse, keys and time.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Instant, SystemTime};

use libanysky::play::shelf::Folder;
use libanysky::play::{Button, Input, Key, Session};
use libanysky::words::Tongue;

use crate::courier::Courier;
use crate::sound::Speaker;
use crate::{gl, pen};

struct Disk {
    folder: PathBuf,
    first: PathBuf,
}

impl Folder for Disk {
    fn list(&mut self) -> Vec<String> {
        let all = std::fs::read_dir(&self.folder).into_iter().flatten().flatten();
        all.filter_map(|e| e.file_name().into_string().ok()).collect()
    }
    fn read(&mut self, name: &str) -> Option<Vec<u8>> {
        std::fs::read(self.folder.join(name)).ok()
    }
    fn write(&mut self, name: &str, data: &[u8]) -> bool {
        let done = std::fs::create_dir_all(&self.folder).and_then(|()| std::fs::write(self.folder.join(name), data));
        done.inspect_err(|e| eprintln!("{name}: {e}")).is_ok()
    }
    fn rename(&mut self, from: &str, to: &str) -> bool {
        std::fs::rename(self.folder.join(from), self.folder.join(to)).is_ok()
    }
    fn remove(&mut self, name: &str) -> bool {
        std::fs::remove_file(self.folder.join(name)).is_ok()
    }
    fn now(&self) -> u64 {
        SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_secs())
    }
    fn first(&mut self) -> Option<(u64, Vec<u8>)> {
        let left = std::fs::metadata(&self.first).and_then(|m| m.modified()).ok()?;
        let stamp = left.duration_since(SystemTime::UNIX_EPOCH).ok()?.as_secs();
        Some((stamp, std::fs::read(&self.first).ok()?))
    }
}

/// Letters as they are typed, with shift and umlauts.
#[derive(Clone, Default)]
struct Typed(Rc<RefCell<Vec<char>>>);
impl minifb::InputCallback for Typed {
    fn add_char(&mut self, c: u32) {
        self.0.borrow_mut().extend(char::from_u32(c).filter(|c| !c.is_control()));
    }
}

pub fn play(folder: &Path, first: &Path) {
    let (mut w, mut h) = (1280usize, 800usize);
    let (mut host, mut pen) = (gl::Host::new(), pen::Fonts::new());
    let disk = Disk { folder: folder.into(), first: first.into() };
    let mut s = Session::open(Box::new(disk), &mut host, &mut pen, [w as f32, h as f32]);
    let system = ["LC_ALL", "LC_MESSAGES", "LANG"].iter().find_map(|n| std::env::var(n).ok().filter(|v| !v.is_empty()));
    s.tongue = if system.is_some_and(|v| v.starts_with("de")) { Tongue::German } else { Tongue::English };
    let options = minifb::WindowOptions { resize: true, ..Default::default() };
    let mut window = minifb::Window::new("anySky", w, h, options).expect("no window");
    window.set_target_fps(60);
    let typed = Typed::default();
    window.set_input_callback(Box::new(typed.clone()));
    let mut last = Instant::now();
    let mut picture: Vec<u32> = Vec::new();
    let mut speaker = Speaker::new();
    let mut courier = Courier::new("zenity");
    let mut held = [false; 3];
    let mut keys: Vec<minifb::Key> = Vec::new();
    while window.is_open() && !s.quit {
        if window.get_size() != (w, h) {
            (w, h) = window.get_size();
            (w, h) = (w.max(320), h.max(240));
            s.input(Input::Size(w as f32, h as f32));
        }
        if let Some((x, y)) = window.get_mouse_pos(minifb::MouseMode::Pass) {
            s.input(Input::Move(x, y));
        }
        for (i, (b, own)) in [(minifb::MouseButton::Left, Button::Left), (minifb::MouseButton::Right, Button::Right), (minifb::MouseButton::Middle, Button::Middle)].into_iter().enumerate() {
            let down = window.get_mouse_down(b);
            if down != held[i] {
                held[i] = down;
                s.input(if down { Input::Press(own) } else { Input::Release(own) });
            }
        }
        if let Some((_, y)) = window.get_scroll_wheel().filter(|w| w.1 != 0.0) {
            s.input(Input::Wheel(y));
        }
        for c in typed.0.take() {
            s.input(Input::Text(c));
        }
        let down = window.get_keys();
        for k in down.iter().filter(|k| !keys.contains(k)) {
            key(*k).into_iter().for_each(|k| s.input(Input::Key(k, true)));
            if let Some(c) = letter(*k).filter(|_| down.contains(&minifb::Key::LeftAlt)) {
                s.input(Input::Chord(c));
            }
        }
        for k in keys.iter().filter(|k| !down.contains(k)) {
            key(*k).into_iter().for_each(|k| s.input(Input::Key(k, false)));
        }
        keys = down;
        let dt = last.elapsed().as_secs_f32();
        last = Instant::now();
        s.frame(&mut host, &mut pen, dt);
        speaker.feed(&mut s.sound);
        if let Some(reply) = s.parcel.take().and_then(|p| courier.go(p)).or_else(|| courier.back()) {
            s.arrived(reply);
        }
        host.show(&mut picture);
        window.update_with_buffer(&picture, w, h).unwrap();
    }
    if !s.quit && !s.keep() {
        eprintln!("The game could not be saved.");
    }
}

/// The letter on a key, whatever else is held.
fn letter(k: minifb::Key) -> Option<char> {
    let n = (k as u32).checked_sub(minifb::Key::A as u32)?;
    (n < 26).then(|| (b'a' + n as u8) as char)
}

fn key(k: minifb::Key) -> Option<Key> {
    use minifb::Key as K;
    Some(match k {
        K::Left => Key::Left, K::Right => Key::Right, K::Up => Key::Up, K::Down => Key::Down,
        K::Escape => Key::Escape, K::Tab => Key::Tab, K::Space => Key::Space, K::Delete => Key::Delete, K::Enter | K::NumPadEnter => Key::Enter, K::Backspace => Key::Back,
        K::W => Key::Char('w'), K::A => Key::Char('a'), K::S => Key::Char('s'), K::D => Key::Char('d'),
        K::Q => Key::Char('q'), K::E => Key::Char('e'), K::R => Key::Char('r'), K::X => Key::Char('x'),
        K::F => Key::Char('f'), K::H => Key::Char('h'), K::K => Key::Char('k'), K::L => Key::Char('l'), K::B => Key::Char('b'), K::G => Key::Char('g'), K::Z => Key::Char('z'), K::C => Key::Char('c'), K::F1 => Key::Char('?'), K::F3 => Key::Rate,
        K::Key1 => Key::Char('1'), K::Key2 => Key::Char('2'), K::Key3 => Key::Char('3'), K::Key4 => Key::Char('4'), K::Key5 => Key::Char('5'), K::Key6 => Key::Char('6'), K::Key7 => Key::Char('7'),
        _ => return None,
    })
}
