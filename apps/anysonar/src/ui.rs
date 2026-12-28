//! HUD widgets drawn into the software framebuffer: palette, animated
//! background, cards, buttons, chips, stat tiles, sparklines and vector
//! icons. Interactive widgets register hit rectangles for the frame.

use crate::gfx::{self, rgb, Fb, Rng, FONT_BOLD, FONT_REG};
use crate::names::Kind;
use anyos_std::{String, Vec};
use core::cmp::Ordering;

// ── Palette ─────────────────────────────────────────────────────────────────

pub const BG_TOP: u32 = rgb(2, 8, 20);
pub const BG_BOTTOM: u32 = rgb(7, 30, 56);
pub const PANEL: u32 = rgb(6, 22, 42);
pub const PANEL_HI: u32 = rgb(12, 40, 72);
pub const CYAN: u32 = rgb(70, 212, 255);
pub const CYAN_DIM: u32 = rgb(36, 130, 200);
pub const TEAL: u32 = rgb(40, 255, 210);
pub const GREEN: u32 = rgb(70, 240, 150);
pub const YELLOW: u32 = rgb(255, 200, 70);
pub const ORANGE: u32 = rgb(255, 140, 60);
pub const RED: u32 = rgb(255, 80, 105);
pub const VIOLET: u32 = rgb(160, 120, 255);
pub const TEXT: u32 = rgb(222, 240, 255);
pub const TEXT_DIM: u32 = rgb(128, 168, 205);
pub const TEXT_FAINT: u32 = rgb(74, 108, 145);
pub const GRID: u32 = rgb(34, 96, 150);

/// Latency → color (green fast, yellow medium, red slow).
pub fn latency_color(us: u32) -> u32 {
    if us == u32::MAX {
        TEXT_FAINT
    } else if us < 5_000 {
        GREEN
    } else if us < 30_000 {
        TEAL
    } else if us < 80_000 {
        YELLOW
    } else if us < 200_000 {
        ORANGE
    } else {
        RED
    }
}

// ── Geometry / interaction ──────────────────────────────────────────────────

#[derive(Clone, Copy, Default, PartialEq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Rect {
    pub const fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Rect { x, y, w, h }
    }
    pub fn contains(&self, px: i32, py: i32) -> bool {
        px >= self.x && py >= self.y && px < self.x + self.w && py < self.y + self.h
    }
    pub fn inset(&self, d: i32) -> Rect {
        Rect::new(self.x + d, self.y + d, (self.w - 2 * d).max(0), (self.h - 2 * d).max(0))
    }
    pub fn right(&self) -> i32 {
        self.x + self.w
    }
    pub fn bottom(&self) -> i32 {
        self.y + self.h
    }
}

/// Everything a click can trigger.
#[derive(Clone, Copy, PartialEq)]
pub enum Act {
    SecurityWatch, SecurityOwn, SecurityAccept(usize), SecuritySave, SecurityPage(i8), SecurityCopy, DriveMounted(usize), DriveForget(usize), DriveView(u8), DriveSharePage(i8), DriveServer(usize), DriveScan, DriveScanStop, DriveDiscover, DriveShare(usize), DriveRefresh, DriveChoosePath, SpeedChoosePath, CertChoosePath, DriveOpen, DriveSaved(usize), DriveSavedPage(i8), DriveAuto, DriveRemember, DriveMount, DriveUnmount, SpeedPeerClient, SpeedPeerServer, SpeedHttp, SpeedConsent, SpeedStart, SpeedStop, ReportPrivate, ReportCopy, ReportSave, ToolsCopy, DomainStart, DomainConsent, SubnetProbe, CertStart,
    DriveDevice(core::net::IpAddr),
    DrivePort(core::net::IpAddr, u16),
    Nav(usize),
    Family(bool),
    ScanStart,
    ScanStop,
    HealthStart, HealthStop, HealthExternal, HealthPortal, HealthPublicDns, HealthWatch, HealthAuto, HealthCopy, HealthSave, HealthRouter,
    DeviceAddress(core::net::IpAddr,usize), DeviceEdit(core::net::IpAddr), DeviceTrust(core::net::IpAddr), DeviceWake(core::net::IpAddr),
    EditKind(i8), EditSave, EditCancel, WakeStop,
    SelectDevice(core::net::IpAddr),
    /// Jump to the device monitor page with this device selected.
    DeviceOpen(core::net::IpAddr),
    DeviceTool(core::net::IpAddr, usize),
    DeviceWeb(core::net::IpAddr, u16),
    /// Device monitor: select a device / jump into the module that fetches missing data.
    MonSelect(core::net::IpAddr),
    MonJump(core::net::IpAddr, u8),
    MonTab(u8),
    MonCheck(core::net::IpAddr, u16, bool),
    MonRange(u8),
    PortsSettings, PortsExpert, PortsModalClose, PortsDetailAction, PortsCopy, PortsDetailScroll(i8), SshConnect,
    PortsSlow, PortsSyn, PortsRescan, PortsExport, PortsImport, HistClear, HistScroll(i8), HistOpen(crate::address::PortAddress, u16, bool),
    ActOpen(u8), ActClose, ActBack, ActClear, ActSelect(usize), ActScroll(i8),
    PortsMode(u8),
    PortsProto(u8),
    PortsStart,
    PortsStop,
    PortsPause,
    PortOpen(u16, bool),
    PortsTab(u8),
    MultiMode(u8),
    MultiStart,
    MultiStop,
    MultiPause,
    MultiSelect(core::net::IpAddr),
    GraphFamily,
    GraphView(bool),
    GraphRoutes,
    GraphZoom(i8),
    GraphReset,
    /// Traceroute: mark hops by TTL range (0 = own location) in route, map and table.
    TraceSelect(u8, u8),
    /// World map / radar view: reset camera, zoom in or out.
    MapReset, MapZoom(i8), RadarReset, RadarZoom(i8),
    PingInterval(u32),
    PingWindow(u32),
    PingSelect(u8),
    PingPreset(u8),
    PingStart,
    PingStop,
    TraceStart,
    TraceStop,
    /// Traceroute settings dialog (geolocation source).
    TraceSettings, TraceSettingsClose,
    /// World map: true = 3D globe, false = flat map.
    TraceMap(bool),
    /// Pick a geolocation source (`geo::SRC_*`); DB-IP asks for consent first.
    GeoSource(u8), GeoAgree, GeoCancel, GeoRevoke,
    /// Toggle DB-IP City Lite for traceroute (asks for consent first).
    GeoCity,
    DnsType(u16),
    DnsServer(usize),
    DnsRun,
    PublicIp,
    /// Remember / forget the public IP's country as the own access country.
    WanRemember, WanForget,
    /// Column header click: (list, column key).
    Sort(u8, u8),
    BookStar(u8),
    BookPick(u8, u8),
    BookMore(u8),
    Noop,
}

pub struct Ui {
    pub fb: Fb,
    pub hits: Vec<(Rect, Act)>,
    /// Scrollable regions: (rect, list id).
    pub scrolls: Vec<(Rect, u8)>,
    pub mx: i32,
    pub my: i32,
    /// Animation time in seconds.
    pub t: f32,
}

impl Ui {
    pub fn hit(&mut self, r: Rect, a: Act) {
        self.hits.push((r, a));
    }
    pub fn hovered(&self, r: &Rect) -> bool {
        r.contains(self.mx, self.my)
    }
}

// ── Background ──────────────────────────────────────────────────────────────

pub struct Particle {
    x: f32,
    y: f32,
    vx: f32,
    vy: f32,
    phase: f32,
}

pub struct Background {
    pub layer: Vec<u32>,
    w: i32,
    h: i32,
    parts: Vec<Particle>,
}

impl Background {
    pub fn new() -> Self {
        Background { layer: Vec::new(), w: 0, h: 0, parts: Vec::new() }
    }

    /// Rebuild the static layer (gradient, grid, vignette) on resize.
    pub fn ensure(&mut self, w: i32, h: i32) {
        if self.w == w && self.h == h && !self.layer.is_empty() {
            return;
        }
        self.w = w;
        self.h = h;
        let mut fb = Fb::new();
        fb.resize(w, h);
        fb.vgradient(0, 0, w, h, BG_TOP, BG_BOTTOM);
        // Fine blueprint grid with stronger major lines.
        let step = 32;
        let mut x = 0;
        while x < w {
            let major = (x / step) % 4 == 0;
            fb.vline(x, 0, h, GRID, if major { 22 } else { 9 });
            x += step;
        }
        let mut y = 0;
        while y < h {
            let major = (y / step) % 4 == 0;
            fb.hline(0, y, w, GRID, if major { 22 } else { 9 });
            y += step;
        }
        // Glows: a cool light source top-right and a deep one bottom-left.
        fb.glow(w as f32 * 0.78, h as f32 * 0.05, w as f32 * 0.55, rgb(20, 90, 160), 0.35);
        fb.glow(w as f32 * 0.1, h as f32 * 1.05, w as f32 * 0.5, rgb(0, 70, 110), 0.3);
        // Vignette.
        let cx = w as f32 / 2.0;
        let cy = h as f32 / 2.0;
        let maxd = cx * cx + cy * cy;
        for yy in 0..h {
            for xx in (0..w).step_by(1) {
                let dx = xx as f32 - cx;
                let dy = yy as f32 - cy;
                let v = (dx * dx + dy * dy) / maxd;
                if v > 0.35 {
                    let a = ((v - 0.35) * 150.0) as u32;
                    let i = (yy * w + xx) as usize;
                    let p = fb.px[i];
                    let f = 255 - a.min(120);
                    let r = ((p >> 16) & 0xFF) * f / 255;
                    let g = ((p >> 8) & 0xFF) * f / 255;
                    let b = (p & 0xFF) * f / 255;
                    fb.px[i] = 0xFF00_0000 | (r << 16) | (g << 8) | b;
                }
            }
        }
        self.layer = fb.px;
        let mut rng = Rng(0x9E37_79B9);
        self.parts.clear();
        let n = ((w * h) / 26000).clamp(24, 70);
        for _ in 0..n {
            self.parts.push(Particle {
                x: rng.f() * w as f32,
                y: rng.f() * h as f32,
                vx: (rng.f() - 0.5) * 14.0,
                vy: (rng.f() - 0.5) * 14.0,
                phase: rng.f() * gfx::TAU,
            });
        }
    }

    /// Copy the static layer and draw the drifting node network.
    pub fn draw(&mut self, fb: &mut Fb, t: f32, dt: f32) {
        fb.copy_from(&self.layer);
        let (w, h) = (self.w as f32, self.h as f32);
        for p in &mut self.parts {
            p.x += p.vx * dt;
            p.y += p.vy * dt;
            if p.x < -20.0 {
                p.x += w + 40.0;
            }
            if p.x > w + 20.0 {
                p.x -= w + 40.0;
            }
            if p.y < -20.0 {
                p.y += h + 40.0;
            }
            if p.y > h + 20.0 {
                p.y -= h + 40.0;
            }
        }
        let n = self.parts.len();
        let link = 150.0f32;
        for i in 0..n {
            for j in i + 1..n {
                let dx = self.parts[i].x - self.parts[j].x;
                let dy = self.parts[i].y - self.parts[j].y;
                let d2 = dx * dx + dy * dy;
                if d2 < link * link {
                    let a = ((1.0 - gfx::sqrt(d2) / link) * 46.0) as u32;
                    fb.line1(self.parts[i].x, self.parts[i].y, self.parts[j].x, self.parts[j].y, CYAN_DIM, a);
                }
            }
        }
        for p in &self.parts {
            let pulse = 0.5 + 0.5 * gfx::sin(t * 1.7 + p.phase);
            fb.glow(p.x, p.y, 6.0 + 3.0 * pulse, CYAN, 0.18 + 0.2 * pulse);
            fb.disc(p.x, p.y, 1.4, rgb(170, 235, 255), 180);
        }
    }
}

// ── Cards & controls ────────────────────────────────────────────────────────

/// Glassy card with optional title; returns the content rect.
pub fn card(ui: &mut Ui, r: Rect, title: &str) -> Rect {
    card_alpha(ui, r, title, 190)
}

/// Fully opaque card for modal dialogs: nothing from the page below may shine through the text.
pub fn card_opaque(ui: &mut Ui, r: Rect, title: &str) -> Rect {
    card_alpha(ui, r, title, 255)
}

fn card_alpha(ui: &mut Ui, r: Rect, title: &str, alpha: u32) -> Rect {
    let fb = &mut ui.fb;
    fb.rrect(r.x, r.y, r.w, r.h, 14, PANEL, alpha);
    fb.rrect_stroke(r.x, r.y, r.w, r.h, 14, 1, CYAN, 46);
    // Top highlight.
    fb.hline(r.x + 16, r.y + 1, r.w - 32, CYAN, 40);
    if title.is_empty() {
        return r.inset(14);
    }
    fb.rrect(r.x + 16, r.y + 15, 3, 13, 1, CYAN, 230);
    fb.text(r.x + 26, r.y + 13, 12, FONT_BOLD, TEXT_DIM, title);
    Rect::new(r.x + 16, r.y + 40, r.w - 32, r.h - 52)
}

#[derive(Clone, Copy, PartialEq)]
pub enum BtnStyle {
    Primary,
    Secondary,
    Danger,
}

pub fn button(ui: &mut Ui, r: Rect, label: &str, act: Act, style: BtnStyle, enabled: bool) {
    let hov = enabled && ui.hovered(&r);
    let t = ui.t;
    let fb = &mut ui.fb;
    let (base, edge, txt) = match style {
        BtnStyle::Primary => (rgb(10, 110, 170), CYAN, rgb(235, 250, 255)),
        BtnStyle::Secondary => (PANEL_HI, CYAN_DIM, TEXT),
        BtnStyle::Danger => (rgb(120, 25, 50), RED, rgb(255, 230, 235)),
    };
    if !enabled {
        fb.rrect(r.x, r.y, r.w, r.h, r.h / 2, PANEL_HI, 120);
        fb.rrect_stroke(r.x, r.y, r.w, r.h, r.h / 2, 1, TEXT_FAINT, 80);
        fb.text_center(r.x + r.w / 2, r.y + (r.h - 14) / 2, 13, FONT_BOLD, TEXT_FAINT, label);
        return;
    }
    if style == BtnStyle::Primary {
        let pulse = 0.55 + 0.45 * gfx::sin(t * 2.4);
        fb.rrect_glow(r.x, r.y, r.w, r.h, r.h / 2, 7, edge, (70.0 + 50.0 * pulse) as u32);
    }
    let fill = if hov { gfx::mix(base, edge, 0.25) } else { base };
    fb.rrect(r.x, r.y, r.w, r.h, r.h / 2, fill, 235);
    fb.hline(r.x + r.h / 2, r.y + 1, r.w - r.h, rgb(255, 255, 255), if hov { 70 } else { 40 });
    fb.rrect_stroke(r.x, r.y, r.w, r.h, r.h / 2, 1, edge, if hov { 230 } else { 150 });
    fb.text_center(r.x + r.w / 2, r.y + (r.h - 14) / 2, 13, FONT_BOLD, txt, label);
    ui.hit(r, act);
}

/// Toggle chip; returns its width.
pub fn chip(ui: &mut Ui, x: i32, y: i32, label: &str, active: bool, act: Act, enabled: bool) -> i32 {
    let w = Fb::text_w(label, 12, FONT_BOLD) + 26;
    let r = Rect::new(x, y, w, 28);
    let hov = enabled && ui.hovered(&r);
    let fb = &mut ui.fb;
    if active {
        fb.rrect_glow(r.x, r.y, r.w, r.h, 14, 5, CYAN, 90);
        fb.rrect(r.x, r.y, r.w, r.h, 14, rgb(14, 90, 140), 230);
        fb.rrect_stroke(r.x, r.y, r.w, r.h, 14, 1, CYAN, 220);
        fb.text(r.x + 13, r.y + 7, 12, FONT_BOLD, rgb(235, 250, 255), label);
    } else {
        fb.rrect(r.x, r.y, r.w, r.h, 14, PANEL_HI, if hov { 230 } else { 160 });
        fb.rrect_stroke(r.x, r.y, r.w, r.h, 14, 1, if enabled { CYAN_DIM } else { TEXT_FAINT }, if hov { 200 } else { 110 });
        fb.text(r.x + 13, r.y + 7, 12, FONT_BOLD, if enabled { TEXT_DIM } else { TEXT_FAINT }, label);
    }
    if enabled {
        ui.hit(r, act);
    }
    w
}

/// Five-pointed star, filled or outlined.
pub fn star(fb: &mut Fb, cx: f32, cy: f32, r: f32, c: u32, filled: bool) {
    let mut pts = [(0f32, 0f32); 10];
    for (i, p) in pts.iter_mut().enumerate() {
        let a = -gfx::TAU / 4.0 + i as f32 * gfx::TAU / 10.0;
        let rr = if i % 2 == 0 { r } else { r * 0.42 };
        *p = (cx + rr * gfx::cos(a), cy + rr * gfx::sin(a));
    }
    if filled {
        let (x0, x1, y0, y1) = ((cx - r) as i32 - 1, (cx + r) as i32 + 1, (cy - r) as i32 - 1, (cy + r) as i32 + 1);
        for py in y0..=y1 {
            for px in x0..=x1 {
                let (fx, fy) = (px as f32 + 0.5, py as f32 + 0.5);
                let mut inside = false;
                let mut j = 9;
                for i in 0..10 {
                    let ((xi, yi), (xj, yj)) = (pts[i], pts[j]);
                    if (yi > fy) != (yj > fy) && fx < (xj - xi) * (fy - yi) / (yj - yi) + xi {
                        inside = !inside;
                    }
                    j = i;
                }
                if inside {
                    fb.blend_px(px, py, c, 255);
                }
            }
        }
    }
    for i in 0..10 {
        let (a, b) = (pts[i], pts[(i + 1) % 10]);
        fb.line(a.0, a.1, b.0, b.1, 1.2, c, 255, false);
    }
}

/// Round star toggle next to an input; filled when the field holds a favorite.
pub fn star_button(ui: &mut Ui, r: Rect, on: bool, act: Act) {
    let hov = ui.hovered(&r);
    let fb = &mut ui.fb;
    fb.rrect(r.x, r.y, r.w, r.h, 14, if on { rgb(70, 56, 10) } else { PANEL_HI }, if hov { 235 } else { 170 });
    fb.rrect_stroke(r.x, r.y, r.w, r.h, 14, 1, if on { YELLOW } else { CYAN_DIM }, if hov { 230 } else { 130 });
    star(fb, (r.x + r.w / 2) as f32, (r.y + r.h / 2) as f32 + 0.5, 8.0, if on { YELLOW } else { TEXT_DIM }, on);
    ui.hit(r, act);
}

fn book_label(text: &str) -> String {
    const MAX: usize = 26;
    if text.chars().count() <= MAX {
        String::from(text)
    } else {
        let mut s: String = text.chars().take(MAX - 1).collect();
        s.push('…');
        s
    }
}
pub fn book_chip_width(text: &str, fav: bool) -> i32 {
    Fb::text_w(&book_label(text), 12, FONT_BOLD) + 26 + if fav { 14 } else { 0 }
}
/// Chip for a favorite (with star) or a history entry; returns its width.
pub fn book_chip(ui: &mut Ui, x: i32, y: i32, text: &str, fav: bool, active: bool, act: Act) -> i32 {
    let label = book_label(text);
    let w = book_chip_width(text, fav);
    let r = Rect::new(x, y, w, 28);
    let hov = ui.hovered(&r);
    let fb = &mut ui.fb;
    if active {
        fb.rrect_glow(r.x, r.y, r.w, r.h, 14, 5, CYAN, 90);
        fb.rrect(r.x, r.y, r.w, r.h, 14, rgb(14, 90, 140), 230);
        fb.rrect_stroke(r.x, r.y, r.w, r.h, 14, 1, CYAN, 220);
    } else {
        fb.rrect(r.x, r.y, r.w, r.h, 14, PANEL_HI, if hov { 230 } else { 160 });
        fb.rrect_stroke(r.x, r.y, r.w, r.h, 14, 1, if fav { YELLOW } else { CYAN_DIM }, if hov { 200 } else { 110 });
    }
    let mut tx = r.x + 13;
    if fav {
        star(fb, (r.x + 15) as f32, (r.y + 14) as f32 + 0.5, 4.6, YELLOW, true);
        tx += 14;
    }
    fb.text(tx, r.y + 7, 12, FONT_BOLD, if active { rgb(235, 250, 255) } else { TEXT_DIM }, &label);
    ui.hit(r, act);
    w
}

/// Text beside a frame in a state colour: the frame already shows the state.
fn state_text(color: u32) -> u32 {
    match color {
        RED | ORANGE | YELLOW | GREEN => TEXT,
        _ => color,
    }
}

/// Small colored pill label; returns width.
pub fn pill(fb: &mut Fb, x: i32, y: i32, label: &str, color: u32) -> i32 {
    let w = Fb::text_w(label, 11, FONT_BOLD) + 16;
    fb.rrect(x, y, w, 20, 10, color, 40);
    fb.rrect_stroke(x, y, w, 20, 10, 1, color, 150);
    fb.text(x + 8, y + 4, 11, FONT_BOLD, state_text(color), label);
    w
}

/// Frame for an embedded text field (the real TextField sits on top).
pub fn field_frame(ui: &mut Ui, r: Rect, label: &str, focused: bool) {
    let fb = &mut ui.fb;
    if !label.is_empty() {
        fb.text(r.x + 4, r.y - 18, 11, FONT_BOLD, TEXT_FAINT, label);
    }
    if focused {
        fb.rrect_glow(r.x, r.y, r.w, r.h, 10, 6, CYAN, 80);
    }
    fb.rrect(r.x, r.y, r.w, r.h, 10, rgb(3, 14, 28), 235);
    fb.rrect_stroke(r.x, r.y, r.w, r.h, 10, 1, if focused { CYAN } else { CYAN_DIM }, if focused { 230 } else { 140 });
}

pub fn stat_tile(ui: &mut Ui, r: Rect, label: &str, value: &str, color: u32, sub: &str) {
    let fb = &mut ui.fb;
    fb.rrect(r.x, r.y, r.w, r.h, 12, PANEL, 200);
    fb.rrect_stroke(r.x, r.y, r.w, r.h, 12, 1, color, 60);
    fb.glow(r.x as f32 + r.w as f32 - 18.0, r.y as f32 + 18.0, 34.0, color, 0.12);
    fb.text(r.x + 14, r.y + 12, 11, FONT_BOLD, TEXT_FAINT, label);
    // Shrink the value before truncating it, so narrow tiles stay readable.
    let max_w = r.w - 24;
    let mut size = 22u16;
    while size > 14 && Fb::text_w(value, size, FONT_BOLD) > max_w {
        size -= 2;
    }
    let dy = (22 - size as i32) / 2;
    fb.text_fit(r.x + 14, r.y + 30 + dy, size, FONT_BOLD, state_text(color), value, max_w);
    if !sub.is_empty() {
        fb.text_fit(r.x + 14, r.y + r.h - 22, 11, FONT_REG, TEXT_DIM, sub, r.w - 24);
    }
}

/// Latency sparkline; samples in µs, u32::MAX = loss.
pub fn sparkline(fb: &mut Fb, r: Rect, samples: &[u32], color: u32) {
    if samples.len() < 2 {
        return;
    }
    let max = samples.iter().copied().filter(|&s| s != u32::MAX).max().unwrap_or(1).max(1000) as f32;
    let n = samples.len();
    let step = r.w as f32 / (n - 1) as f32;
    let mut prev: Option<(f32, f32)> = None;
    for (i, &s) in samples.iter().enumerate() {
        let x = r.x as f32 + i as f32 * step;
        if s == u32::MAX {
            fb.blend_rect(x as i32, r.y, 2, r.h, RED, 120);
            prev = None;
            continue;
        }
        let y = r.y as f32 + r.h as f32 - (s as f32 / max) * (r.h as f32 - 2.0) - 1.0;
        // Area fill below the line.
        let col_h = r.y + r.h - y as i32;
        fb.blend_rect(x as i32, y as i32, step.max(1.0) as i32 + 1, col_h, color, 22);
        if let Some((px, py)) = prev {
            fb.line(px, py, x, y, 1.6, color, 230, false);
        }
        prev = Some((x, y));
    }
}

// ── Icons ───────────────────────────────────────────────────────────────────

/// Navigation icons in the order of the application's page list.
pub fn nav_icon(fb: &mut Fb, which: usize, cx: f32, cy: f32, c: u32, t: f32) {
    match which {
        0 => {
            fb.ring(cx, cy, 9.0, 1.6, c, 230);
            fb.ring(cx, cy, 4.5, 1.2, c, 160);
            let a = t * 2.5;
            fb.line(cx, cy, cx + 9.0 * gfx::cos(a), cy + 9.0 * gfx::sin(a), 1.6, c, 255, false);
        }
        1 => {
            fb.rrect_stroke(cx as i32 - 9, cy as i32 - 6, 18, 13, 3, 2, c, 230);
            for i in 0..3 {
                fb.blend_rect(cx as i32 - 6 + i * 5, cy as i32 - 2, 2, 5, c, 255);
            }
            fb.blend_rect(cx as i32 - 3, cy as i32 + 7, 6, 3, c, 255);
        }
        2 => {
            let pts = [(-10.0, 1.0), (-5.0, 1.0), (-2.0, -7.0), (2.0, 8.0), (5.0, -2.0), (10.0, -2.0)];
            for w in pts.windows(2) {
                fb.line(cx + w[0].0, cy + w[0].1, cx + w[1].0, cy + w[1].1, 1.8, c, 255, false);
            }
        }
        3 => {
            fb.disc(cx - 8.0, cy + 6.0, 2.6, c, 255);
            fb.disc(cx, cy - 4.0, 2.6, c, 255);
            fb.disc(cx + 8.0, cy + 4.0, 2.6, c, 255);
            fb.line(cx - 8.0, cy + 6.0, cx, cy - 4.0, 1.4, c, 200, false);
            fb.line(cx, cy - 4.0, cx + 8.0, cy + 4.0, 1.4, c, 200, false);
        }
        4 => {
            fb.ring(cx, cy, 9.0, 1.6, c, 230);
            fb.line(cx - 9.0, cy, cx + 9.0, cy, 1.2, c, 170, false);
            let w = 4.0 + 3.0 * abs_sin(t);
            fb.line(cx, cy - 9.0, cx, cy + 9.0, 1.2, c, 170, false);
            fb.ring(cx, cy, w, 1.0, c, 120);
        }
        6 => {
            // Medical cross on a circular badge: network health.
            fb.ring(cx, cy, 9.0, 1.6, c, 230);
            fb.line(cx - 4.0, cy, cx + 4.0, cy, 2.0, c, 255, false);
            fb.line(cx, cy - 4.0, cx, cy + 4.0, 2.0, c, 255, false);
        }
        7 => {
            // Chip with pins: the device monitor.
            fb.rrect_stroke(cx as i32 - 7, cy as i32 - 7, 14, 14, 2, 2, c, 230);
            fb.rrect_stroke(cx as i32 - 3, cy as i32 - 3, 6, 6, 1, 1, c, 180);
            for i in 0..3 {
                let o = -4.0 + 4.0 * i as f32;
                fb.line(cx + o, cy - 7.0, cx + o, cy - 10.0, 1.4, c, 220, false);
                fb.line(cx + o, cy + 7.0, cx + o, cy + 10.0, 1.4, c, 220, false);
                fb.line(cx - 7.0, cy + o, cx - 10.0, cy + o, 1.4, c, 220, false);
                fb.line(cx + 7.0, cy + o, cx + 10.0, cy + o, 1.4, c, 220, false);
            }
        }
        8 => {
            // Two drive bays with status lights: network storage.
            for dy in [-9, 1] {
                fb.rrect_stroke(cx as i32 - 10, cy as i32 + dy, 20, 8, 2, 2, c, 230);
                fb.line(cx - 6.0, cy + dy as f32 + 4.0, cx, cy + dy as f32 + 4.0, 1.4, c, 200, false);
                fb.disc(cx + 6.0, cy + dy as f32 + 4.0, 1.2, c, 255);
            }
        }
        9 => {
            // Speedometer with scale marks and needle.
            fb.arc(cx, cy + 2.0, 9.0, 1.6, 0.75 * gfx::PI, 1.5 * gfx::PI, c, 230, false);
            for angle in [gfx::PI, 1.5 * gfx::PI, 2.0 * gfx::PI] {
                let (dx, dy) = (gfx::cos(angle), gfx::sin(angle));
                fb.line(cx + 6.0 * dx, cy + 2.0 + 6.0 * dy,
                    cx + 8.0 * dx, cy + 2.0 + 8.0 * dy, 1.2, c, 185, false);
            }
            fb.line(cx, cy + 2.0, cx + 5.0, cy - 3.0, 1.8, c, 255, false);
            fb.disc(cx, cy + 2.0, 1.8, c, 255);
        }
        10 => {
            // Open-ended wrench: diagnostic tools.
            let pts = [
                (2.0, -9.0), (5.0, -9.0), (2.0, -6.0), (5.0, -3.0),
                (9.0, -7.0), (9.0, -3.0), (6.0, 0.0), (2.0, 1.0),
                (-6.0, 9.0), (-9.0, 9.0), (-9.0, 6.0), (-1.0, -2.0),
                (0.0, -6.0), (2.0, -9.0),
            ];
            for w in pts.windows(2) {
                fb.line(cx + w[0].0, cy + w[0].1,
                    cx + w[1].0, cy + w[1].1, 1.6, c, 230, false);
            }
        }
        11 => {
            // Shield with check mark: security.
            let pts = [
                (0.0, -10.0), (8.0, -7.0), (8.0, 1.0), (5.0, 6.0),
                (0.0, 10.0), (-5.0, 6.0), (-8.0, 1.0), (-8.0, -7.0),
                (0.0, -10.0),
            ];
            for w in pts.windows(2) {
                fb.line(cx + w[0].0, cy + w[0].1,
                    cx + w[1].0, cy + w[1].1, 1.6, c, 230, false);
            }
            fb.line(cx - 4.0, cy, cx - 1.0, cy + 3.0, 1.6, c, 255, false);
            fb.line(cx - 1.0, cy + 3.0, cx + 4.0, cy - 3.0, 1.6, c, 255, false);
        }
        _ => {
            fb.rrect_stroke(cx as i32 - 4, cy as i32 - 10, 8, 7, 2, 2, c, 230);
            fb.rrect_stroke(cx as i32 - 11, cy as i32 + 3, 8, 7, 2, 2, c, 230);
            fb.rrect_stroke(cx as i32 + 3, cy as i32 + 3, 8, 7, 2, 2, c, 230);
            fb.line(cx, cy - 3.0, cx, cy, 1.4, c, 200, false);
            fb.line(cx - 7.0, cy, cx + 7.0, cy, 1.4, c, 200, false);
            fb.line(cx - 7.0, cy, cx - 7.0, cy + 3.0, 1.4, c, 200, false);
            fb.line(cx + 7.0, cy, cx + 7.0, cy + 3.0, 1.4, c, 200, false);
        }
    }
}

fn abs_sin(t: f32) -> f32 {
    gfx::abs(gfx::sin(t))
}

/// Small device glyph (about 20x20) centered at (cx, cy).
pub fn device_icon(fb: &mut Fb, kind: Kind, cx: f32, cy: f32, c: u32) {
    let (x, y) = (cx as i32, cy as i32);
    match kind {
        Kind::Router => {
            fb.rrect_stroke(x - 10, y - 1, 20, 9, 3, 2, c, 240);
            fb.line(cx - 6.0, cy - 1.0, cx - 9.0, cy - 9.0, 1.6, c, 240, false);
            fb.line(cx + 6.0, cy - 1.0, cx + 9.0, cy - 9.0, 1.6, c, 240, false);
            fb.disc(cx - 4.0, cy + 3.5, 1.3, c, 255);
            fb.disc(cx, cy + 3.5, 1.3, c, 255);
        }
        Kind::Computer | Kind::Windows | Kind::Apple | Kind::ThisDevice => {
            fb.rrect_stroke(x - 10, y - 8, 20, 13, 2, 2, c, 240);
            fb.blend_rect(x - 1, y + 5, 2, 3, c, 240);
            fb.blend_rect(x - 5, y + 8, 10, 2, c, 240);
            if kind == Kind::ThisDevice {
                fb.disc(cx, cy - 1.5, 2.5, c, 255);
            }
        }
        Kind::Phone => {
            fb.rrect_stroke(x - 6, y - 10, 12, 20, 3, 2, c, 240);
            fb.disc(cx, cy + 6.0, 1.3, c, 255);
        }
        Kind::Printer => {
            fb.rrect_stroke(x - 10, y - 3, 20, 10, 2, 2, c, 240);
            fb.rrect_stroke(x - 6, y - 9, 12, 7, 1, 2, c, 200);
            fb.blend_rect(x - 5, y + 7, 10, 3, c, 200);
        }
        Kind::Server | Kind::Nas => {
            for i in 0..3 {
                fb.rrect_stroke(x - 9, y - 10 + i * 7, 18, 6, 2, 1, c, 240);
                fb.disc(cx + 5.0, cy - 7.0 + i as f32 * 7.0, 1.0, c, 255);
            }
        }
        Kind::Tv => {
            fb.rrect_stroke(x - 11, y - 8, 22, 14, 2, 2, c, 240);
            fb.line(cx - 4.0, cy + 6.0, cx - 7.0, cy + 10.0, 1.4, c, 220, false);
            fb.line(cx + 4.0, cy + 6.0, cx + 7.0, cy + 10.0, 1.4, c, 220, false);
        }
        Kind::Speaker => {
            fb.rrect_stroke(x - 7, y - 10, 14, 20, 3, 2, c, 240);
            fb.ring(cx, cy + 3.0, 3.5, 1.5, c, 240);
            fb.disc(cx, cy - 5.0, 1.4, c, 255);
        }
        Kind::Camera => {
            fb.rrect_stroke(x - 10, y - 6, 15, 12, 3, 2, c, 240);
            fb.ring(cx - 2.5, cy, 3.2, 1.5, c, 240);
            fb.line(cx + 5.0, cy - 3.0, cx + 10.0, cy - 6.0, 1.5, c, 240, false);
            fb.line(cx + 5.0, cy + 3.0, cx + 10.0, cy + 6.0, 1.5, c, 240, false);
        }
        Kind::Iot => {
            fb.ring(cx, cy - 3.0, 6.5, 1.8, c, 240);
            fb.blend_rect(x - 3, y + 5, 6, 2, c, 240);
            fb.blend_rect(x - 2, y + 8, 4, 2, c, 240);
        }
        Kind::Console => {
            fb.rrect_stroke(x - 11, y - 6, 22, 12, 6, 2, c, 240);
            fb.blend_rect(x - 7, y - 1, 5, 2, c, 255);
            fb.blend_rect(x - 5, y - 3, 2, 6, c, 255);
            fb.disc(cx + 5.0, cy - 1.0, 1.3, c, 255);
            fb.disc(cx + 7.5, cy + 1.5, 1.3, c, 255);
        }
        Kind::Virtual => {
            fb.rrect_stroke(x - 9, y - 5, 13, 13, 2, 2, c, 240);
            fb.rrect_stroke(x - 4, y - 10, 13, 13, 2, 1, c, 160);
        }
        Kind::Unknown => {
            fb.ring(cx, cy, 8.5, 1.6, c, 200);
            fb.text(x - 3, y - 8, 13, FONT_BOLD, c, "?");
        }
    }
}

// ── Sorting ─────────────────────────────────────────────────────────────────

/// Sortable lists (index into `App::sorts`).
pub const SORT_DEVICES: u8 = 0;
pub const SORT_PORTS: u8 = 1;
pub const SORT_HOPS: u8 = 2;
pub const SORT_DNS: u8 = 3;
pub const SORT_HOSTS: u8 = 4;
pub const SORT_CONNS: u8 = 5;
pub const SORT_LISTS: usize = 6;
/// Column key for "not sortable" / "natural order".
pub const NO_SORT: u8 = 0xFF;

/// Sort state of one list: column key (`NO_SORT` = natural order) and direction.
#[derive(Clone, Copy, PartialEq)]
pub struct Sort {
    pub col: u8,
    pub desc: bool,
}

impl Sort {
    pub const NONE: Sort = Sort { col: NO_SORT, desc: false };

    pub fn active(&self) -> bool {
        self.col != NO_SORT
    }

    /// Header click: new column → ascending, then descending, then natural order.
    pub fn clicked(self, col: u8) -> Sort {
        if self.col != col {
            Sort { col, desc: false }
        } else if !self.desc {
            Sort { col, desc: true }
        } else {
            Sort::NONE
        }
    }
}

/// Stable sort of rows already in natural order. Rows whose value is
/// `missing` for the column always go last, whatever the direction.
pub fn apply_sort<T>(rows: &mut [T], s: Sort, missing: impl Fn(&T, u8) -> bool, cmp: impl Fn(&T, &T, u8) -> Ordering) {
    if !s.active() {
        return;
    }
    rows.sort_by(|a, b| {
        let (ma, mb) = (missing(a, s.col), missing(b, s.col));
        if ma || mb {
            return ma.cmp(&mb);
        }
        let o = cmp(a, b, s.col);
        if s.desc { o.reverse() } else { o }
    });
}

/// Case-insensitive string order.
pub fn cmp_ci(a: &str, b: &str) -> Ordering {
    a.bytes().map(|c| c.to_ascii_lowercase()).cmp(b.bytes().map(|c| c.to_ascii_lowercase()))
}

/// Small up/down chevron next to the active sort column.
fn sort_arrow(fb: &mut Fb, x: i32, y: i32, desc: bool, c: u32) {
    let (x, y) = (x as f32, y as f32 + 6.0);
    let (tip, base) = if desc { (y + 2.5, y - 1.5) } else { (y - 2.5, y + 1.5) };
    fb.line(x, base, x + 3.5, tip, 1.4, c, 230, false);
    fb.line(x + 3.5, tip, x + 7.0, base, 1.4, c, 230, false);
}

/// Static table headings for lists without interactive sorting.
pub fn table_header(fb: &mut Fb, x: i32, y: i32, cols: &[(&str, i32)]) {
    let mut x = x;
    for &(label, width) in cols {
        fb.text_fit(x, y, 11, FONT_BOLD, TEXT_FAINT, label, (width - 6).max(0));
        x += width;
    }
}

/// Table column header; columns with a key other than `NO_SORT` are
/// clickable and show the current sort direction.
pub fn sort_header(ui: &mut Ui, x: i32, y: i32, cols: &[(&str, i32, u8)], list: u8, s: Sort) {
    let mut cx = x;
    for &(label, w, key) in cols {
        if key == NO_SORT || label.is_empty() {
            ui.fb.text(cx, y, 11, FONT_BOLD, TEXT_FAINT, label);
        } else {
            let lw = Fb::text_w(label, 11, FONT_BOLD);
            let r = Rect::new(cx - 4, y - 4, (lw + 20).min(w), 20);
            let on = s.col == key;
            let c = if on { CYAN } else if ui.hovered(&r) { TEXT_DIM } else { TEXT_FAINT };
            ui.fb.text(cx, y, 11, FONT_BOLD, c, label);
            if on {
                sort_arrow(&mut ui.fb, cx + lw + 5, y, s.desc, CYAN);
            }
            ui.hit(r, Act::Sort(list, key));
        }
        cx += w;
    }
}

/// Sort switches for lists without column headers, laid out right-aligned
/// so they end at `right`. Returns the left edge of the chips.
pub fn sort_chips(ui: &mut Ui, right: i32, y: i32, opts: &[(&str, u8)], list: u8, s: Sort) -> i32 {
    let mut x = right;
    for &(label, key) in opts.iter().rev() {
        let lw = Fb::text_w(label, 11, FONT_BOLD);
        let on = s.col == key;
        let w = lw + if on { 12 } else { 0 };
        x -= w;
        let r = Rect::new(x - 4, y - 4, w + 8, 20);
        let c = if on { CYAN } else if ui.hovered(&r) { TEXT_DIM } else { TEXT_FAINT };
        ui.fb.text(x, y, 11, FONT_BOLD, c, label);
        if on {
            sort_arrow(&mut ui.fb, x + lw + 5, y, s.desc, CYAN);
        }
        ui.hit(r, Act::Sort(list, key));
        x -= 12;
    }
    x + 12
}

/// Draw a vertical scrollbar for a list.
pub fn scrollbar(fb: &mut Fb, r: Rect, total: usize, visible: usize, offset: usize) {
    if total <= visible || r.h < 20 {
        return;
    }
    fb.rrect(r.x, r.y, 4, r.h, 2, CYAN_DIM, 40);
    let th = ((visible as f32 / total as f32) * r.h as f32).max(18.0) as i32;
    let ty = r.y + ((offset as f32 / (total - visible) as f32) * (r.h - th) as f32) as i32;
    fb.rrect(r.x, ty, 4, th, 2, CYAN, 170);
}

pub fn label_value(fb: &mut Fb, x: i32, y: i32, w: i32, label: &str, value: &str, vc: u32) {
    fb.text(x, y, 11, FONT_BOLD, TEXT_FAINT, label);
    fb.text_fit(x, y + 15, 14, FONT_REG, vc, value, w);
}

pub fn spinner(fb: &mut Fb, cx: f32, cy: f32, r: f32, t: f32, c: u32) {
    let a = t * 5.0;
    fb.arc(cx, cy, r, 2.5, a, 4.0, c, 230, false);
    fb.glow(cx + r * gfx::cos(a + 4.0), cy + r * gfx::sin(a + 4.0), 8.0, c, 0.5);
}

/// Formats a String helper used by pages for empty values.
/// Hover card near the cursor, kept inside `bounds`. Lines: (text, colour, size, font).
pub fn tooltip(fb: &mut Fb, mx: i32, my: i32, bounds: Rect, lines: &[(String, u32, u16, u32)]) {
    if lines.is_empty() {
        return;
    }
    let max_h = (bounds.h - 12).max(0);
    let mut used = 18;
    let mut count = 0;
    let mut w = 0;
    for (s, _, size, font) in lines {
        if used + *size as i32 + 7 > max_h {
            break;
        }
        used += *size as i32 + 7;
        count += 1;
        w = w.max(Fb::text_w(s, *size, *font) + *size as i32 * 3 / 2);
    }
    if count == 0 {
        return;
    }
    let lines = &lines[..count];
    let w = (w + 28).clamp(160, 380).min((bounds.w - 12).max(40));
    let h = used;
    let mut x = mx + 18;
    let mut y = my + 14;
    if x + w > bounds.right() - 6 {
        x = mx - 18 - w;
    }
    if y + h > bounds.bottom() - 6 {
        y = bounds.bottom() - 6 - h;
    }
    x = x.max(bounds.x + 6);
    y = y.max(bounds.y + 6);
    fb.cover_texts(x, y, w, h);
    fb.rrect_glow(x, y, w, h, 12, 8, CYAN, 60);
    fb.rrect(x, y, w, h, 12, crate::gfx::rgb(4, 18, 36), 255);
    fb.rrect_stroke(x, y, w, h, 12, 1, CYAN, 150);
    let mut ly = y + 10;
    for (s, c, size, font) in lines {
        fb.text_fit(x + 14, ly, *size, *font, *c, s, w - 28);
        ly += *size as i32 + 7;
    }
}

pub fn or_dash(s: &str) -> String {
    if s.is_empty() { String::from("—") } else { String::from(s) }
}
