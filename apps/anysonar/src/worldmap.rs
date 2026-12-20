//! Route map for the traceroute page: the countries a route passes, drawn
//! on an animated 3D globe or a flat 2D map in the anySonar HUD look
//! (dotted land, glowing coastlines, great-circle arcs with packets).
//!
//! Positions are country label points: the registered country of an
//! address, not where a router really stands.

use crate::geo;
use crate::geo_city::Src;
use crate::sea_cables::{self, Candidate};
use crate::map_camera::{Camera, leg_zoom};
use crate::geo_db::{Stop, World};
use crate::gfx::{self, rgb, Fb, FONT_BOLD, FONT_REG};
use crate::ui::{self, Rect};
use crate::util;
use anyos_std::{format, String, Vec};

const DEG: f32 = gfx::PI / 180.0;

type V3 = [f32; 3];

fn vec3(lon: f32, lat: f32) -> V3 {
    let (lo, la) = (lon * DEG, lat * DEG);
    let cl = gfx::cos(la);
    [cl * gfx::cos(lo), cl * gfx::sin(lo), gfx::sin(la)]
}

fn lonlat(v: V3) -> (f32, f32) {
    (gfx::atan2(v[1], v[0]) / DEG, gfx::atan2(v[2], gfx::sqrt(v[0] * v[0] + v[1] * v[1])) / DEG)
}

/// Wrap degrees into [-180, 180).
fn wrap(d: f32) -> f32 {
    let mut d = d;
    while d >= 180.0 {
        d -= 360.0;
    }
    while d < -180.0 {
        d += 360.0;
    }
    d
}

/// Great circle between two unit vectors.
struct Arc {
    a: V3,
    b: V3,
    omega: f32,
    inv_sin: f32,
}

impl Arc {
    fn new(a: V3, b: V3) -> Arc {
        let dot = a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
        let cx = a[1] * b[2] - a[2] * b[1];
        let cy = a[2] * b[0] - a[0] * b[2];
        let cz = a[0] * b[1] - a[1] * b[0];
        let s = gfx::sqrt(cx * cx + cy * cy + cz * cz);
        let omega = gfx::atan2(s, dot);
        Arc { a, b, omega, inv_sin: if s > 1e-5 { 1.0 / s } else { 0.0 } }
    }
    fn at(&self, t: f32) -> V3 {
        if self.inv_sin == 0.0 {
            return self.a;
        }
        let (ka, kb) = (gfx::sin((1.0 - t) * self.omega) * self.inv_sin, gfx::sin(t * self.omega) * self.inv_sin);
        [ka * self.a[0] + kb * self.b[0], ka * self.a[1] + kb * self.b[1], ka * self.a[2] + kb * self.b[2]]
    }
}

/// Smoothed camera plus geometry cached from the world data.
pub struct MapView {
    lon: f32,
    lat: f32,
    span: f32,
    spin: f32,
    ready: bool,
    last_ms: u32,
    /// Globe camera (smoothed separately: it also tours and sways).
    cam_lon: f32,
    cam_lat: f32,
    /// Land dots on a ~2° grid: unit vector, country index + 1.
    dots: Vec<(V3, u8)>,
    /// Coastline points as unit vectors (indexing as `World::coast`).
    coast: Vec<V3>,
    pub camera: Camera,
    /// Map area of the last frame (input routing).
    pub rect: Option<Rect>,
    /// Drag in progress: last cursor, start, moved.
    drag: Option<(i32, i32, i32, i32, bool)>,
    /// Stops drawn last frame: (stop index, x, y).
    pub marks: Vec<(usize, f32, f32)>,
    /// Stop under the cursor (index into the stops of the last frame).
    pub hover: Option<usize>,
    /// Stop currently in focus during the automatic globe tour.
    pub tour_stop: Option<usize>,
    /// Identity of that stop across route regrouping and appended hops.
    pub tour_key: Option<(bool, usize, u8)>,
    cable_key: Vec<(u8, Option<(f32, f32, [u8; 2], Src)>, Option<u32>)>,
    pub cables: Vec<Candidate>,
    pub cable_hover: Option<usize>,
    pub cable_legend_hover: bool,
}

impl MapView {
    pub const fn new() -> Self {
        MapView { lon: 10.0, lat: 30.0, span: 360.0, spin: 0.0, ready: false, last_ms: 0, cam_lon: 10.0, cam_lat: 22.0, dots: Vec::new(), coast: Vec::new(), camera: Camera::new(), rect: None, drag: None, marks: Vec::new(), hover: None, tour_stop: None, tour_key: None, cable_key: Vec::new(), cables: Vec::new(), cable_hover: None, cable_legend_hover: false }
    }

    /// Only evaluate cable candidates when the traceroute evidence changes.
    pub fn update_cables(&mut self, hops: &[sea_cables::Hop<'_>]) {
        let key: Vec<_> = hops.iter().map(|h| {
            let place = h.located.map(|l| (l.place.lon, l.place.lat, l.place.cc, l.src));
            (h.ttl, place, h.rtt)
        }).collect();
        if self.cable_key != key {
            self.cables = sea_cables::infer(hops);
            self.cable_key = key;
        }
    }

    // ── Input: 3D drag rotates the globe, 2D drag pans; the wheel zooms ────

    pub fn contains(&self, x: i32, y: i32) -> bool {
        self.rect.map(|r| r.contains(x, y)).unwrap_or(false)
    }

    pub fn dragging(&self) -> bool {
        self.drag.map(|d| d.4).unwrap_or(false)
    }

    pub fn mouse_down(&mut self, x: i32, y: i32) -> bool {
        if !self.contains(x, y) {
            return false;
        }
        self.camera.pause(util::now_ms());
        self.drag = Some((x, y, x, y, false));
        true
    }

    pub fn mouse_move(&mut self, x: i32, y: i32, three_d: bool) {
        let (Some((lx, ly, sx, sy, mut moved)), Some(r)) = (self.drag, self.rect) else { return };
        if (x - sx).abs() + (y - sy).abs() > 4 {
            moved = true;
        }
        if moved {
            let (dx, dy) = ((x - lx) as f32, (y - ly) as f32);
            self.camera.pause(util::now_ms());
            if three_d {
                // Degrees per pixel so the surface follows the cursor.
                let rad = ((r.w.min(r.h - 20)) as f32 / 2.0 - 26.0).max(40.0) * self.camera.zoom;
                let k = 57.3 / rad;
                self.cam_lon = wrap(self.cam_lon - dx * k);
                self.cam_lat = (self.cam_lat + dy * k).clamp(-85.0, 85.0);
            } else {
                let s = r.w as f32 / self.span;
                self.lon = wrap(self.lon - dx / s);
                self.lat = (self.lat + dy / s).clamp(-80.0, 86.0);
            }
        }
        self.drag = Some((x, y, sx, sy, moved));
    }

    /// Ends a drag; true for a plain click (no movement).
    pub fn mouse_up(&mut self) -> bool {
        if self.drag.is_some() && self.camera.manual() {
            self.camera.pause(util::now_ms());
        }
        self.drag.take().map(|d| !d.4).unwrap_or(false)
    }

    pub fn wheel(&mut self, dz: i32, mx: i32, my: i32, three_d: bool) {
        let f = if dz > 0 { 1.25 } else if dz < 0 { 0.8 } else { return };
        self.zoom_at(f, mx, my, three_d);
    }

    pub fn zoom_by(&mut self, f: f32, three_d: bool) {
        if let Some(r) = self.rect {
            self.zoom_at(f, r.x + r.w / 2, r.y + r.h / 2, three_d);
        }
    }

    fn zoom_at(&mut self, f: f32, mx: i32, my: i32, three_d: bool) {
        let Some(r) = self.rect else { return };
        self.camera.pause(util::now_ms());
        if three_d {
            self.camera.zoom = (self.camera.zoom * f).clamp(0.6, 5.0);
            return;
        }
        // Flat map: keep the point under the cursor in place.
        let s0 = r.w as f32 / self.span;
        let (cx, cy) = ((r.x + r.w / 2) as f32, (r.y + r.h / 2) as f32);
        let lon_m = self.lon + (mx as f32 - cx) / s0;
        let lat_m = self.lat - (my as f32 - cy) / s0;
        self.span = (self.span / f).clamp(8.0, 360.0);
        let s1 = r.w as f32 / self.span;
        self.lon = wrap(lon_m - (mx as f32 - cx) / s1);
        self.lat = (lat_m + (my as f32 - cy) / s1).clamp(-80.0, 86.0);
    }

    pub fn reset_view(&mut self) {
        self.camera = Camera::new();
        self.spin = 0.0;
        self.drag = None;
    }

    fn prepare(&mut self, w: &World) {
        if !self.dots.is_empty() {
            return;
        }
        let mut lat = -58.0f32;
        while lat <= 84.0 {
            let step = 2.0 / gfx::cos(lat * DEG).max(0.2);
            let mut lon = -180.0f32;
            while lon < 180.0 {
                let c = w.cell(lon, lat);
                if c != 0 {
                    self.dots.push((vec3(lon, lat), c));
                }
                lon += step;
            }
            lat += 2.0;
        }
        self.coast = w.coast.iter().map(|&(lo, la)| vec3(lo, la)).collect();
    }

    /// Ease the camera towards the route.
    fn follow(&mut self, pts: &[(f32, f32)], aspect: f32, dt: f32) {
        if (self.camera.manual() || self.drag.is_some()) && self.ready {
            return;
        }
        let k = (dt * 2.5).min(1.0);
        let (tlon, tlat, tspan) = if pts.is_empty() {
            (10.0, 30.0, 360.0)
        } else {
            // Centre: mean direction, then the middle of the wrapped extent.
            let mut m = [0.0f32; 3];
            for &(lo, la) in pts {
                let v = vec3(lo, la);
                m = [m[0] + v[0], m[1] + v[1], m[2] + v[2]];
            }
            let (c0, _) = lonlat(m);
            let (mut dmin, mut dmax, mut lmin, mut lmax) = (180.0f32, -180.0f32, 90.0f32, -90.0f32);
            for &(lo, la) in pts {
                let d = wrap(lo - c0);
                dmin = dmin.min(d);
                dmax = dmax.max(d);
                lmin = lmin.min(la);
                lmax = lmax.max(la);
            }
            let lon_span = dmax - dmin;
            let lat_span = (lmax - lmin) * aspect;
            let span = (lon_span.max(lat_span) * 1.35 + 24.0).clamp(36.0, 360.0);
            (wrap(c0 + (dmin + dmax) / 2.0), (lmin + lmax) / 2.0, span)
        };
        if !self.ready {
            self.lon = tlon;
            self.lat = tlat;
            self.span = tspan;
            self.ready = true;
        }
        self.lon = wrap(self.lon + wrap(tlon - self.lon) * k);
        self.lat += (tlat - self.lat) * k;
        self.span += (tspan - self.span) * k;
    }
}

/// A stop placed on the map.
struct Node {
    /// Index into the caller's stops.
    idx: usize,
    stop: Stop,
    lon: f32,
    lat: f32,
    v: V3,
}

/// Greedy label placement without overlaps.
struct Labels(Vec<Rect>);

impl Labels {
    fn free(&self, r: &Rect) -> bool {
        !self.0.iter().any(|o| r.x < o.right() && o.x < r.right() && r.y < o.bottom() && o.y < r.bottom())
    }
    fn place(&mut self, x: f32, y: f32, w: i32, h: i32, area: &Rect) -> Option<Rect> {
        let right = x < (area.x + area.w * 2 / 3) as f32;
        let (near, far) = (x as i32 + 14, x as i32 - 14 - w);
        let sides = if right { [near, far] } else { [far, near] };
        for dy in [-h / 2, -h / 2 - h - 2, h / 2 + 2, -h / 2 - 2 * h - 4, h / 2 + h + 4] {
            for bx in sides {
                let r = Rect::new(bx.clamp(area.x + 2, (area.right() - w - 2).max(area.x + 2)), (y as i32 + dy).clamp(area.y + 2, (area.bottom() - h - 18).max(area.y + 2)), w, h);
                if self.free(&r) {
                    self.0.push(r);
                    return Some(r);
                }
            }
        }
        None
    }
}

fn flag_px(fb: &mut Fb, w: &World, x: i32, y: i32, i: usize) -> i32 {
    geo::draw_flag_in(fb, w, x, y, i)
}

/// Draw the map into `m`. `three_d` selects globe or flat map.
/// `any_hops`: the run has hops at all (to tell "nothing yet" from "no country").
/// `sel` / `linked`: stop marked by a click / hovered elsewhere (route, table).
pub fn draw(fb: &mut Fb, m: Rect, t: f32, view: &mut MapView, stops: &[Stop], any_hops: bool, running: bool, reached: bool, three_d: bool, sel: Option<usize>, linked: Option<usize>, mouse: (i32, i32)) {
    view.rect = Some(m);
    view.marks.clear();
    view.hover = None;
    view.tour_stop = None;
    view.tour_key = None;
    view.cable_hover = None;
    view.cable_legend_hover = false;
    let guard = geo::WORLD.lock();
    let Some(w) = guard.as_ref() else {
        if geo::world_load_finished() {
            fb.text_center(m.x + m.w / 2, m.y + m.h / 2, 12, FONT_REG, ui::TEXT_DIM, "Kartendaten fehlen oder sind beschädigt.");
            return;
        }
        ui::spinner(fb, (m.x + m.w / 2) as f32, (m.y + m.h / 2 - 10) as f32, 14.0, t, ui::CYAN);
        fb.text_center(m.x + m.w / 2, m.y + m.h / 2 + 16, 12, FONT_REG, ui::TEXT_FAINT, "Lade Weltkarte…");
        return;
    };
    view.prepare(w);
    let now = util::now_ms();
    let frame_ms = now.wrapping_sub(view.last_ms).min(200);
    let dt = frame_ms as f32 / 1000.0;
    view.last_ms = now;
    view.camera.tick(now, frame_ms, view.drag.is_some());
    let nodes: Vec<Node> = stops
        .iter()
        .enumerate()
        .filter_map(|(idx, s)| {
            let (lon, lat) = match s.place {
                Some(p) => (p.lon, p.lat),
                None => w.countries.get(s.country)?.pos?,
            };
            Some(Node { idx, stop: *s, lon, lat, v: vec3(lon, lat) })
        })
        .collect();
    if three_d && any_hops && sel.is_none() && view.drag.is_none() {
        if let Some(i) = view.camera.tour_focus(nodes.len()) {
            let node = &nodes[i];
            view.tour_stop = Some(node.idx);
            let stop = &node.stop;
            view.tour_key = Some((stop.origin, stop.country, stop.first_ttl));
        }
    }
    let pts: Vec<(f32, f32)> = nodes.iter().map(|n| (n.lon, n.lat)).collect();
    view.follow(&pts, m.w as f32 / m.h.max(1) as f32, dt);
    let mut on_route = [false; 256];
    for n in &nodes {
        on_route[(n.stop.country + 1).min(255)] = true;
    }
    // Markers report the stop under the cursor while they are drawn
    // (positions move every frame); a drag suppresses hovering.
    let footer = if any_hops { 34 } else { 16 };
    let interactive = Rect::new(m.x, m.y, m.w, m.h - footer);
    let hl = Hl { sel, linked, mouse: if view.dragging() || !interactive.contains(mouse.0, mouse.1) { (-10_000, -10_000) } else { mouse } };
    fb.set_clip(m.x, m.y, m.w, m.h);
    let mut hover = None;
    if three_d {
        globe(fb, m, t, dt, view, w, &nodes, &on_route, running, reached, &hl, &mut hover);
    } else {
        flat(fb, m, t, view, w, &nodes, &on_route, running, reached, &hl, &mut hover);
    }
    fb.reset_clip();
    // Marks/hover refer to indices into `stops`, not into the located nodes.
    view.hover = hover.map(|i: usize| nodes[i].idx);
    view.marks.retain(|&(_, x, y)| interactive.contains(x as i32, y as i32));
    for mk in view.marks.iter_mut() {
        mk.0 = nodes[mk.0].idx;
    }
    // The manual reset button occupies this strip during navigation.
    if nodes.is_empty() && !view.camera.manual() {
        let msg = if running {
            "Warte auf die erste Station mit bekanntem Land…"
        } else if !any_hops {
            "Die Route erscheint hier, sobald Stationen antworten"
        } else if stops.is_empty() {
            "Keine Station mit öffentlicher Adresse – kein Land zuzuordnen"
        } else {
            "Für diese Länder ist keine Position bekannt"
        };
        let tw = (Fb::text_w(msg, 12, FONT_REG) + 24).min(m.w);
        let y = m.bottom() - 54 - if any_hops { 18 } else { 0 };
        fb.rrect(m.x + (m.w - tw) / 2, y, tw, 24, 12, ui::PANEL, 220);
        fb.text_fit(m.x + (m.w - tw) / 2 + 12, y + 5, 12, FONT_REG, ui::TEXT_DIM, msg, tw - 24);
    }
    if any_hops {
        let y = m.bottom() - 34;
        fb.blend_rect(m.x, y, m.w, 18, ui::PANEL, 225);
        let caption = if view.cables.is_empty() {
            String::from("Keine passenden Seekabel im Katalog")
        } else if view.cables.len() == 1 {
            format!("Seekabel-Kandidat: {} · schematisch", view.cables[0].name)
        } else {
            format!("{} Seekabel-Kandidaten · schematisch", view.cables.len())
        };
        let color = if view.cables.is_empty() { ui::TEXT_FAINT } else { ui::ORANGE };
        let inset = if view.cables.is_empty() { 4 } else {
            fb.hline(m.x + 4, y + 9, 6, ui::ORANGE, 235);
            fb.hline(m.x + 14, y + 9, 6, ui::ORANGE, 235);
            24
        };
        fb.text_fit(m.x + inset, y + 2, 11, FONT_REG, color, &caption, m.w - inset - 4);
        view.cable_legend_hover = !view.cables.is_empty()
            && !view.dragging() && Rect::new(m.x, y, m.w, 18).contains(mouse.0, mouse.1);
    }
    fb.blend_rect(m.x, m.bottom() - 16, m.w, 16, ui::PANEL, 190);
    fb.text_fit(m.x + 4, m.bottom() - 14, 10, FONT_REG, ui::TEXT_FAINT, &geo::attribution_short(), m.w - 8);
}

// ── 3D globe ────────────────────────────────────────────────────────────────

struct Ortho {
    cx: f32,
    cy: f32,
    r: f32,
    slon: f32,
    clon: f32,
    slat: f32,
    clat: f32,
}

impl Ortho {
    /// Screen position, depth and visibility of a point at height `h`
    /// (1 = surface). Points above the surface stay visible beyond the limb.
    fn p(&self, v: V3, h: f32) -> (f32, f32, f32, bool) {
        let e = v[0] * self.clon + v[1] * self.slon;
        let x = v[1] * self.clon - v[0] * self.slon;
        let y = v[2] * self.clat - self.slat * e;
        let z = v[2] * self.slat + self.clat * e;
        let vis = z > 0.0 || (x * x + y * y) * h * h > 1.0;
        (self.cx + self.r * h * x, self.cy - self.r * h * y, z, vis)
    }
}

/// Highlight state for the markers.
struct Hl {
    sel: Option<usize>,
    linked: Option<usize>,
    mouse: (i32, i32),
}

impl Hl {
    /// (selected, highlighted) for the node with stop index `idx` at (x, y);
    /// records the hovered node.
    fn state(&self, i: usize, idx: usize, x: f32, y: f32, hover: &mut Option<usize>, best: &mut f32) -> (bool, bool) {
        let (dx, dy) = (self.mouse.0 as f32 - x, self.mouse.1 as f32 - y);
        let d = dx * dx + dy * dy;
        if d < 13.0 * 13.0 && d < *best {
            *best = d;
            *hover = Some(i);
        }
        (self.sel == Some(idx), self.linked == Some(idx))
    }
}

fn globe(fb: &mut Fb, m: Rect, t: f32, dt: f32, view: &mut MapView, w: &World, nodes: &[Node], on_route: &[bool; 256], running: bool, reached: bool, hl: &Hl, hover: &mut Option<usize>) {
    let cx = (m.x + m.w / 2) as f32;
    let cy = (m.y + m.h / 2 - 6) as f32;
    let mut tour_zoom = 1.0;
    // Camera: idle spin without a route, a gentle sway around a compact
    // route, and a tour from stop to stop when the route spans the globe.
    if !view.camera.manual() {
        view.spin = (view.spin + dt * 14.0) % 360.0;
    }
    let picked = hl.sel.and_then(|s| nodes.iter().find(|n| n.idx == s));
    let (tlon, tlat) = if view.camera.manual() || view.drag.is_some() {
        (view.cam_lon, view.cam_lat)
    } else if let Some(n) = picked {
        // A marked stop turns to the front.
        (n.lon, n.lat.clamp(-50.0, 55.0))
    } else if nodes.is_empty() {
        (view.spin - 180.0, 22.0)
    } else {
        if let Some((from, to, f)) = view.camera.leg(nodes.len()) {
            let e = f * f * (3.0 - 2.0 * f);
            let a = nodes[from].v;
            let b = nodes[to].v;
            // Chord distance gives a stable scale even for coincident stops.
            // Nearby legs fill the viewport; ocean crossings show the globe.
            let distance = gfx::sqrt((a[0]-b[0])*(a[0]-b[0])
                + (a[1]-b[1])*(a[1]-b[1]) + (a[2]-b[2])*(a[2]-b[2]));
            // Pull back between stops, then settle into the next close view.
            let travel = gfx::sin(f * gfx::PI).max(0.0);
            tour_zoom = leg_zoom(distance, travel);
            let (lo, la) = lonlat(Arc::new(a, b).at(e));
            (lo, la.clamp(-50.0, 55.0))
        } else {
            let t = view.camera.seconds();
            (view.lon + 16.0 * gfx::sin(t * 0.33), view.lat.clamp(-50.0, 55.0) + 6.0 * gfx::sin(t * 0.21))
        }
    };
    view.camera.ease_zoom(tour_zoom, dt);
    let r = ((m.w.min(m.h - 20)) as f32 / 2.0 - 26.0).max(40.0) * view.camera.zoom;
    let k = (dt * 4.0).min(1.0);
    view.cam_lon = wrap(view.cam_lon + wrap(tlon - view.cam_lon) * k);
    view.cam_lat += (tlat - view.cam_lat) * k;
    let (lon0, lat0) = (view.cam_lon, view.cam_lat);
    let o = Ortho { cx, cy, r, slon: gfx::sin(lon0 * DEG), clon: gfx::cos(lon0 * DEG), slat: gfx::sin(lat0 * DEG), clat: gfx::cos(lat0 * DEG) };

    // Sphere body with atmosphere.
    fb.glow(cx, cy, r * 1.45, ui::CYAN, 0.15);
    fb.disc(cx, cy, r, rgb(4, 24, 46), 240);
    fb.glow(cx - r * 0.35, cy - r * 0.4, r * 1.05, rgb(20, 90, 160), 0.22);
    // Graticule.
    for k in -2..=2 {
        let lat = k as f32 * 30.0;
        let mut prev = o.p(vec3(-180.0, lat), 1.0);
        for i in 1..=72 {
            let p = o.p(vec3(-180.0 + i as f32 * 5.0, lat), 1.0);
            if p.2 > 0.0 && prev.2 > 0.0 {
                fb.line1(prev.0, prev.1, p.0, p.1, ui::CYAN, (18.0 + 30.0 * p.2) as u32);
            }
            prev = p;
        }
    }
    for k in 0..12 {
        let lon = k as f32 * 30.0;
        let mut prev = o.p(vec3(lon, -90.0), 1.0);
        for i in 1..=36 {
            let p = o.p(vec3(lon, -90.0 + i as f32 * 5.0), 1.0);
            if p.2 > 0.0 && prev.2 > 0.0 {
                fb.line1(prev.0, prev.1, p.0, p.1, ui::CYAN, (18.0 + 30.0 * p.2) as u32);
            }
            prev = p;
        }
    }
    // Land dots (route countries glow).
    let pulse = 0.5 + 0.5 * gfx::sin(t * 2.2);
    for &(v, c) in &view.dots {
        let (x, y, z, _) = o.p(v, 1.0);
        if z <= 0.02 {
            continue;
        }
        if on_route[c as usize] {
            fb.blend_rect(x as i32, y as i32, 2, 2, ui::TEAL, (90.0 + 140.0 * z * (0.75 + 0.25 * pulse)) as u32);
        } else {
            fb.blend_rect(x as i32, y as i32, 2, 1, ui::CYAN_DIM, (40.0 + 150.0 * z) as u32);
        }
    }
    // Coastlines.
    for li in 0..w.line_starts.len().saturating_sub(1) {
        let (a, b) = (w.line_starts[li], w.line_starts[li + 1]);
        if b <= a {
            continue;
        }
        let mut prev = o.p(view.coast[a], 1.0);
        for &v in &view.coast[a + 1..b] {
            let p = o.p(v, 1.0);
            if p.2 > 0.0 && prev.2 > 0.0 {
                fb.line1(prev.0, prev.1, p.0, p.1, rgb(120, 220, 255), (40.0 + 120.0 * p.2.min(prev.2)) as u32);
            }
            prev = p;
        }
    }
    fb.ring(cx, cy, r, 1.6, rgb(150, 230, 255), 220);
    fb.arc(cx, cy, r + 3.0, 4.0, 0.0, gfx::TAU, ui::CYAN, 40, true);
    // Graduated outer ring.
    let ro = r + 14.0;
    fb.ring(cx, cy, ro, 1.0, ui::CYAN_DIM, 120);
    for i in 0..72 {
        let a = i as f32 / 72.0 * gfx::TAU + t * 0.05;
        let l = if i % 6 == 0 { 7.0 } else { 3.0 };
        fb.line(cx + ro * gfx::cos(a), cy + ro * gfx::sin(a), cx + (ro + l) * gfx::cos(a), cy + (ro + l) * gfx::sin(a), 1.0, ui::CYAN_DIM, 140, false);
    }
    let oa = t * 0.9;
    fb.arc(cx, cy, ro + 16.0, 1.5, oa - 1.2, 1.2, ui::CYAN, 110, true);

    // Arcs between stops, lifted with distance.
    for i in 0..nodes.len().saturating_sub(1) {
        let arc = Arc::new(nodes[i].v, nodes[i + 1].v);
        let lift = 0.03 + 0.25 * arc.omega / gfx::PI;
        let n = 36;
        let h = |s: f32| 1.0 + lift * gfx::sin(gfx::PI * s);
        let mut prev = o.p(arc.at(0.0), 1.0);
        for k in 1..=n {
            let s = k as f32 / n as f32;
            let p = o.p(arc.at(s), h(s));
            if p.3 && prev.3 {
                fb.line(prev.0, prev.1, p.0, p.1, 5.0, ui::CYAN, 40, true);
                fb.line(prev.0, prev.1, p.0, p.1, 1.5, rgb(170, 240, 255), 230, false);
            } else {
                fb.line1(prev.0, prev.1, p.0, p.1, ui::CYAN_DIM, 50);
            }
            prev = p;
        }
        packets(fb, t, i, &|s| {
            let p = o.p(arc.at(s), h(s));
            (p.0, p.1, p.3)
        }, ui::latency_color(nodes[i + 1].stop.rtt));
    }
    view.cable_hover = draw_cables(fb, m, &view.cables, hl.mouse, None, &|lon, lat| {
        let (x, y, z, _) = o.p(vec3(lon, lat), 1.0);
        (x, y, z > 0.0)
    });
    // Stops: markers first, then labels above everything.
    let mut shown = Vec::new();
    let mut best = f32::MAX;
    for (i, n) in nodes.iter().enumerate() {
        let (x, y, z, vis) = o.p(n.v, 1.0);
        if !vis {
            fb.disc(x, y, 2.5, ui::CYAN_DIM, 60);
            continue;
        }
        let (s, l) = hl.state(i, n.idx, x, y, hover, &mut best);
        marker(fb, x, y, t, i, nodes.len(), &n.stop, running, reached, z);
        shown.push((i, x, y));
        if s || l {
            focus(fb, x, y, t, s);
        }
    }
    if let Some(i) = *hover {
        if let Some(&(_, x, y)) = shown.iter().find(|s| s.0 == i) {
            if hl.sel != Some(nodes[i].idx) {
                focus(fb, x, y, t, false);
            }
        }
    }
    if let Some(&(_, x, y)) = shown.iter().find(|(i, _, _)| Some(nodes[*i].idx) == view.tour_stop) {
        // A separate ring and filled centre keep the tour marker distinct
        // even when the normal latency colour is green.
        let pulse = 0.5 + 0.5 * gfx::sin(t * 5.0);
        fb.glow(x, y, 25.0, ui::GREEN, 0.5);
        fb.ring(x, y, 13.0, 2.4, ui::GREEN, 255);
        fb.ring(x, y, 17.0 + 3.0 * pulse, 1.2, ui::GREEN, 160);
        fb.disc(x, y, 4.0, ui::GREEN, 255);
    }
    view.marks = shown.clone();
    let area = Rect::new(m.x, m.y, m.w, m.h - 18);
    labels(fb, w, &area, nodes, &shown, view.tour_stop);
}

// ── 2D map ──────────────────────────────────────────────────────────────────

fn flat(fb: &mut Fb, m: Rect, t: f32, view: &mut MapView, w: &World, nodes: &[Node], on_route: &[bool; 256], running: bool, reached: bool, hl: &Hl, hover: &mut Option<usize>) {
    let s = m.w as f32 / view.span; // px per degree
    let half_h = m.h as f32 / 2.0 / s;
    // Keep the view inside 80°S..86°N; a view taller than that is centred.
    let clat = if half_h * 2.0 >= 166.0 { 3.0 } else { view.lat.clamp(-80.0 + half_h, 86.0 - half_h) };
    let (cx, cy) = ((m.x + m.w / 2) as f32, (m.y + m.h / 2) as f32);
    let lonc = view.lon;
    let to_xy = |lon: f32, lat: f32| (cx + wrap(lon - lonc) * s, cy - (lat - clat) * s);

    fb.blend_rect(m.x, m.y, m.w, m.h, rgb(3, 18, 36), 150);
    // Graticule with labels.
    let step = if view.span > 200.0 { 30 } else if view.span > 80.0 { 15 } else { 10 };
    let mut lat: i32 = -90;
    while lat <= 90 {
        let y = cy - (lat as f32 - clat) * s;
        if y > m.y as f32 && y < m.bottom() as f32 {
            fb.hline(m.x, y as i32, m.w, ui::CYAN, if lat == 0 { 40 } else { 18 });
            fb.text(m.x + 4, y as i32 - 12, 9, FONT_REG, ui::TEXT_FAINT, &format!("{}°{}", lat.abs(), if lat >= 0 { "N" } else { "S" }));
        }
        lat += step;
    }
    let mut lon: i32 = -180;
    while lon < 180 {
        let x = cx + wrap(lon as f32 - lonc) * s;
        if x > m.x as f32 && x < m.right() as f32 {
            fb.vline(x as i32, m.y, m.h, ui::CYAN, if lon == 0 { 40 } else { 18 });
        }
        lon += step;
    }
    // Land dots sampled on a screen grid.
    let gap = 5;
    let pulse = 0.5 + 0.5 * gfx::sin(t * 2.2);
    let mut py = m.y + 2;
    while py < m.bottom() {
        let lat = clat - (py as f32 - cy) / s;
        if lat < 89.5 && lat > -89.5 {
            let mut px = m.x + 2 + if (py / gap) % 2 == 0 { 0 } else { gap / 2 };
            while px < m.right() {
                let lon = lonc + (px as f32 - cx) / s;
                let c = w.cell(lon, lat);
                if c != 0 {
                    if on_route[c as usize] {
                        fb.blend_rect(px, py, 2, 2, ui::TEAL, (150.0 + 80.0 * pulse) as u32);
                    } else {
                        fb.blend_rect(px, py, 2, 2, ui::CYAN_DIM, 120);
                    }
                }
                px += gap;
            }
        }
        py += gap;
    }
    // Coastlines.
    for li in 0..w.line_starts.len().saturating_sub(1) {
        let (a, b) = (w.line_starts[li], w.line_starts[li + 1]);
        if b <= a {
            continue;
        }
        let (mut plon, mut plat) = w.coast[a];
        for &(lo, la) in &w.coast[a + 1..b] {
            let (d0, d1) = (wrap(plon - lonc), wrap(lo - lonc));
            if gfx::abs(d1 - d0) < 90.0 {
                let (x0, y0) = to_xy(plon, plat);
                let (x1, y1) = to_xy(lo, la);
                fb.line1(x0, y0, x1, y1, rgb(120, 220, 255), 150);
            }
            plon = lo;
            plat = la;
        }
    }
    // Sonar sweep.
    let sx = m.x as f32 + ((t * 0.09) % 1.0) * m.w as f32;
    for k in 0..28 {
        let a = (60 - k * 2).max(0) as u32;
        fb.add_rect(sx as i32 - k * 3, m.y, 3, m.h, ui::CYAN, a / 3);
    }
    fb.vline(sx as i32, m.y, m.h, ui::CYAN, 150);

    // Arcs: great circles, bowed upwards like flight paths.
    for i in 0..nodes.len().saturating_sub(1) {
        let arc = Arc::new(nodes[i].v, nodes[i + 1].v);
        let (x0, y0) = to_xy(nodes[i].lon, nodes[i].lat);
        let (x1, y1) = to_xy(nodes[i + 1].lon, nodes[i + 1].lat);
        let len = gfx::sqrt((x1 - x0) * (x1 - x0) + (y1 - y0) * (y1 - y0));
        let bow = (len * 0.22).min(60.0);
        let at = |s: f32| -> (f32, f32, bool) {
            let (lo, la) = lonlat(arc.at(s));
            let (x, y) = to_xy(lo, la);
            (x, y - bow * gfx::sin(gfx::PI * s), true)
        };
        let n = 36;
        let mut prev = at(0.0);
        let mut plon = nodes[i].lon;
        for k in 1..=n {
            let sk = k as f32 / n as f32;
            let p = at(sk);
            let lo = lonlat(arc.at(sk)).0;
            // Do not draw across the map seam.
            if gfx::abs(wrap(lo - lonc) - wrap(plon - lonc)) < 90.0 {
                fb.line(prev.0, prev.1, p.0, p.1, 5.0, ui::CYAN, 40, true);
                fb.line(prev.0, prev.1, p.0, p.1, 1.5, rgb(170, 240, 255), 230, false);
            }
            plon = lo;
            prev = p;
        }
        packets(fb, t, i, &at, ui::latency_color(nodes[i + 1].stop.rtt));
    }
    view.cable_hover = draw_cables(fb, m, &view.cables, hl.mouse, Some(lonc), &|lon, lat| {
        let (x, y) = to_xy(lon, lat);
        (x, y, true)
    });
    let mut shown = Vec::new();
    let mut best = f32::MAX;
    for (i, n) in nodes.iter().enumerate() {
        let (x, y) = to_xy(n.lon, n.lat);
        if x < m.x as f32 - 20.0 || x > m.right() as f32 + 20.0 || y < m.y as f32 - 20.0 || y > m.bottom() as f32 + 20.0 {
            continue;
        }
        let (s, l) = hl.state(i, n.idx, x, y, hover, &mut best);
        marker(fb, x, y, t, i, nodes.len(), &n.stop, running, reached, 1.0);
        shown.push((i, x, y));
        if s || l {
            focus(fb, x, y, t, s);
        }
    }
    if let Some(i) = *hover {
        if let Some(&(_, x, y)) = shown.iter().find(|s| s.0 == i) {
            if hl.sel != Some(nodes[i].idx) {
                focus(fb, x, y, t, false);
            }
        }
    }
    view.marks = shown.clone();
    let area = Rect::new(m.x, m.y, m.w, m.h - 18);
    labels(fb, w, &area, nodes, &shown, None);
}

// ── Shared pieces ───────────────────────────────────────────────────────────

/// Approximate landing-to-landing corridors, drawn on the surface. Dashes
/// distinguish inferred cable candidates from the animated hop arcs.
fn draw_cables(fb: &mut Fb, area: Rect, cables: &[Candidate], mouse: (i32, i32), seam: Option<f32>, project: &dyn Fn(f32, f32) -> (f32, f32, bool)) -> Option<usize> {
    let mut hover = None;
    let mut best = 7.0 * 7.0;
    let hoverable = Rect::new(area.x, area.y, area.w, area.h - 34).contains(mouse.0, mouse.1);
    for (i, cable) in cables.iter().enumerate() {
        let mut phase = 0.0f32;
        for seg in cable.path.windows(2) {
            let (a, b) = (seg[0], seg[1]);
            let (dlon, dlat) = (wrap(b.0 - a.0), b.1 - a.1);
            // Subdivide sparse waypoints for the globe's curvature, limb
            // and map seam. Use wrapped longitude across the antimeridian.
            let n = (gfx::abs(dlon).max(gfx::abs(dlat)) / 2.0) as usize + 1;
            let mut prev = project(a.0, a.1);
            let mut plon = a.0;
            for k in 1..=n {
                let f = k as f32 / n as f32;
                let (lon, lat) = (wrap(a.0 + dlon * f), a.1 + dlat * f);
                let next = project(lon, lat);
                let crosses_seam = seam.map(|c| gfx::abs(wrap(plon - c) - wrap(lon - c)) > 180.0).unwrap_or(false);
                let (x0, y0, vis0) = prev;
                let (x1, y1, vis1) = next;
                prev = next;
                plon = lon;
                if crosses_seam || !vis0 || !vis1 {
                    phase = 0.0;
                    continue;
                }
                let (dx, dy) = (x1 - x0, y1 - y0);
                let len2 = dx * dx + dy * dy;
                if len2 < 0.01 {
                    continue;
                }
                if hoverable {
                    let (mx, my) = (mouse.0 as f32 - x0, mouse.1 as f32 - y0);
                    let p = ((mx * dx + my * dy) / len2).clamp(0.0, 1.0);
                    let (ex, ey) = (mx - dx * p, my - dy * p);
                    let d = ex * ex + ey * ey;
                    if d < best {
                        hover = Some(i);
                        best = d;
                    }
                }
                let len = gfx::sqrt(len2);
                if x0.max(x1) < area.x as f32 || x0.min(x1) > area.right() as f32
                    || y0.max(y1) < area.y as f32 || y0.min(y1) > area.bottom() as f32 {
                    phase = (phase + len) % 10.0;
                    continue;
                }
                // Screen-space 6 px dash, 4 px gap continuous across vertices.
                let mut offset = 0.0;
                while offset + 0.001 < len {
                    let drawing = phase < 6.0;
                    let boundary = if drawing { 6.0 } else { 10.0 };
                    let step = (boundary - phase).min(len - offset);
                    if step > 0.001 && drawing {
                        let (start, end) = (offset / len, (offset + step) / len);
                        fb.line(x0 + dx * start, y0 + dy * start, x0 + dx * end, y0 + dy * end, 2.0, ui::ORANGE, 235, false);
                    }
                    offset += step;
                    phase += step;
                    if phase >= boundary - 0.001 {
                        phase = boundary % 10.0;
                    }
                }
            }
        }
        for landing in [cable.path.first(), cable.path.last()].into_iter().flatten() {
            let (x, y, visible) = project(landing.0, landing.1);
            if visible {
                fb.disc(x, y, 2.7, ui::ORANGE, 235);
            }
        }
    }
    hover
}

/// Packets travelling along arc `i`; `at(s)` gives the screen point at s∈[0,1].
fn packets(fb: &mut Fb, t: f32, i: usize, at: &dyn Fn(f32) -> (f32, f32, bool), color: u32) {
    let head = (t * 0.45 + i as f32 * 0.37) % 1.0;
    for (k, back) in [0.0f32, 0.035, 0.07].iter().enumerate() {
        let s = head - back;
        if s < 0.0 {
            continue;
        }
        let (x, y, vis) = at(s);
        if !vis {
            continue;
        }
        let f = 1.0 - k as f32 * 0.35;
        fb.glow(x, y, 9.0 * f, color, 0.8 * f);
        fb.disc(x, y, 2.0 * f, rgb(240, 255, 255), (255.0 * f) as u32);
    }
}

/// Colour of a stop: the start is cyan, others by latency.
fn stop_color(i: usize, s: &Stop) -> u32 {
    if i == 0 { ui::CYAN } else { ui::latency_color(s.rtt) }
}

/// Glowing marker of one stop.
fn marker(fb: &mut Fb, x: f32, y: f32, t: f32, i: usize, total: usize, s: &Stop, running: bool, reached: bool, depth: f32) {
    let first = i == 0;
    let last = i + 1 == total;
    let col = stop_color(i, s);
    let p = 0.5 + 0.5 * gfx::sin(t * 2.0 + i as f32);
    let a = (120.0 + 135.0 * depth.clamp(0.0, 1.0)) as u32;
    let rad = if first || (last && reached) { 7.0 } else { 5.0 };
    fb.glow(x, y, rad * 3.0 + 4.0 * p, col, 0.55);
    fb.disc(x, y, rad, rgb(6, 36, 66), a);
    fb.ring(x, y, rad, 1.6, col, a);
    fb.disc(x, y, 2.2, rgb(240, 255, 255), a);
    if first || (last && reached) {
        fb.ring(x, y, rad + 5.0 + 3.0 * p, 1.0, col, 140);
    }
    if last && running {
        let pr = (t * 1.2) % 1.0;
        fb.ring(x, y, 8.0 + pr * 22.0, 1.2, col, ((1.0 - pr) * 200.0) as u32);
    }
}

/// Selection lock (`strong`) or hover ring around a marker.
fn focus(fb: &mut Fb, x: f32, y: f32, t: f32, strong: bool) {
    if strong {
        let sp = (t * 1.2) % 1.0;
        fb.ring(x, y, 12.0, 1.6, rgb(230, 255, 255), 240);
        fb.ring(x, y, 12.0 + sp * 16.0, 1.2, rgb(160, 235, 255), ((1.0 - sp) * 200.0) as u32);
        let br = 19.0;
        for (sx, sy) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
            fb.line(x + sx * br, y + sy * br, x + sx * (br - 6.0), y + sy * br, 1.4, rgb(200, 250, 255), 230, false);
            fb.line(x + sx * br, y + sy * br, x + sx * br, y + sy * (br - 6.0), 1.4, rgb(200, 250, 255), 230, false);
        }
    } else {
        fb.ring(x, y, 11.0, 1.4, rgb(255, 255, 255), 210);
        fb.ring(x, y, 15.0 + 2.0 * gfx::sin(t * 6.0), 1.0, rgb(160, 235, 255), 140);
    }
}

/// Labels for the visible stops (`shown`: index, x, y): flag, country and
/// hops, tied to their marker by a leader line. Start and end are placed
/// first after the active tour stop; small maps get one-line labels.
fn labels(fb: &mut Fb, w: &World, area: &Rect, nodes: &[Node], shown: &[(usize, f32, f32)], tour_stop: Option<usize>) {
    let compact = area.w < 560;
    let total = nodes.len();
    let mut order: Vec<&(usize, f32, f32)> = shown.iter().collect();
    order.sort_by_key(|(i, _, _)| if Some(nodes[*i].idx) == tour_stop { 0 } else if *i == 0 { 1 } else if *i + 1 == total { 2 } else { 3 + *i });
    let mut placed = Labels(Vec::new());
    // Markers are obstacles too.
    for &(_, x, y) in shown {
        placed.0.push(Rect::new(x as i32 - 8, y as i32 - 8, 16, 16));
    }
    for &&(i, x, y) in &order {
        let s = &nodes[i].stop;
        let active = Some(nodes[i].idx) == tour_stop;
        let col = if active { ui::GREEN } else { stop_color(i, s) };
        let title_color = if active { ui::GREEN } else { ui::TEXT };
        let country = w.countries.get(s.country).map(|c| c.name.as_str()).unwrap_or("");
        // City (without region) when the stop was located, else the country.
        let name = s.place.and_then(|p| geo::place_name(p.id)).map(|l| String::from(l.split(", ").next().unwrap_or(""))).unwrap_or_else(|| String::from(country));
        let title = if s.origin { format!("Du · {}", name) } else { name };
        let hops = match s.hops {
            0 => String::from("Dein Standort"),
            _ if s.first_ttl == s.last_ttl => format!("Hop {}", s.first_ttl),
            _ => format!("Hop {}–{}", s.first_ttl, s.last_ttl),
        };
        let sub = if s.rtt == u32::MAX { hops } else { format!("{} · {}", hops, util::fmt_us(s.rtt)) };
        let fw = if w.flag(s.country).is_some() { w.flag_w as i32 + 6 } else { 0 };
        let (tw, h) = if compact {
            (Fb::text_w(&title, 11, FONT_BOLD).min(110), 22)
        } else {
            (Fb::text_w(&title, 11, FONT_BOLD).max(Fb::text_w(&sub, 10, FONT_REG)).min(180), 34)
        };
        let Some(r) = placed.place(x, y, fw + tw + 14, h, area) else { continue };
        let (lx, ly) = ((x as i32).clamp(r.x, r.right()) as f32, (y as i32).clamp(r.y, r.bottom()) as f32);
        if gfx::abs(lx - x) + gfx::abs(ly - y) > 12.0 {
            fb.line(x, y, lx, ly, 1.0, col, 150, false);
        }
        fb.rrect(r.x, r.y, r.w, r.h, 8, ui::PANEL, 215);
        fb.rrect_stroke(r.x, r.y, r.w, r.h, 8, if active { 2 } else { 1 }, col, if active { 255 } else { 120 });
        if fw > 0 {
            flag_px(fb, w, r.x + 7, r.y + (h - w.flag_h as i32) / 2, s.country);
        }
        if compact {
            fb.text_fit(r.x + 7 + fw, r.y + 4, 11, FONT_BOLD, title_color, &title, tw + 2);
        } else {
            fb.text_fit(r.x + 7 + fw, r.y + 4, 11, FONT_BOLD, title_color, &title, tw + 2);
            fb.text_fit(r.x + 7 + fw, r.y + 19, 10, FONT_REG, col, &sub, tw + 2);
        }
    }
}
