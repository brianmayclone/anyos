//! The window: input, transitions and showing the picture
use crate::{
    access,
    pages::{Action, Page, Pages, H, W},
    paint::{Canvas, Shop},
};
use std::{
    num::NonZeroU32,
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};
use tiny_skia::Pixmap;
use winit::{
    application::ApplicationHandler,
    dpi::{LogicalSize, PhysicalPosition},
    event::{ElementState, MouseButton, MouseScrollDelta, StartCause, WindowEvent},
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy, OwnedDisplayHandle},
    keyboard::{Key, NamedKey},
    window::{CursorIcon, Theme, Window, WindowId},
};

const SLIDE: f32 = 0.24;
/// Height of a title bar and a task bar together
const BARS: f32 = 88.0;
type Surface = softbuffer::Surface<OwnedDisplayHandle, Arc<Window>>;
struct App {
    shop: &'static Shop,
    pages: Pages,
    window: Option<(Arc<Window>, Surface)>,
    /// The last picture, for the transition
    last: Option<Pixmap>,
    old: Option<(Pixmap, Instant, f32)>,
    drawn: Page,
    shift: bool,
    display: OwnedDisplayHandle,
    /// Connection to screen readers
    reader: Option<accesskit_winit::Adapter>,
    proxy: EventLoopProxy<Ping>,
}
enum Ping {
    /// Another thread has something for the pages.
    News,
    Reader(accesskit_winit::Event),
}
impl From<accesskit_winit::Event> for Ping {
    fn from(e: accesskit_winit::Event) -> Self {
        Self::Reader(e)
    }
}

pub fn run(cache: PathBuf) -> Result<(), Box<dyn std::error::Error>> {
    let events = EventLoop::<Ping>::with_user_event().build()?;
    let proxy = events.create_proxy();
    let waker = std::sync::Mutex::new(proxy.clone());
    let wake = Arc::new(move || {
        let _ = waker.lock().unwrap().send_event(Ping::News);
    });
    let display = events.owned_display_handle();
    let mut app = App {
        shop: Box::leak(Box::new(Shop::new())),
        pages: Pages::new(cache, wake),
        window: None,
        last: None,
        old: None,
        drawn: Page::Welcome,
        shift: false,
        display,
        reader: None,
        proxy,
    };
    events.run_app(&mut app)?;
    app.pages.close();
    Ok(())
}

impl App {
    fn again(&self) {
        if let Some((w, _)) = &self.window {
            w.request_redraw();
        }
    }
    fn act(&mut self, on: &ActiveEventLoop, action: Action) {
        let back = matches!(action, Action::Back);
        if self.pages.act(action) {
            on.exit();
        }
        self.turn(back);
        self.again();
    }
    /// Begin a transition if the page changed.
    fn turn(&mut self, back: bool) {
        if self.pages.page != self.drawn {
            self.drawn = self.pages.page;
            if let Some(last) = self.last.take() {
                self.old = Some((last, Instant::now(), if back { -1.0 } else { 1.0 }));
            }
        }
    }
    fn draw(&mut self) {
        let Some((window, surface)) = &mut self.window else { return };
        let size = window.inner_size();
        let (Some(w), Some(h)) = (NonZeroU32::new(size.width), NonZeroU32::new(size.height)) else { return };
        // The picture fills the window, also where its size is not ours.
        let scale = (size.width as f32 / W).min(size.height as f32 / H);
        let mut c = Canvas::new(self.shop, W, H, scale);
        self.pages.draw(&mut c);
        let mut shown = None;
        if let Some((old, begin, way)) = &self.old {
            let part = begin.elapsed().as_secs_f32() / SLIDE;
            if part >= 1.0 || old.width() != c.map.width() {
                self.old = None;
            } else {
                let ease = 1.0 - (1.0 - part).powi(3);
                let mut both = Canvas::new(self.shop, W, H, scale);
                both.put(old, -36.0 * ease * way, 0.0, 1.0);
                both.put(&c.map, 36.0 * (1.0 - ease) * way, 0.0, ease);
                shown = Some(both.map);
            }
        }
        let map = shown.as_ref().unwrap_or(&c.map);
        if surface.resize(w, h).is_err() {
            return;
        }
        let Ok(mut out) = surface.buffer_mut() else { return };
        let (ow, mw) = (size.width as usize, map.width() as usize);
        let left = ow.saturating_sub(mw) / 2;
        let data = map.data();
        for (y, row) in out.chunks_exact_mut(ow).enumerate() {
            let line = data.get(y * mw * 4..(y + 1) * mw * 4);
            for (x, p) in row.iter_mut().enumerate() {
                let at = line.and_then(|l| l.get(x.wrapping_sub(left).wrapping_mul(4)..)?.get(..4));
                *p = at.map_or(0, |b| u32::from(b[0]) << 16 | u32::from(b[1]) << 8 | u32::from(b[2]));
            }
        }
        window.pre_present_notify();
        let _ = out.present();
        self.last = Some(c.map);
        if let Some(r) = &mut self.reader {
            r.update_if_active(|| access::tree(&self.pages, scale, left as f32));
        }
    }
    fn under(&self) -> Option<Action> {
        let (x, y) = self.pages.mouse;
        self.pages.hits.iter().rev().find(|h| h.on && h.area.has(x, y)).map(|h| h.action)
    }
}
impl ApplicationHandler<Ping> for App {
    fn resumed(&mut self, on: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        // Everything has to fit between the title bar and a task bar.
        let monitor = on.primary_monitor().or_else(|| on.available_monitors().next()).filter(|m| m.size().height > 0);
        let (mut part, mut at) = (1.0, None);
        if let Some(m) = monitor {
            let (all, scale) = (m.size().to_logical::<f32>(m.scale_factor()), m.scale_factor());
            part = ((all.height - BARS) / H).min(all.width / W).clamp(0.5, 1.0);
            let place = |all: f32, own: f32| ((all - own) / 2.0).max(0.0) as f64 * scale;
            let (x, y) = (place(all.width, W * part), place(all.height - BARS, H * part));
            at = Some(PhysicalPosition::new(m.position().x + x as i32, m.position().y + y as i32));
        }
        let size = LogicalSize::new(W * part, H * part);
        let icon = Canvas::icon(self.shop, include_str!("../../../assets/icons/apps/installer.svg"), 64);
        let icon = winit::window::Icon::from_rgba(icon, 64, 64).ok();
        let how = Window::default_attributes().with_window_icon(icon).with_title("anyOS Install-Preparation").with_inner_size(size).with_resizable(false).with_visible(false);
        let how = if let Some(at) = at { how.with_position(at) } else { how };
        let Ok(window) = on.create_window(how).map(Arc::new) else { return on.exit() };
        let context = softbuffer::Context::new(self.display.clone());
        let surface = context.and_then(|c| softbuffer::Surface::new(&c, window.clone()));
        let Ok(surface) = surface else { return on.exit() };
        self.pages.dark = window.theme() == Some(Theme::Dark);
        // Must exist before the window is visible
        self.reader = Some(accesskit_winit::Adapter::with_event_loop_proxy(on, &window, self.proxy.clone()));
        window.set_visible(true);
        self.window = Some((window, surface));
        self.again();
    }
    fn user_event(&mut self, on: &ActiveEventLoop, ping: Ping) {
        if let Ping::Reader(e) = ping {
            if let accesskit_winit::WindowEvent::ActionRequested(r) = e.window_event {
                if let Some(a) = access::wanted(&self.pages, &r) {
                    match r.action {
                        accesskit::Action::Click => self.act(on, a),
                        _ => self.pages.show(a),
                    }
                }
            }
            return self.again();
        }
        if self.pages.poll() {
            self.turn(false);
            self.again();
        }
    }
    fn new_events(&mut self, _: &ActiveEventLoop, cause: StartCause) {
        if matches!(cause, StartCause::ResumeTimeReached { .. }) {
            self.again();
        }
    }
    fn about_to_wait(&mut self, on: &ActiveEventLoop) {
        let busy = self.old.is_some() || self.pages.moving();
        on.set_control_flow(if busy { ControlFlow::WaitUntil(Instant::now() + Duration::from_millis(16)) } else { ControlFlow::Wait });
    }
    fn window_event(&mut self, on: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        if let (Some(r), Some((w, _))) = (&mut self.reader, &self.window) {
            r.process_event(w, &event);
        }
        match event {
            WindowEvent::CloseRequested => on.exit(),
            WindowEvent::RedrawRequested => self.draw(),
            WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => self.again(),
            WindowEvent::ThemeChanged(theme) => {
                self.pages.dark = theme == Theme::Dark;
                self.again();
            }
            WindowEvent::CursorMoved { position, .. } => {
                let Some((window, _)) = &self.window else { return };
                let size = window.inner_size();
                let scale = (size.width as f32 / W).min(size.height as f32 / H);
                let left = (size.width as f32 - W * scale) / 2.0;
                self.pages.mouse = ((position.x as f32 - left) / scale, position.y as f32 / scale);
                let icon = if self.under().is_some() { CursorIcon::Pointer } else { CursorIcon::Default };
                window.set_cursor(icon);
                self.again();
            }
            WindowEvent::CursorLeft { .. } => {
                self.pages.mouse = (-1.0, -1.0);
                self.again();
            }
            WindowEvent::MouseInput { state: ElementState::Pressed, button: MouseButton::Left, .. } => {
                self.pages.focus = None;
                if let Some(a) = self.under() {
                    self.act(on, a);
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let scale = self.window.as_ref().map_or(1.0, |(w, _)| w.scale_factor() as f32);
                self.pages.scroll -= match delta {
                    MouseScrollDelta::LineDelta(_, y) => y * 48.0,
                    MouseScrollDelta::PixelDelta(p) => p.y as f32 / scale,
                };
                self.pages.scroll = self.pages.scroll.clamp(0.0, self.pages.reach);
                self.again();
            }
            WindowEvent::ModifiersChanged(m) => self.shift = m.state().shift_key(),
            WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Pressed => match event.logical_key {
                Key::Named(NamedKey::Tab) => {
                    let all: Vec<_> = self.pages.hits.iter().filter(|h| h.on).map(|h| h.action).collect();
                    if !all.is_empty() {
                        let n = all.len();
                        let at = self.pages.focus.and_then(|f| all.iter().position(|a| *a == f));
                        let next = match (at, self.shift) {
                            (None, false) => 0,
                            (None, true) => n - 1,
                            (Some(i), false) if i + 1 == n => 0,
                            (Some(i), false) => i + 1,
                            (Some(i), true) => (i + n - 1) % n,
                        };
                        self.pages.show(all[next]);
                    }
                    self.again();
                }
                Key::Named(NamedKey::Enter) => {
                    if let Some(a) = self.pages.enter() {
                        self.act(on, a);
                    }
                }
                Key::Named(NamedKey::Space) => {
                    if let Some(a) = self.pages.focus {
                        self.act(on, a);
                        // Keep the place in a list.
                        self.pages.focus = self.pages.hits.iter().any(|h| h.action == a).then_some(a);
                    }
                }
                Key::Named(k @ (NamedKey::ArrowDown | NamedKey::ArrowUp)) => {
                    let step = if k == NamedKey::ArrowDown { 60.0 } else { -60.0 };
                    self.pages.scroll = (self.pages.scroll + step).clamp(0.0, self.pages.reach);
                    self.again();
                }
                Key::Named(NamedKey::Escape) if self.pages.hits.iter().any(|h| h.action == Action::Back) || matches!(self.pages.page, Page::Chips(_)) => self.act(on, Action::Back),
                _ => {}
            },
            _ => {}
        }
    }
}
