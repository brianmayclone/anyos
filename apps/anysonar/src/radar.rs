//! The sonar display: a bezel with compass ticks, a polar grid, a rotating
//! sweep with an afterglow trail, and device blips placed by response time
//! ("distance") that light up as the beam passes over them.

use crate::gfx::{self, rgb, Fb, FONT_BOLD, FONT_REG};
use crate::names::Kind;
use crate::scan::Device;
use crate::ui::{self, Act, Rect, Ui};
use anyos_std::{format, Vec};

const ANG_N: u32 = 4096;
const TRAIL: u32 = 760; // ~67 degrees of afterglow
const SWEEP_PERIOD: f32 = 4.0; // seconds per revolution

pub struct Radar {
    size: i32,
    /// Static face + bezel, premultiplied against black; coverage in alpha.
    layer: Vec<u32>,
    /// Polar angle per pixel (0..ANG_N), u16::MAX outside the face.
    angle: Vec<u16>,
    trail: Vec<u8>,
    face_r: f32,
    /// User view: zoom into the inner latency bands, rotation of the blips.
    pub zoom: f32,
    pub rot: f32,
    /// Face of the last frame: centre and radius (input routing).
    face: Option<(f32, f32, f32)>,
    /// Drag in progress: last cursor angle, start point, moved.
    drag: Option<(f32, i32, i32, bool)>,
    /// Device under the cursor (last frame).
    pub hover: Option<core::net::IpAddr>,
}

/// Latency bands: (upper bound µs, inner fraction, outer fraction, label).
const BANDS: [(u32, f32, f32, &str); 5] = [
    (1_000, 0.18, 0.36, "<1 ms"),
    (5_000, 0.38, 0.54, "5 ms"),
    (20_000, 0.56, 0.70, "20 ms"),
    (100_000, 0.72, 0.84, "100 ms"),
    (u32::MAX, 0.86, 0.96, "slow"),
];

fn hash(ip: &[u8]) -> u32 {
    let mut h = 2166136261u32;
    for &b in ip {
        h ^= b as u32;
        h = h.wrapping_mul(16777619);
    }
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^ (h >> 12)
}

/// Polar placement of a device: (angle radians, radius fraction).
pub fn placement(d: &Device) -> (f32, f32) {
    if d.is_self {
        return (0.0, 0.0);
    }
    let h = hash(d.device_id.as_bytes());
    let ang = (h % 3600) as f32 / 3600.0 * gfx::TAU;
    let rtt = if d.rtt_us == u32::MAX { u32::MAX - 1 } else { d.rtt_us };
    let band = BANDS.iter().find(|b| rtt < b.0).unwrap_or(&BANDS[4]);
    let jitter = ((h >> 12) % 1000) as f32 / 1000.0;
    (ang, band.1 + (band.2 - band.1) * jitter)
}

impl Radar {
    pub fn new() -> Self {
        let mut trail = Vec::with_capacity(TRAIL as usize);
        for i in 0..TRAIL {
            let f = 1.0 - i as f32 / TRAIL as f32;
            trail.push((f * f * 120.0) as u8);
        }
        Radar { size: 0, layer: Vec::new(), angle: Vec::new(), trail, face_r: 0.0, zoom: 1.0, rot: 0.0, face: None, drag: None, hover: None }
    }

    // ── Input: drag rotates, wheel zooms toward the centre ("Du") ──────────

    pub fn contains(&self, x: i32, y: i32) -> bool {
        self.face.map(|(cx, cy, r)| {
            let (dx, dy) = (x as f32 - cx, y as f32 - cy);
            dx * dx + dy * dy <= (r + 16.0) * (r + 16.0)
        }).unwrap_or(false)
    }

    pub fn forget_rect(&mut self) {
        self.face = None;
    }

    pub fn mouse_down(&mut self, x: i32, y: i32) -> bool {
        let Some((cx, cy, _)) = self.face else { return false };
        if !self.contains(x, y) {
            return false;
        }
        self.drag = Some((gfx::atan2(y as f32 - cy, x as f32 - cx), x, y, false));
        true
    }

    pub fn mouse_move(&mut self, x: i32, y: i32) {
        let (Some((last, sx, sy, mut moved)), Some((cx, cy, _))) = (self.drag, self.face) else { return };
        if (x - sx).abs() + (y - sy).abs() > 4 {
            moved = true;
        }
        let a = gfx::atan2(y as f32 - cy, x as f32 - cx);
        let mut d = a - last;
        while d > gfx::PI {
            d -= gfx::TAU;
        }
        while d < -gfx::PI {
            d += gfx::TAU;
        }
        if moved {
            self.rot = (self.rot + d) % gfx::TAU;
        }
        self.drag = Some((a, sx, sy, moved));
    }

    pub fn mouse_up(&mut self) {
        self.drag = None;
    }

    pub fn wheel(&mut self, dz: i32) {
        if dz > 0 {
            self.zoom_by(1.25);
        } else if dz < 0 {
            self.zoom_by(0.8);
        }
    }

    pub fn zoom_by(&mut self, f: f32) {
        self.zoom = (self.zoom * f).clamp(1.0, 6.0);
    }

    pub fn reset_view(&mut self) {
        self.zoom = 1.0;
        self.rot = 0.0;
    }

    fn build(&mut self, size: i32) {
        self.size = size;
        let s = size as f32;
        let c = s / 2.0;
        let face_r = c - 46.0;
        self.face_r = face_r;
        let mut fb = Fb::new();
        fb.resize(size, size);
        fb.px.fill(0);
        // Bezel: outer glossy ring, dark gap, inner rim.
        let mut alpha = alloc::vec![0u8; (size * size) as usize];
        for y in 0..size {
            for x in 0..size {
                let dx = x as f32 + 0.5 - c;
                let dy = y as f32 + 0.5 - c;
                let d = gfx::sqrt(dx * dx + dy * dy);
                let i = (y * size + x) as usize;
                let mut col = 0u32;
                let mut cov = 0.0f32;
                if d <= face_r + 0.5 {
                    // Face: radial gradient.
                    let t = d / face_r;
                    col = gfx::mix(rgb(14, 62, 110), rgb(3, 16, 34), t * t);
                    cov = gfx::clamp01(face_r + 0.5 - d);
                } else if d < face_r + 6.0 {
                    col = rgb(2, 8, 18);
                    cov = 1.0;
                } else if d < face_r + 16.0 {
                    // Glossy bezel, lighter at the top-left.
                    let ang = gfx::atan2(dy, dx);
                    let light = 0.55 + 0.45 * gfx::cos(ang + 2.3);
                    let edge = (d - face_r - 6.0) / 10.0;
                    col = gfx::mix(rgb(40, 110, 170), rgb(170, 225, 250), light * (1.0 - edge * 0.5));
                    cov = gfx::clamp01(face_r + 16.5 - d);
                }
                if cov > 0.0 {
                    alpha[i] = (cov * 255.0) as u8;
                    fb.px[i] = col;
                }
            }
        }
        // Polar grid on the face.
        fb.set_clip(0, 0, size, size);
        for k in 1..=5 {
            let r = face_r * k as f32 / 5.0;
            fb.ring(c, c, r, if k == 5 { 1.4 } else { 1.0 }, rgb(70, 170, 240), if k == 5 { 150 } else { 90 });
        }
        for k in 1..=4 {
            let r = face_r * (k as f32 - 0.5) / 5.0 + face_r * 0.1;
            fb.ring(c, c, r, 0.8, rgb(50, 130, 200), 35);
        }
        for deg in (0..360).step_by(15) {
            let a = deg as f32 / 360.0 * gfx::TAU;
            let strong = deg % 45 == 0;
            fb.line(c, c, c + face_r * gfx::cos(a), c + face_r * gfx::sin(a), 1.0, rgb(70, 170, 240), if strong { 90 } else { 45 }, false);
        }
        // Bezel ticks and cardinal markers (0° = north, clockwise).
        for deg in (0..360).step_by(5) {
            let a = (deg as f32 - 90.0) / 360.0 * gfx::TAU;
            let long = deg % 10 == 0;
            let r0 = face_r + 7.0;
            let r1 = face_r + if long { 15.0 } else { 11.0 };
            fb.line(c + r0 * gfx::cos(a), c + r0 * gfx::sin(a), c + r1 * gfx::cos(a), c + r1 * gfx::sin(a), if long { 1.6 } else { 1.0 }, rgb(10, 40, 70), 230, false);
        }
        for q in 0..4 {
            let a = (q as f32 * 90.0 - 90.0) / 360.0 * gfx::TAU;
            let (ca, sa) = (gfx::cos(a), gfx::sin(a));
            let tip = face_r - 22.0;
            let base = face_r + 2.0;
            let (px, py) = (-sa, ca);
            for i in 0..=24 {
                let f = i as f32 / 24.0;
                let rr = base + (tip - base) * f;
                let half = 7.0 * (1.0 - f);
                fb.line(c + rr * ca - px * half, c + rr * sa - py * half, c + rr * ca + px * half, c + rr * sa + py * half, 1.5, rgb(90, 190, 245), 200, false);
            }
        }
        // Grid pixels were drawn opaque on transparent black: mark them visible.
        for i in 0..alpha.len() {
            if alpha[i] == 0 && fb.px[i] & 0x00FF_FFFF != 0 {
                alpha[i] = 255;
            }
            fb.px[i] = (fb.px[i] & 0x00FF_FFFF) | ((alpha[i] as u32) << 24);
        }
        self.layer = fb.px;
        // Angle map for the sweep.
        self.angle = alloc::vec![u16::MAX; (size * size) as usize];
        for y in 0..size {
            for x in 0..size {
                let dx = x as f32 + 0.5 - c;
                let dy = y as f32 + 0.5 - c;
                if dx * dx + dy * dy <= face_r * face_r {
                    let mut a = gfx::atan2(dy, dx);
                    if a < 0.0 {
                        a += gfx::TAU;
                    }
                    self.angle[(y * size + x) as usize] = ((a / gfx::TAU * ANG_N as f32) as u32 % ANG_N) as u16;
                }
            }
        }
    }

    /// Draw the radar into `r` (a square area). `selected` highlights a device.
    /// `linked`: device hovered elsewhere (the table), highlighted like a hover.
    pub fn draw(&mut self, ui: &mut Ui, r: Rect, devices: &[Device], selected: Option<core::net::IpAddr>, linked: Option<core::net::IpAddr>, scanning: bool) {
        let size = r.w.min(r.h).max(160);
        if size != self.size {
            self.build(size);
        }
        let ox = r.x + (r.w - size) / 2;
        let oy = r.y + (r.h - size) / 2;
        let t = ui.t;
        let fb = &mut ui.fb;
        let (left, top, right, bottom) = fb.clip;
        // Composite static layer.
        for y in 0..size {
            let fy = oy + y;
            if fy < top || fy >= bottom {
                continue;
            }
            for x in 0..size {
                let fx = ox + x;
                if fx < left || fx >= right {
                    continue;
                }
                let s = self.layer[(y * size + x) as usize];
                let a = s >> 24;
                if a == 0 {
                    continue;
                }
                let i = (fy * fb.w + fx) as usize;
                if a == 255 {
                    fb.px[i] = s | 0xFF00_0000;
                } else {
                    let d = fb.px[i];
                    let ia = 255 - a;
                    let rb = ((s & 0x00FF_00FF) * a + (d & 0x00FF_00FF) * ia) >> 8;
                    let g = ((s & 0x0000_FF00) * a + (d & 0x0000_FF00) * ia) >> 8;
                    fb.px[i] = 0xFF00_0000 | (rb & 0x00FF_00FF) | (g & 0x0000_FF00);
                }
            }
        }
        let c = size as f32 / 2.0;
        let (cx, cy) = (ox as f32 + c, oy as f32 + c);
        let face_r = self.face_r;
        self.face = Some((cx, cy, face_r));
        let zoom = self.zoom;
        let rot = self.rot;
        // Sweep (radar angle: radians clockwise from east, screen space).
        let sweep = (t / SWEEP_PERIOD) * gfx::TAU;
        let sweep_n = ((sweep / gfx::TAU * ANG_N as f32) as u32) % ANG_N;
        let tint = if scanning { rgb(80, 220, 255) } else { rgb(60, 170, 235) };
        for y in 0..size {
            let fy = oy + y;
            if fy < top || fy >= bottom {
                continue;
            }
            let row = (y * size) as usize;
            for x in 0..size {
                let a = self.angle[row + x as usize];
                if a == u16::MAX {
                    continue;
                }
                let delta = (sweep_n + ANG_N - a as u32) % ANG_N;
                if delta >= TRAIL {
                    continue;
                }
                let fx = ox + x;
                if fx < left || fx >= right {
                    continue;
                }
                let k = self.trail[delta as usize] as u32;
                let i = (fy * fb.w + fx) as usize;
                let d = fb.px[i];
                let rr = (((d >> 16) & 0xFF) + (((tint >> 16) & 0xFF) * k >> 8)).min(255);
                let gg = (((d >> 8) & 0xFF) + (((tint >> 8) & 0xFF) * k >> 8)).min(255);
                let bb = ((d & 0xFF) + ((tint & 0xFF) * k >> 8)).min(255);
                fb.px[i] = 0xFF00_0000 | (rr << 16) | (gg << 8) | bb;
            }
        }
        let (sc, ss) = (gfx::cos(sweep), gfx::sin(sweep));
        fb.glow_line(cx, cy, cx + face_r * sc, cy + face_r * ss, 2.0, rgb(190, 245, 255), 255);

        // Compass labels every 30 degrees.
        for deg in (0..360).step_by(30) {
            let a = (deg as f32 - 90.0) / 360.0 * gfx::TAU;
            let lr = face_r + 30.0;
            let s = format!("{:03}", deg);
            let tx = cx + lr * gfx::cos(a);
            let ty = cy + lr * gfx::sin(a);
            fb.text_center(tx as i32, ty as i32 - 7, 11, FONT_BOLD, rgb(150, 210, 245), &s);
        }
        // Band labels along the 45° spoke.
        let la = -gfx::PI / 4.0;
        for b in BANDS.iter().take(4) {
            let rr = face_r * b.2 * zoom + 2.0;
            if rr > face_r - 8.0 {
                break;
            }
            if zoom > 1.01 {
                fb.ring(cx, cy, rr - 2.0, 0.8, rgb(90, 160, 215), 70);
            }
            fb.text((cx + rr * gfx::cos(la)) as i32 + 4, (cy + rr * gfx::sin(la)) as i32 - 6, 10, FONT_REG, rgb(90, 160, 215), b.3);
        }

        // Center: this device.
        let pulse = (t * 0.8) % 1.0;
        fb.ring(cx, cy, 6.0 + pulse * 26.0, 1.5, rgb(120, 230, 255), ((1.0 - pulse) * 150.0) as u32);
        fb.glow(cx, cy, 16.0, rgb(120, 230, 255), 0.8);
        fb.disc(cx, cy, 3.5, rgb(230, 255, 255), 255);

        // Blips.
        let now = crate::util::now_ms();
        let mut hit_list = Vec::new();
        let mut labels = Vec::new();
        let mut hover: Option<(f32, core::net::IpAddr)> = None;
        let dragging = self.drag.map(|d| d.3).unwrap_or(false);
        for d in devices.iter().filter(|d| !d.is_self) {
            let (ang, rf) = placement(d);
            let ang = ang + rot;
            // Zoomed out of view: parked on the rim, dimmed.
            let outside = rf * zoom > 0.97;
            let rf = (rf * zoom).min(0.97);
            let bx = cx + face_r * rf * gfx::cos(ang);
            let by = cy + face_r * rf * gfx::sin(ang);
            // Brightness since the beam last passed.
            let mut since = sweep - ang;
            while since < 0.0 {
                since += gfx::TAU;
            }
            while since >= gfx::TAU {
                since -= gfx::TAU;
            }
            let lit = gfx::clamp01(1.0 - since / (gfx::TAU * 0.85));
            let col = if d.is_new {
                ui::YELLOW
            } else if !d.online {
                ui::TEXT_FAINT
            } else if d.kind == Kind::Router {
                rgb(120, 255, 200)
            } else {
                rgb(110, 225, 255)
            };
            let base = if d.online { 0.35 } else { 0.18 };
            let k = (base + lit * lit * 0.9) * if outside { 0.4 } else { 1.0 };
            fb.glow(bx, by, 10.0 + 10.0 * lit, col, k * 0.8);
            fb.disc(bx, by, 2.2 + 1.2 * lit, gfx::mix(col, rgb(255, 255, 255), lit * 0.7), (120.0 + 135.0 * k.min(1.0)) as u32);
            // New-device ripple.
            let age = now.wrapping_sub(d.first_seen);
            if age < 2500 {
                let p = age as f32 / 2500.0;
                fb.ring(bx, by, 4.0 + p * 34.0, 1.6, col, ((1.0 - p) * 220.0) as u32);
            }
            let is_sel = selected == Some(d.ip);
            let (hx, hy) = (ui.mx as f32 - bx, ui.my as f32 - by);
            let under = !dragging && hx.abs() < 12.0 && hy.abs() < 12.0;
            if under && hover.map(|(dd, _)| hx * hx + hy * hy < dd).unwrap_or(true) {
                hover = Some((hx * hx + hy * hy, d.ip));
            }
            let linked_here = linked == Some(d.ip);
            if (linked_here || under) && !is_sel {
                fb.ring(bx, by, 10.0, 1.4, rgb(255, 255, 255), 220);
                fb.ring(bx, by, 16.0 + 3.0 * gfx::sin(t * 6.0), 1.0, rgb(160, 235, 255), 150);
            }
            let hovered = under || linked_here;
            if is_sel {
                // Target lock rings like a tracked contact.
                let sp = (t * 1.2) % 1.0;
                fb.ring(bx, by, 9.0, 1.4, rgb(220, 255, 255), 230);
                fb.ring(bx, by, 14.0, 1.0, rgb(160, 235, 255), 170);
                fb.ring(bx, by, 14.0 + sp * 16.0, 1.2, rgb(160, 235, 255), ((1.0 - sp) * 200.0) as u32);
                let br = 22.0;
                for (sx, sy) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
                    fb.line(bx + sx * br, by + sy * br, bx + sx * (br - 7.0), by + sy * br, 1.4, rgb(200, 250, 255), 220, false);
                    fb.line(bx + sx * br, by + sy * br, bx + sx * br, by + sy * (br - 7.0), 1.4, rgb(200, 250, 255), 220, false);
                }
            }
            if is_sel || hovered || lit > 0.55 {
                let title = d.title();
                let label = if title.chars().count() > 20 { title.chars().take(19).collect::<anyos_std::String>() + "…" } else { title };
                let lc = if is_sel || hovered { rgb(235, 250, 255) } else { gfx::mix(rgb(70, 140, 190), rgb(200, 240, 255), lit) };
                let rtt = if is_sel || hovered { Some(crate::util::fmt_us(d.rtt_us)) } else { None };
                let prio = if is_sel { 3.0 } else if hovered { 2.0 } else { lit };
                labels.push((prio, bx as i32, by as i32, label, lc, rtt));
            }
            hit_list.push((Rect::new(bx as i32 - 12, by as i32 - 12, 24, 24), Act::SelectDevice(d.ip)));
        }
        self.hover = hover.map(|(_, ip)| ip);
        // Labels: most important first; a label that would overlap one
        // already placed tries the left side of its blip, else is skipped.
        labels.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(core::cmp::Ordering::Equal));
        let mut placed: Vec<Rect> = Vec::new();
        for (_, bx, by, label, lc, rtt) in labels {
            let w = Fb::text_w(&label, 11, FONT_BOLD).max(rtt.as_ref().map(|r| Fb::text_w(r, 10, FONT_REG)).unwrap_or(0));
            let h = if rtt.is_some() { 30 } else { 15 };
            let right = Rect::new(bx + 12, by - 16, w, h);
            let left = Rect::new(bx - 12 - w, by - 16, w, h);
            let overlaps = |r: &Rect| placed.iter().any(|p| r.x < p.right() && p.x < r.right() && r.y < p.bottom() && p.y < r.bottom());
            let Some(r) = [right, left].into_iter().find(|r| !overlaps(r)) else { continue };
            fb.text(r.x, r.y, 11, FONT_BOLD, lc, &label);
            if let Some(rt) = &rtt {
                fb.text(r.x, r.y + 14, 10, FONT_REG, rgb(140, 200, 235), rt);
            }
            placed.push(r);
        }
        for (rc, a) in hit_list {
            ui.hit(rc, a);
        }
    }
}

impl Radar {
    /// Detail card for the device under the cursor.
    pub fn draw_tooltip(&self, ui: &mut Ui, devices: &[Device], selected: Option<core::net::IpAddr>, bounds: Rect) {
        if self.drag.map(|d| d.3).unwrap_or(false) {
            return;
        }
        let Some(d) = self.hover.and_then(|ip| devices.iter().find(|d| d.ip == ip)) else { return };
        let mut lines: Vec<(anyos_std::String, u32, u16, u32)> = Vec::new();
        lines.push((d.title(), ui::TEXT, 14, FONT_BOLD));
        lines.push((d.address_label(), ui::CYAN, 13, crate::gfx::FONT_MONO));
        let state = if d.is_new { "NEW · not marked as known yet" } else if d.online { "online" } else { "offline" };
        lines.push((tr!("{} · {}", d.kind.label(), state), if d.is_new { ui::YELLOW } else if d.online { ui::GREEN } else { ui::TEXT_FAINT }, 12, FONT_REG));
        if !d.vendor.is_empty() {
            lines.push((tr!("Manufacturer: {}", d.vendor), ui::TEXT_DIM, 11, FONT_REG));
        }
        if d.mac != [0; 6] {
            lines.push((format!("MAC {}", crate::util::mac_str(&d.mac)), ui::TEXT_DIM, 11, crate::gfx::FONT_MONO));
        }
        if !d.name.is_empty() && !d.name_src.is_empty() {
            lines.push((tr!("Name via {}", d.name_src), ui::TEXT_FAINT, 11, FONT_REG));
        }
        if let Some(p) = &d.product {
            lines.push((tr!("Device: {} (about {} %)", p.name, p.confidence), ui::TEXT_DIM, 11, FONT_REG));
        }
        if let Some(o) = &d.os {
            lines.push((tr!("System: {} (about {} %)", o.label, o.confidence), ui::TEXT_DIM, 11, FONT_REG));
        }
        lines.push((
            if d.rtt_us == u32::MAX { anyos_std::String::from("No ping answer") } else { tr!("Response time {} · Loss {} %", crate::util::fmt_us(d.rtt_us), d.loss_pct()) },
            ui::latency_color(d.rtt_us),
            12,
            FONT_BOLD,
        ));
        if !d.ports.is_empty() {
            let list: Vec<anyos_std::String> = d.ports.iter().take(8).map(|p| {
                let n = crate::ports::service_name(*p, crate::ports::Proto::Tcp);
                if n.is_empty() { format!("{}", p) } else { tr!("{} {}", p, n) }
            }).collect();
            let more = if d.ports.len() > 8 { format!(" +{}", d.ports.len() - 8) } else { anyos_std::String::new() };
            lines.push((tr!("Ports: {}{}", list.join(", "), more), ui::TEAL, 11, FONT_REG));
        }
        if !d.last_date.is_empty() {
            lines.push((tr!("Last seen {}", anyos_std::i18n::stored_time(&d.last_date)), ui::TEXT_FAINT, 11, FONT_REG));
        }
        let hint = if selected == Some(d.ip) { "Double-click: port scan" } else { "Click: mark · Double-click: port scan" };
        lines.push((anyos_std::String::from(hint), ui::TEXT_FAINT, 11, FONT_REG));
        ui::tooltip(&mut ui.fb, ui.mx, ui.my, bounds, &lines);
    }
}

/// Small animated radar for the app logo.
pub fn mini(fb: &mut Fb, cx: f32, cy: f32, r: f32, t: f32) {
    fb.disc(cx, cy, r, rgb(6, 34, 66), 255);
    fb.ring(cx, cy, r, 2.0, rgb(140, 220, 250), 255);
    fb.ring(cx, cy, r * 0.55, 1.0, rgb(60, 160, 230), 160);
    let a = t * gfx::TAU / SWEEP_PERIOD;
    fb.arc(cx, cy, r * 0.5, r, a - 1.1, 1.1, rgb(60, 200, 255), 70, true);
    fb.line(cx, cy, cx + r * gfx::cos(a), cy + r * gfx::sin(a), 1.6, rgb(210, 250, 255), 255, false);
    fb.glow(cx + r * 0.45 * gfx::cos(1.0), cy + r * 0.45 * gfx::sin(1.0), 6.0, ui::CYAN, 0.8);
    fb.glow(cx, cy, r * 1.6, ui::CYAN, 0.12);
}
