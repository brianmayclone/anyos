//! 3D network graph for the multi-target scan.
//!
//! Layout: "Du" (the scanning machine) sits in the middle. With one
//! network the hosts lie on a Fibonacci sphere around it; with several
//! networks every /24 gets a hub on an outer sphere and its hosts form a
//! small sphere around that hub. Open ports orbit their host as
//! satellites. Neighbouring hosts are joined by a faint mesh, which gives
//! the glowing node-globe look. "Flach" swaps the spheres for Vogel
//! spirals in a plane.
//!
//! Interaction: drag rotates (pans in flat mode), the wheel zooms toward
//! the cursor, hovering shows a detail card, clicking a host marks it and
//! clicking a port opens the service.

use crate::gfx::{self, rgb, Fb, FONT_BOLD, FONT_MONO, FONT_REG};
use crate::netscan::Host;
use crate::graph_routes::{Branch, Config};
use crate::ports::{PortResult, Proto};
use crate::ui::{self, Act, Rect, Ui};
use crate::util;
use anyos_std::{format, String, Vec};

#[derive(Clone, Copy, PartialEq)]
pub enum Node {
    Me,
    Net((core::net::IpAddr, u8)),
    Branch(Branch),
    Host(core::net::IpAddr),
    Port(core::net::IpAddr, u16, Proto),
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Group {
    Network((core::net::IpAddr, u8)),
    Route(Branch),
}

impl Group {
    fn node(self) -> Node {
        match self {
            Self::Network(key) => Node::Net(key),
            Self::Route(branch) => Node::Branch(branch),
        }
    }

    fn gateway(self) -> Option<core::net::IpAddr> {
        match self {
            Self::Route(Branch::Gateway(ip)) => Some(ip),
            _ => None,
        }
    }
}

#[derive(Clone, Copy)]
struct Drag {
    x: i32,
    y: i32,
    sx: i32,
    sy: i32,
    moved: bool,
}

#[derive(Clone, Copy)]
struct Pt {
    node: Node,
    x: f32,
    y: f32,
    r: f32,
}

#[derive(Clone, Copy)]
struct V3 {
    x: f32,
    y: f32,
    z: f32,
}

impl V3 {
    const ZERO: V3 = V3 { x: 0.0, y: 0.0, z: 0.0 };
    fn new(x: f32, y: f32, z: f32) -> V3 {
        V3 { x, y, z }
    }
    fn add(self, o: V3) -> V3 {
        V3::new(self.x + o.x, self.y + o.y, self.z + o.z)
    }
    fn sub(self, o: V3) -> V3 {
        V3::new(self.x - o.x, self.y - o.y, self.z - o.z)
    }
    fn mul(self, k: f32) -> V3 {
        V3::new(self.x * k, self.y * k, self.z * k)
    }
    fn len(self) -> f32 {
        gfx::sqrt(self.x * self.x + self.y * self.y + self.z * self.z)
    }
}

/// Projected point: screen x/y, perspective factor, nearness 0 (back) … 1 (front).
#[derive(Clone, Copy)]
struct P2 {
    x: f32,
    y: f32,
    f: f32,
    near: f32,
}

const GOLDEN: f32 = 2.399_963;

fn fib(i: usize, n: usize) -> V3 {
    if n <= 1 {
        return V3::new(0.0, 0.0, -1.0);
    }
    let y = 1.0 - 2.0 * (i as f32 + 0.5) / n as f32;
    let r = gfx::sqrt((1.0 - y * y).max(0.0));
    let th = i as f32 * GOLDEN;
    V3::new(r * gfx::cos(th), y, r * gfx::sin(th))
}

/// Vogel spiral in the plane, leaving a hole for the hub in the middle.
fn vogel(i: usize, n: usize) -> V3 {
    let k = 1.0 + n as f32 * 0.12;
    let r = gfx::sqrt((i as f32 + 0.5 + k) / (n as f32 + k));
    let th = i as f32 * GOLDEN;
    V3::new(r * gfx::cos(th), r * gfx::sin(th), 0.0)
}

fn ring_pt(i: usize, n: usize) -> V3 {
    let a = i as f32 / n.max(1) as f32 * gfx::TAU - gfx::PI / 2.0;
    V3::new(gfx::cos(a), gfx::sin(a), 0.0)
}

fn ease(t: f32) -> f32 {
    let t = gfx::clamp01(t);
    1.0 - (1.0 - t) * (1.0 - t) * (1.0 - t)
}

/// Service category → colour and legend name.
pub fn port_color(port: u16, service: &str) -> u32 {
    let s = service.to_ascii_uppercase();
    if s.starts_with("HTTP") || s.contains("WEB") || matches!(port, 80 | 443 | 8080 | 8443 | 8000 | 8008 | 8888 | 3000) {
        ui::CYAN
    } else if matches!(port, 22 | 23 | 3389 | 5900..=5909 | 5985 | 5986) || s == "SSH" || s == "VNC" || s == "RDP" {
        ui::VIOLET
    } else if matches!(port, 21 | 69 | 139 | 445 | 548 | 2049 | 873 | 137) || s == "FTP" || s == "SMB" {
        ui::YELLOW
    } else if matches!(port, 1433 | 1521 | 3306 | 5432 | 6379 | 9200 | 11211 | 27017) {
        ui::ORANGE
    } else if matches!(port, 25 | 110 | 143 | 465 | 587 | 993 | 995) {
        ui::TEAL
    } else {
        ui::GREEN
    }
}

pub const LEGEND: [(&str, u32); 6] = [
    ("Web", ui::CYAN),
    ("Fernzugriff", ui::VIOLET),
    ("Dateien", ui::YELLOW),
    ("Datenbank", ui::ORANGE),
    ("Mail", ui::TEAL),
    ("Sonstige", ui::GREEN),
];

/// Ports that should not be reachable openly (unencrypted logins,
/// unauthenticated databases, Docker API …).
fn risky(p: &PortResult) -> bool {
    !crate::port_rules::advisories(p.port,p.proto==Proto::Udp,&p.service,&p.banner).is_empty()
}

fn proto_str(p: Proto) -> &'static str {
    if p == Proto::Udp { "UDP" } else { "TCP" }
}

/// Clip a segment to a rectangle (Liang–Barsky).
fn clip_seg(r: &Rect, mut x0: f32, mut y0: f32, mut x1: f32, mut y1: f32) -> Option<(f32, f32, f32, f32)> {
    let (xmin, ymin, xmax, ymax) = (r.x as f32, r.y as f32, r.right() as f32 - 1.0, r.bottom() as f32 - 1.0);
    let dx = x1 - x0;
    let dy = y1 - y0;
    let mut t0 = 0.0f32;
    let mut t1 = 1.0f32;
    for (p, q) in [(-dx, x0 - xmin), (dx, xmax - x0), (-dy, y0 - ymin), (dy, ymax - y0)] {
        if p == 0.0 {
            if q < 0.0 {
                return None;
            }
        } else {
            let t = q / p;
            if p < 0.0 {
                if t > t1 {
                    return None;
                }
                if t > t0 {
                    t0 = t;
                }
            } else {
                if t < t0 {
                    return None;
                }
                if t < t1 {
                    t1 = t;
                }
            }
        }
    }
    let (ox, oy) = (x0, y0);
    x0 = ox + dx * t0;
    y0 = oy + dy * t0;
    x1 = ox + dx * t1;
    y1 = oy + dy * t1;
    Some((x0, y0, x1, y1))
}

const SELECTED_LABEL: i32 = 5000;

struct Label {
    prio: i32,
    x: f32,
    y: f32,
    r: f32,
    text: String,
    sub: String,
    color: u32,
}

pub struct Graph {
    pub yaw: f32,
    pub pitch: f32,
    pub zoom: f32,
    pub pan_x: f32,
    pub pan_y: f32,
    pub flat: bool,
    pub routes: bool,
    /// Graph area of the last frame (for input routing).
    pub rect: Option<Rect>,
    pub hover: Option<Node>,
    pub selected: Option<core::net::IpAddr>,
    /// Host hovered in the host list last frame (highlighted like a hover).
    pub linked: Option<core::net::IpAddr>,
    /// A host was picked in the graph: the list scrolls it into view.
    pub reveal: bool,
    focus_pending: bool,
    drag: Option<Drag>,
    last_input: u32,
    last_t: f32,
    gen: u32,
    pts: Vec<Pt>,
}

impl Graph {
    pub fn new() -> Self {
        Graph {
            yaw: 0.6,
            pitch: -0.35,
            zoom: 1.0,
            pan_x: 0.0,
            pan_y: 0.0,
            flat: false,
            routes: false,
            rect: None,
            hover: None,
            selected: None,
            linked: None,
            reveal: false,
            focus_pending: false,
            drag: None,
            last_input: 0,
            last_t: 0.0,
            gen: u32::MAX,
            pts: Vec::new(),
        }
    }

    pub fn toggle_host(&mut self, ip: core::net::IpAddr) {
        self.selected = if self.selected == Some(ip) { None } else { Some(ip) };
        self.focus_pending = self.selected.is_some();
        self.last_input = util::now_ms();
    }

    pub fn reset_view(&mut self) {
        self.focus_pending = false;
        self.zoom = 1.0;
        self.pan_x = 0.0;
        self.pan_y = 0.0;
        self.pitch = if self.flat { 0.0 } else { -0.35 };
        self.yaw = 0.6;
        self.drag = None;
        self.hover = None;
    }

    // ── Input ───────────────────────────────────────────────────────────────

    pub fn contains(&self, x: i32, y: i32) -> bool {
        self.rect.map(|r| r.contains(x, y)).unwrap_or(false)
    }

    pub fn dragging(&self) -> bool {
        self.drag.is_some()
    }

    pub fn mouse_down(&mut self, x: i32, y: i32) -> bool {
        if !self.contains(x, y) {
            return false;
        }
        self.drag = Some(Drag { x, y, sx: x, sy: y, moved: false });
        self.last_input = util::now_ms();
        true
    }

    pub fn mouse_move(&mut self, x: i32, y: i32) {
        let Some(mut d) = self.drag else { return };
        let (dx, dy) = ((x - d.x) as f32, (y - d.y) as f32);
        if (x - d.sx).abs() + (y - d.sy).abs() > 4 {
            d.moved = true;
        }
        if d.moved {
            if self.flat {
                self.pan_x += dx;
                self.pan_y += dy;
            } else {
                self.yaw += dx * 0.009;
                self.pitch = (self.pitch + dy * 0.009).clamp(-1.45, 1.45);
            }
        }
        d.x = x;
        d.y = y;
        self.drag = Some(d);
        self.last_input = util::now_ms();
    }

    /// Ends a drag; returns the node under the cursor for a plain click.
    pub fn mouse_up(&mut self, x: i32, y: i32) -> Option<Node> {
        let d = self.drag.take()?;
        self.last_input = util::now_ms();
        if d.moved || !self.contains(x, y) { None } else { self.hit(x, y) }
    }

    /// Zoom by wheel steps toward the cursor.
    pub fn wheel(&mut self, dz: i32, mx: i32, my: i32) {
        if dz == 0 { return; }
        let f = if dz > 0 { 1.25 } else { 0.8 };
        self.zoom_at(f, mx as f32, my as f32);
    }

    pub fn zoom_by(&mut self, f: f32) {
        if let Some(r) = self.rect {
            self.zoom_at(f, (r.x + r.w / 2) as f32, (r.y + r.h / 2) as f32);
        }
    }

    fn zoom_at(&mut self, f: f32, mx: f32, my: f32) {
        let Some(r) = self.rect else { return };
        let nz = (self.zoom * f).clamp(0.5, 30.0);
        let k = nz / self.zoom;
        let (cx, cy) = ((r.x + r.w / 2) as f32, (r.y + r.h / 2) as f32);
        // Keep the world point under the cursor in place.
        self.pan_x = (mx - cx) - ((mx - cx) - self.pan_x) * k;
        self.pan_y = (my - cy) - ((my - cy) - self.pan_y) * k;
        self.zoom = nz;
        self.last_input = util::now_ms();
    }

    fn hit(&self, x: i32, y: i32) -> Option<Node> {
        let (x, y) = (x as f32, y as f32);
        let mut best: Option<(f32, Node)> = None;
        // Later points are nearer to the viewer: prefer them on ties.
        for p in self.pts.iter() {
            let d = gfx::sqrt((p.x - x) * (p.x - x) + (p.y - y) * (p.y - y));
            if let Node::Host(ip) = p.node {
                if self.selected == Some(ip) && d <= p.r {
                    return Some(p.node);
                }
            }
            let thr = (p.r + 5.0).max(9.0);
            if d <= thr && best.map(|(bd, _)| d <= bd + 1.5).unwrap_or(true) {
                best = Some((d, p.node));
            }
        }
        best.map(|(_, n)| n)
    }

    // ── Drawing ─────────────────────────────────────────────────────────────

    fn project(&self, p: V3, cx: f32, cy: f32, scale: f32, ext: f32) -> P2 {
        if self.flat {
            return P2 { x: cx + self.pan_x + p.x * scale * self.zoom, y: cy + self.pan_y + p.y * scale * self.zoom, f: 1.0, near: 1.0 };
        }
        let (cyw, syw) = (gfx::cos(self.yaw), gfx::sin(self.yaw));
        let (cp, sp) = (gfx::cos(self.pitch), gfx::sin(self.pitch));
        let x1 = p.x * cyw - p.z * syw;
        let z1 = p.x * syw + p.z * cyw;
        let y2 = p.y * cp - z1 * sp;
        let z2 = p.y * sp + z1 * cp;
        let zz = z2 / ext;
        let f = 3.2 / (3.2 + zz);
        P2 {
            x: cx + self.pan_x + x1 * scale * self.zoom * f,
            y: cy + self.pan_y + y2 * scale * self.zoom * f,
            f,
            near: gfx::clamp01((1.0 - zz) / 2.0),
        }
    }

    pub fn draw(&mut self, ui: &mut Ui, r: Rect, hosts: &[Host], gen: u32, scanning: bool) {
        self.rect = Some(r);
        let t = ui.t;
        let dt = (t - self.last_t).clamp(0.0, 0.2);
        self.last_t = t;
        if gen != self.gen {
            self.gen = gen;
            self.selected = None;
            self.reset_view();
        }
        let selected_host = self.selected.and_then(|ip| hosts.iter().find(|h| h.ip == ip));
        let grouped;
        let hosts = if self.routes {
            hosts
        } else {
            grouped = crate::netscan::grouped(hosts);
            grouped.as_slice()
        };
        // The list has an entry per address, while the network layout merges device aliases.
        let sel = selected_host.and_then(|selected| {
            if self.routes { Some(selected.ip) } else {
                hosts.iter().find(|h| h.device_id == selected.device_id).map(|h| h.ip)
            }
        });
        let now = util::now_ms();
        if sel.is_none() && !self.flat && self.drag.is_none() && self.hover.is_none() && now.wrapping_sub(self.last_input) > 2500 {
            self.yaw += dt * 0.16;
        }

        // ── Layout ──────────────────────────────────────────────────────
        let cfg = util::net_cfg();
        let own = cfg.ip;
        let cfg6 = if self.routes { util::net_cfg6() } else { util::NetCfg6::default() };
        let route_config = Config {
            ip4: cfg.ip, mask4: cfg.mask, gw4: cfg.gw,
            ip6: cfg6.global, prefix6: cfg6.prefix, link6: cfg6.link_local, gw6: cfg6.gateway,
        };
        let mut nets: Vec<(Group, Vec<usize>)> = Vec::new();
        for (i, h) in hosts.iter().enumerate() {
            if !(h.alive || !h.ports.is_empty()) {
                continue;
            }
            let key = if self.routes {
                Group::Route(route_config.branch(h.ip))
            } else {
                Group::Network(util::graph_net(h.ip))
            };
            match nets.iter_mut().find(|(k, _)| *k == key) {
                Some((_, v)) => v.push(i),
                None => nets.push((key, alloc::vec![i])),
            }
        }
        nets.sort_by_key(|(k, _)| *k);
        let n_nets = if self.routes {
            nets.iter().filter(|(key, _)| *key != Group::Route(Branch::Direct)).count()
        } else { nets.len() };
        let multi = if self.routes { n_nets != 0 } else { n_nets > 1 };
        let has_hub = |key| multi && key != Group::Route(Branch::Direct);
        let rc = if multi { (1.1 / gfx::sqrt(n_nets as f32)).clamp(0.28, 0.62) } else { 1.0 };
        let hub_r = 1.35;
        let ext = if multi { hub_r + rc } else { 1.0 } * 1.12;
        let scale = r.w.min(r.h) as f32 * 0.46 / ext;
        let (cx, cy) = ((r.x + r.w / 2) as f32, (r.y + r.h / 2) as f32);

        struct HostPos {
            idx: usize,
            hub: usize,
            pos: V3,
            ports: Vec<V3>,
        }
        let mut hubs: Vec<V3> = Vec::new();
        let mut hp: Vec<HostPos> = Vec::new();
        let mut hub_index = 0;
        for (k, (key, list)) in nets.iter().enumerate() {
            let hub = if !has_hub(*key) {
                V3::ZERO
            } else if self.flat {
                ring_pt(hub_index, n_nets).mul(hub_r)
            } else {
                fib(hub_index, n_nets).mul(hub_r)
            };
            if has_hub(*key) { hub_index += 1; }
            hubs.push(hub);
            let rc = if self.routes && !has_hub(*key) { 0.88 } else { rc };
            let m = list.len();
            let base = rc * (1.0 / gfx::sqrt(m as f32)).clamp(0.10, 0.42);
            for (j, &hi) in list.iter().enumerate() {
                let h = &hosts[hi];
                let mut off = if self.flat {
                    vogel(j, m)
                } else if m == 1 && has_hub(*key) {
                    let l = hub.len().max(0.001);
                    hub.mul(1.0 / l)
                } else {
                    fib(j, m)
                };
                off = off.mul(rc);
                let age = now.wrapping_sub(h.found_at);
                let pos = if key.gateway() == Some(h.ip) {
                    hub
                } else {
                    hub.add(off.mul(ease(age as f32 / 900.0)))
                };
                let np = h.ports.len();
                let rp = (base * (0.75 + 0.1 * gfx::sqrt(np as f32))).min(rc * 0.55);
                let ports = h
                    .ports
                    .iter()
                    .enumerate()
                    .map(|(q, p)| {
                        let o = if self.flat { ring_pt(q, np) } else { fib(q, np) };
                        let a = ease(now.wrapping_sub(p.found_at) as f32 / 700.0);
                        pos.add(o.mul(rp * a))
                    })
                    .collect();
                hp.push(HostPos { idx: hi, hub: k, pos, ports });
            }
        }

        if self.focus_pending {
            if let Some(h) = hp.iter().find(|h| Some(hosts[h.idx].ip) == sel) {
                if !self.flat && h.pos.len() > 0.001 {
                    let horizontal = gfx::sqrt(h.pos.x * h.pos.x + h.pos.z * h.pos.z);
                    self.yaw = gfx::atan2(-h.pos.x, -h.pos.z);
                    // Keep a slight angle so the selected host and "Du" stay distinct.
                    self.pitch = (-gfx::atan2(h.pos.y, horizontal) + 0.28).clamp(-1.45, 1.45);
                }
                self.pan_x = 0.0;
                self.pan_y = 0.0;
                let p = self.project(h.pos, cx, cy, scale, ext);
                self.pan_x = cx - p.x;
                self.pan_y = cy - p.y;
                self.focus_pending = false;
            }
        }

        // ── Background: card glass, globe wireframe ─────────────────────
        let fb = &mut ui.fb;
        fb.set_clip(r.x, r.y, r.w, r.h);
        let me = self.project(V3::ZERO, cx, cy, scale, ext);
        let globe_r = if multi { hub_r } else { 1.0 };
        if !self.flat {
            // Meridians and parallels of the globe.
            let segs = 64;
            for ring in 0..7 {
                let mut prev: Option<P2> = None;
                for s in 0..=segs {
                    let a = s as f32 / segs as f32 * gfx::TAU;
                    let p = if ring < 4 {
                        let lon = ring as f32 * gfx::PI / 4.0;
                        V3::new(gfx::cos(a) * gfx::cos(lon), gfx::sin(a), gfx::cos(a) * gfx::sin(lon))
                    } else {
                        let lat = (ring as f32 - 5.0) * 0.55;
                        let rr = gfx::cos(lat);
                        V3::new(rr * gfx::cos(a), gfx::sin(lat), rr * gfx::sin(a))
                    };
                    let q = self.project(p.mul(globe_r), cx, cy, scale, ext);
                    if let Some(pp) = prev {
                        let al = (8.0 + 26.0 * q.near) as u32;
                        if let Some((a0, b0, a1, b1)) = clip_seg(&r, pp.x, pp.y, q.x, q.y) {
                            fb.line1(a0, b0, a1, b1, ui::CYAN_DIM, al);
                        }
                    }
                    prev = Some(q);
                }
            }
        } else {
            for k in 1..=3 {
                let rr = globe_r * k as f32 / 3.0 * scale * self.zoom;
                fb.ring(me.x, me.y, rr, 1.0, ui::CYAN_DIM, 40);
            }
        }
        if scanning {
            for k in 0..3 {
                let ph = (t * 0.6 + k as f32 / 3.0) % 1.0;
                let rr = ph * globe_r * scale * self.zoom;
                fb.ring(me.x, me.y, rr, 2.0, ui::CYAN, ((1.0 - ph) * 90.0) as u32);
            }
        }

        // ── Project everything ──────────────────────────────────────────
        let hub_p: Vec<P2> = hubs.iter().map(|&h| self.project(h, cx, cy, scale, ext)).collect();
        let host_p: Vec<P2> = hp.iter().map(|h| self.project(h.pos, cx, cy, scale, ext)).collect();
        let port_p: Vec<Vec<P2>> = hp.iter().map(|h| h.ports.iter().map(|&p| self.project(p, cx, cy, scale, ext)).collect()).collect();
        let total_ports: usize = hp.iter().map(|h| h.ports.len()).sum();
        let inside = |p: &P2, m: f32| p.x > r.x as f32 - m && p.x < r.right() as f32 + m && p.y > r.y as f32 - m && p.y < r.bottom() as f32 + m;

        // ── Edges ───────────────────────────────────────────────────────
        for (k, hpj) in hub_p.iter().enumerate() {
            if has_hub(nets[k].0) {
                if let Some((a0, b0, a1, b1)) = clip_seg(&r, me.x, me.y, hpj.x, hpj.y) {
                    let color = if matches!(nets[k].0, Group::Route(Branch::Unknown(_))) { ui::TEXT_FAINT } else { ui::TEAL };
                    fb.line(a0, b0, a1, b1, 1.4, color, (60.0 + 90.0 * hpj.near) as u32, true);
                }
            }
            // Mesh between neighbouring hosts of this network.
            let members: Vec<usize> = hp.iter().enumerate().filter(|(_, h)| h.hub == k).map(|(i, _)| i).collect();
            let m = members.len();
            let spacing = if self.flat { 2.6 } else { 3.6 } * rc / gfx::sqrt(m.max(1) as f32);
            for (a, &ia) in members.iter().enumerate() {
                let pa = host_p[ia];
                // Spoke to the hub.
                if nets[k].0.gateway() != Some(hosts[hp[ia].idx].ip) {
                    if let Some((a0, b0, a1, b1)) = clip_seg(&r, hpj.x, hpj.y, pa.x, pa.y) {
                        fb.line1(a0, b0, a1, b1, ui::CYAN, (14.0 + 40.0 * pa.near) as u32);
                    }
                }
                if self.routes { continue; }
                for step in [1usize, 5, 8, 13] {
                    let b = a + step;
                    if b >= m {
                        continue;
                    }
                    let ib = members[b];
                    if hp[ia].pos.sub(hp[ib].pos).len() > spacing {
                        continue;
                    }
                    let pb = host_p[ib];
                    if let Some((a0, b0, a1, b1)) = clip_seg(&r, pa.x, pa.y, pb.x, pb.y) {
                        fb.line1(a0, b0, a1, b1, ui::CYAN_DIM, (10.0 + 45.0 * (pa.near + pb.near) / 2.0) as u32);
                    }
                }
            }
        }
        for (i, h) in hp.iter().enumerate() {
            let pa = host_p[i];
            let host = &hosts[h.idx];
            for (q, pq) in port_p[i].iter().enumerate() {
                let c = port_color(host.ports[q].port, &host.ports[q].service);
                if let Some((a0, b0, a1, b1)) = clip_seg(&r, pa.x, pa.y, pq.x, pq.y) {
                    fb.line1(a0, b0, a1, b1, c, (40.0 + 100.0 * pq.near) as u32);
                }
                // Discovery pulse travelling from "Du" to the new port.
                let age = now.wrapping_sub(host.ports[q].found_at);
                if age < 1600 && !self.routes {
                    let s = age as f32 / 1600.0;
                    let x = me.x + (pq.x - me.x) * s;
                    let y = me.y + (pq.y - me.y) * s;
                    fb.glow(x, y, 9.0, c, 0.9 * (1.0 - s * 0.5));
                }
            }
        }

        // ── Nodes, back to front ────────────────────────────────────────
        self.pts.clear();
        enum Item {
            Me,
            Hub(usize),
            Host(usize),
            Port(usize, usize),
        }
        let mut items: Vec<(f32, Item)> = Vec::new();
        let scanned_gateway = |key: Group, list: &[usize]| {
            key.gateway().map(|ip| list.iter().any(|&i| hosts[i].ip == ip)).unwrap_or(false)
        };
        for (k, (key, list)) in nets.iter().enumerate() {
            if has_hub(*key) && !scanned_gateway(*key, list) {
                items.push((hub_p[k].near, Item::Hub(k)));
            }
        }
        // Normalized depth is 0..1. Paint the local origin above it, then the selection.
        items.push((2.0, Item::Me));
        for i in 0..hp.len() {
            let depth = if sel == Some(hosts[hp[i].idx].ip) { 3.0 } else { host_p[i].near };
            items.push((depth, Item::Host(i)));
            for q in 0..port_p[i].len() {
                items.push((port_p[i][q].near, Item::Port(i, q)));
            }
        }
        items.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(core::cmp::Ordering::Equal));
        let zs = gfx::sqrt(self.zoom).min(3.0);
        let hov = self.hover;
        let linked = self.linked.take();
        let mut marker_bounds = None;
        for (_, it) in items.iter() {
            match *it {
                Item::Me => {
                    if !inside(&me, 30.0) { continue; }
                    let pulse = 0.5 + 0.5 * gfx::sin(t * 2.2);
                    let rr = 7.0 * zs;
                    fb.glow(me.x, me.y, rr * 6.0, ui::CYAN, 0.55 + 0.25 * pulse);
                    fb.glow(me.x, me.y, rr * 2.5, rgb(220, 250, 255), 0.7);
                    fb.disc(me.x, me.y, rr, rgb(235, 252, 255), 255);
                    fb.arc(me.x, me.y, rr + 7.0, 1.5, t * 1.6, 1.8, ui::CYAN, 200, false);
                    fb.arc(me.x, me.y, rr + 7.0, 1.5, t * 1.6 + gfx::PI, 1.8, ui::CYAN, 200, false);
                    self.pts.push(Pt { node: Node::Me, x: me.x, y: me.y, r: rr });
                }
                Item::Hub(k) => {
                    let p = hub_p[k];
                    if !inside(&p, 20.0) {
                        continue;
                    }
                    let rr = 8.0 * p.f * zs;
                    let color = if matches!(nets[k].0, Group::Route(Branch::Unknown(_))) { ui::TEXT_DIM } else { ui::TEAL };
                    fb.glow(p.x, p.y, rr * 3.0, color, 0.5 + 0.2 * gfx::sin(t * 2.0 + k as f32));
                    fb.ring(p.x, p.y, rr, 2.0, color, 230);
                    fb.disc(p.x, p.y, rr * 0.45, rgb(200, 255, 240), 240);
                    self.pts.push(Pt { node: nets[k].0.node(), x: p.x, y: p.y, r: rr });
                }
                Item::Host(i) => {
                    let p = host_p[i];
                    if !inside(&p, 20.0) {
                        continue;
                    }
                    let host = &hosts[hp[i].idx];
                    let np = host.ports.len();
                    let gateway = nets[hp[i].hub].0.gateway() == Some(host.ip);
                    let base = if gateway { 8.0 } else if np > 0 { 3.6 + (np.min(12) as f32) * 0.35 } else { 2.6 };
                    let selected = sel == Some(host.ip);
                    let rr = if selected { (base * p.f * zs).max(9.0) } else { base * p.f * zs };
                    let a = (90.0 + 165.0 * p.near) as u32;
                    let is_self = host.ip == core::net::IpAddr::from(own);
                    let col = if gateway || is_self { ui::TEAL } else if np > 0 { rgb(150, 230, 255) } else { ui::CYAN_DIM };
                    if np > 0 || is_self {
                        fb.glow(p.x, p.y, rr * 3.2, ui::CYAN, 0.25 + 0.45 * p.near);
                    }
                    fb.disc(p.x, p.y, rr, if selected { ui::CYAN } else { col }, if selected { 255 } else { a });
                    if gateway { fb.ring(p.x, p.y, rr + 3.0, 2.0, ui::TEAL, 230); }
                    if host.ports.iter().any(risky) {
                        fb.ring(p.x, p.y, rr + 3.0, 1.5, ui::ORANGE, a);
                    }
                    let hot = hov == Some(Node::Host(host.ip)) || linked == Some(host.ip);
                    if selected {
                        // Target lock: ring plus corner brackets.
                        let sp = (t * 1.2) % 1.0;
                        fb.ring(p.x, p.y, rr + 6.0, 1.6, ui::TEXT, 230);
                        fb.ring(p.x, p.y, rr + 6.0 + sp * 14.0, 1.2, ui::CYAN, ((1.0 - sp) * 200.0) as u32);
                        let br = rr + 14.0;
                        let pad = br as i32 + 2;
                        marker_bounds = Some(Rect::new(p.x as i32 - pad, p.y as i32 - pad, 2 * pad + 1, 2 * pad + 1));
                        for (sx, sy) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
                            fb.line(p.x + sx * br, p.y + sy * br, p.x + sx * (br - 6.0), p.y + sy * br, 1.4, rgb(200, 250, 255), 230, false);
                            fb.line(p.x + sx * br, p.y + sy * br, p.x + sx * br, p.y + sy * (br - 6.0), 1.4, rgb(200, 250, 255), 230, false);
                        }
                    } else if hot {
                        let pulse = 0.5 + 0.5 * gfx::sin(t * 5.0);
                        fb.ring(p.x, p.y, rr + 6.0 + pulse * 3.0, 1.6, ui::TEXT, 220);
                    }
                    let ip = if selected { self.selected.unwrap_or(host.ip) } else { host.ip };
                    self.pts.push(Pt { node: Node::Host(ip), x: p.x, y: p.y, r: rr });
                }
                Item::Port(i, q) => {
                    let p = port_p[i][q];
                    if !inside(&p, 10.0) {
                        continue;
                    }
                    let host = &hosts[hp[i].idx];
                    let pr = &host.ports[q];
                    let c = port_color(pr.port, &pr.service);
                    let rr = 2.4 * p.f * zs;
                    let a = (80.0 + 175.0 * p.near) as u32;
                    fb.glow(p.x, p.y, rr * 3.0, c, 0.2 + 0.4 * p.near);
                    if pr.proto == Proto::Udp {
                        fb.ring(p.x, p.y, rr, 1.4, c, a);
                    } else {
                        fb.disc(p.x, p.y, rr, c, a);
                    }
                    if hov == Some(Node::Port(pr.address, pr.port, pr.proto)) {
                        fb.ring(p.x, p.y, rr + 4.0, 1.4, ui::TEXT, 230);
                    }
                    self.pts.push(Pt { node: Node::Port(pr.address, pr.port, pr.proto), x: p.x, y: p.y, r: rr });
                }
            }
        }
        // Hover from the fresh projection.
        let (mx, my) = (ui.mx, ui.my);
        self.hover = if r.contains(mx, my) && self.drag.map(|d| !d.moved).unwrap_or(true) { self.hit(mx, my) } else { None };

        // ── Labels ──────────────────────────────────────────────────────
        let mut labels: Vec<Label> = Vec::new();
        labels.push(Label {
            prio: 900,
            x: me.x,
            y: me.y,
            r: 14.0,
            text: String::from("Du"),
            sub: if multi || self.routes { util::ip_str(&own) } else {
                let key = nets.first().and_then(|n| match n.0 { Group::Network(key) => Some(key), _ => None });
                format!("{} · {}", util::ip_str(&own), net_label(key))
            },
            color: ui::TEXT,
        });
        if multi {
            for (k, (key, list)) in nets.iter().enumerate() {
                if !has_hub(*key) || scanned_gateway(*key, list) { continue; }
                let p = hub_p[k];
                let open: usize = list.iter().map(|&i| hosts[i].ports.len()).sum();
                labels.push(Label {
                    prio: 800 + (p.near * 50.0) as i32,
                    x: p.x,
                    y: p.y,
                    r: 10.0,
                    text: match key {
                        Group::Network(key) => net_label(Some(*key)),
                        Group::Route(branch) => branch_title(*branch),
                    },
                    sub: match key {
                        Group::Route(Branch::Gateway(_)) => format!("Standard-Gateway · {} Hosts", list.len()),
                        Group::Route(Branch::Unknown(_)) => format!("{} Hosts · Pfad unbekannt", list.len()),
                        _ => format!("{} {} · {} offen", list.len(), if list.len() == 1 { "Host" } else { "Hosts" }, open),
                    },
                    color: if matches!(key, Group::Route(Branch::Unknown(_))) { ui::TEXT_DIM } else { ui::TEAL },
                });
            }
        }
        let show_ports = self.zoom >= 1.8 || total_ports <= 24;
        for (i, h) in hp.iter().enumerate() {
            let host = &hosts[h.idx];
            let p = host_p[i];
            let hot = sel == Some(host.ip) || hov == Some(Node::Host(host.ip));
            let gateway = nets[h.hub].0.gateway() == Some(host.ip);
            if !gateway && !hot && p.near < 0.32 {
                continue;
            }
            let np = host.ports.len();
            let mut prio = (if gateway { 850 } else { 300 }) + 10 * np.min(20) as i32 + (p.near * 100.0) as i32;
            if hot {
                prio += 2000;
            }
            let selected = sel == Some(host.ip);
            // Use the address the user picked even if this node represents several addresses.
            let display = if selected { selected_host.unwrap_or(host) } else { host };
            let sub = if gateway {
                format!("Standard-Gateway · {} offen", np)
            } else if !display.name.is_empty() && np > 0 {
                format!("{} · {} offen", display.ip, np)
            } else if !display.name.is_empty() {
                format!("{}", display.ip)
            } else if np > 0 {
                format!("{} offen", np)
            } else {
                String::new()
            };
            labels.push(Label {
                prio: if selected { SELECTED_LABEL } else { prio },
                x: p.x,
                y: p.y,
                r: if selected { marker_bounds.map_or(12.0, |r| r.w as f32 * 0.5) } else { 6.0 * p.f * zs },
                text: if gateway { format!("{}", display.ip) } else { display.title() },
                sub,
                color: if gateway { ui::TEAL } else if np > 0 { ui::TEXT } else { ui::TEXT_DIM },
            });
            if show_ports || hot {
                for (q, pr) in host.ports.iter().enumerate() {
                    let pp = port_p[i][q];
                    let phot = hov == Some(Node::Port(pr.address, pr.port, pr.proto));
                    if !hot && !phot && pp.near < 0.4 {
                        continue;
                    }
                    let txt = if pr.service.is_empty() {
                        format!("{}/{}", pr.port, proto_str(pr.proto))
                    } else {
                        format!("{}/{} {}", pr.port, proto_str(pr.proto), pr.service)
                    };
                    labels.push(Label {
                        prio: 100 + (pp.near * 80.0) as i32 + if hot { 1200 } else { 0 } + if phot { 3000 } else { 0 },
                        x: pp.x,
                        y: pp.y,
                        r: 4.0,
                        text: txt,
                        sub: String::new(),
                        color: port_color(pr.port, &pr.service),
                    });
                }
            }
        }
        labels.sort_by(|a, b| b.prio.cmp(&a.prio));
        let mut placed: Vec<Rect> = Vec::new();
        if let Some(marker) = marker_bounds {
            placed.push(marker);
        }
        // Keep the overlay controls free.
        placed.push(Rect::new(r.right() - 330, r.y, 330, 44));
        if self.routes {
            placed.push(Rect::new(r.x, r.y, r.w, 24));
        }
        placed.push(Rect::new(r.x, r.bottom() - 30, r.w, 30));
        let mut shown = 0;
        for (n, l) in labels.iter().enumerate() {
            if shown >= 70 || n > 320 {
                break;
            }
            let est = |s: &str, size: f32| (s.chars().count() as f32 * size * 0.56) as i32 + 4;
            let selected = l.prio == SELECTED_LABEL;
            let w = if selected {
                let measured = Fb::text_w(&l.text, 12, FONT_BOLD).max(Fb::text_w(&l.sub, 10, FONT_REG));
                (measured + 14).min((r.w / 2 - l.r as i32 - 12).max(30))
            } else { est(&l.text, 12.0).max(if l.sub.is_empty() { 0 } else { est(&l.sub, 10.0) }) + 10 };
            let h = if l.sub.is_empty() { 18 } else { 30 };
            let gap = l.r as i32 + 6;
            let cands = [
                Rect::new(l.x as i32 + gap, l.y as i32 - h / 2, w, h),
                Rect::new(l.x as i32 - gap - w, l.y as i32 - h / 2, w, h),
                Rect::new(l.x as i32 - w / 2, l.y as i32 - gap - h, w, h),
                Rect::new(l.x as i32 - w / 2, l.y as i32 + gap, w, h),
            ];
            let inner = r.inset(4);
            let Some(lr) = cands.iter().copied().find(|c| {
                c.x >= inner.x && c.y >= inner.y && c.right() <= inner.right() && c.bottom() <= inner.bottom() && !placed.iter().any(|p| overlaps(p, c))
            }) else {
                continue;
            };
            placed.push(Rect::new(lr.x - 2, lr.y - 2, lr.w + 4, lr.h + 4));
            shown += 1;
            if selected {
                fb.rrect(lr.x, lr.y, lr.w, lr.h, 6, rgb(9, 53, 83), 255);
                fb.rrect_stroke(lr.x, lr.y, lr.w, lr.h, 6, 1, ui::CYAN, 255);
                fb.text_fit(lr.x + 6, lr.y + 2, 12, FONT_BOLD, ui::TEXT, &l.text, lr.w - 12);
                fb.text_fit(lr.x + 6, lr.y + 16, 10, FONT_REG, ui::TEXT, &l.sub, lr.w - 12);
                continue;
            }
            fb.rrect(lr.x, lr.y, lr.w, lr.h, 6, rgb(2, 12, 26), 170);
            fb.text(lr.x + 5, lr.y + 2, 12, FONT_BOLD, l.color, &l.text);
            if !l.sub.is_empty() {
                fb.text(lr.x + 5, lr.y + 16, 10, FONT_REG, ui::TEXT_DIM, &l.sub);
            }
        }
        fb.reset_clip();
    }

    /// Hover card with the details of the node under the cursor.
    pub fn draw_tooltip(&self, ui: &mut Ui, hosts: &[Host]) {
        let (Some(node), Some(r)) = (self.hover, self.rect) else { return };
        if self.dragging() {
            return;
        }
        let mut lines: Vec<(String, u32, u16, u32)> = Vec::new();
        let host_of = |ip: core::net::IpAddr| hosts.iter().find(|h| h.ip == ip);
        match node {
            Node::Me => {
                let cfg = util::net_cfg();
                lines.push((String::from("Du – dieser Rechner"), ui::TEXT, 14, FONT_BOLD));
                lines.push((util::ip_str(&cfg.ip), ui::CYAN, 13, FONT_MONO));
                lines.push((format!("Netz {}", util::own_subnet()), ui::TEXT_DIM, 12, FONT_REG));
                lines.push((String::from(if util::is_root() { "Läuft als root" } else { "Läuft als Benutzer" }), ui::TEXT_FAINT, 11, FONT_REG));
            }
            Node::Net(key) => {
                let list: Vec<&Host> = hosts.iter().filter(|h| (h.alive || !h.ports.is_empty()) && util::graph_net(h.ip) == key).collect();
                let open: usize = list.iter().map(|h| h.ports.len()).sum();
                lines.push((net_label(Some(key)), ui::TEAL, 14, FONT_BOLD));
                lines.push((format!("{} aktive Hosts · {} offene Ports", list.len(), open), ui::TEXT, 12, FONT_REG));
                lines.push((String::from(if util::is_local_ip(key.0) { "Eigenes Netz" } else { "Fremdes Netz" }), ui::TEXT_DIM, 11, FONT_REG));
            }
            Node::Branch(branch) => {
                lines.push((branch_title(branch), ui::TEAL, 14, FONT_BOLD));
                let hint = match branch {
                    Branch::Gateway(_) => "Standard-Gateway laut Netzkonfiguration",
                    Branch::Unknown(_) => "Kein bekannter nächster Router",
                    Branch::Direct => "Direkt im eigenen Netz",
                };
                lines.push((String::from(hint), ui::TEXT, 12, FONT_REG));
                lines.push((String::from("Pfad abgeleitet · keine Traceroute-Messung"), ui::TEXT_DIM, 11, FONT_REG));
            }
            Node::Host(ip) => {
                let Some(h) = host_of(ip) else { return };
                lines.push((h.title(), ui::TEXT, 14, FONT_BOLD));
                for address in hosts.iter().filter(|a|a.device_id==h.device_id){lines.push((format!("{} · {}",address.ip,if address.ip.is_ipv4(){"IPv4"}else{"IPv6"}),ui::CYAN,13,FONT_MONO));}
                if !h.name.is_empty() && !h.name_src.is_empty() {
                    lines.push((format!("Name via {}", h.name_src), ui::TEXT_FAINT, 11, FONT_REG));
                }
                if h.mac != [0; 6] {
                    lines.push((format!("{}  {}", util::mac_str(&h.mac), h.vendor), ui::TEXT_DIM, 11, FONT_REG));
                }
                lines.push((
                    if h.rtt_us != u32::MAX { format!("Antwortzeit {}", util::fmt_us(h.rtt_us)) } else { String::from("Keine Ping-Antwort") },
                    ui::TEXT_DIM,
                    11,
                    FONT_REG,
                ));
                let np = h.ports.len();
                lines.push((
                    format!("{} {}  ·  {} zu  ·  {} gefiltert", np, if np == 1 { "offener Port" } else { "offene Ports" }, h.closed, h.filtered),
                    ui::TEXT,
                    12,
                    FONT_BOLD,
                ));
                for p in h.ports.iter().take(9) {
                    let mut s = format!("{:>5}/{}  {}", p.port, proto_str(p.proto), ui::or_dash(&p.service));
                    if !p.banner.is_empty() {
                        s.push_str("  ");
                        s.push_str(&p.banner);
                    }
                    lines.push((s, port_color(p.port, &p.service), 11, FONT_MONO));
                }
                if np > 9 {
                    lines.push((format!("… und {} weitere", np - 9), ui::TEXT_FAINT, 11, FONT_REG));
                }
                lines.push((String::from(if self.selected == Some(ip) { "Klick: Markierung aufheben" } else { "Klick: Host markieren" }), ui::TEXT_FAINT, 11, FONT_REG));
            }
            Node::Port(ip, port, proto) => {
                let Some(h) = host_of(ip) else { return };
                let Some(p) = h.ports.iter().find(|p| p.port == port && p.proto == proto) else { return };
                let c = port_color(p.port, &p.service);
                lines.push((format!("{}/{} · {}", p.port, proto_str(p.proto), ui::or_dash(&p.service)), c, 14, FONT_BOLD));
                lines.push((format!("{}  ({})", h.title(), format!("{}", h.ip)), ui::TEXT, 12, FONT_REG));
                if !p.banner.is_empty() {
                    lines.push((p.banner.clone(), ui::TEXT_DIM, 11, FONT_MONO));
                }
                if risky(p) {
                    lines.push((String::from("Hinweis vorhanden · Details mit Klick"), ui::ORANGE, 11, FONT_BOLD));
                }
                if proto == Proto::Tcp {
                    lines.push((String::from("Klick zeigt Portdetails & Aktionen"), ui::TEXT_FAINT, 11, FONT_REG));
                }
            }
        }
        let fb = &mut ui.fb;
        let mut w = 0;
        for (s, _, size, font) in lines.iter() {
            w = w.max(Fb::text_w(s, *size, *font));
        }
        // Keep hover details inside short viewports, including small windows.
        let max_h = (r.h - 16).max(0);
        let mut used = 18;
        let mut count = 0;
        for line in &lines {
            if used + line.2 as i32 + 7 > max_h { break; }
            used += line.2 as i32 + 7;
            count += 1;
        }
        lines.truncate(count);
        if lines.is_empty() { return; }
        let w = (w + 28).clamp(160, 380).min((r.w - 16).max(40));
        let h: i32 = lines.iter().map(|l| l.2 as i32 + 7).sum::<i32>() + 18;
        let mut x = ui.mx + 18;
        let mut y = ui.my + 14;
        if x + w > r.right() - 6 {
            x = ui.mx - 18 - w;
        }
        if y + h > r.bottom() - 6 {
            y = (r.bottom() - 6 - h).max(r.y + 6);
        }
        x = x.max(r.x + 6);
        fb.cover_texts(x, y, w, h);
        fb.rrect_glow(x, y, w, h, 12, 8, ui::CYAN, 60);
        fb.rrect(x, y, w, h, 12, rgb(4, 18, 36), 255);
        fb.rrect_stroke(x, y, w, h, 12, 1, ui::CYAN, 150);
        let mut ly = y + 10;
        for (s, c, size, font) in lines.iter() {
            fb.text_fit(x + 14, ly, *size, *font, *c, s, w - 28);
            ly += *size as i32 + 7;
        }
    }

    /// Overlay controls: view mode, zoom, legend and hints.
    pub fn draw_controls(&mut self, ui: &mut Ui, r: Rect) {
        // Top right: view toggle and zoom.
        let mut x = r.right() - 12;
        let y = r.y + 10;
        let family=crate::address::Family::from_u32(util::VIEW_FAMILY.load(core::sync::atomic::Ordering::Acquire));
        let filter=if family==crate::address::Family::Auto{"Alle"}else{family.label()};
        let items: [(&str, Act, bool); 7] = [
            (filter,Act::GraphFamily,false),
            ("Zentrieren", Act::GraphReset, false),
            ("+", Act::GraphZoom(1), false),
            ("-", Act::GraphZoom(-1), false),
            ("Flach", Act::GraphView(true), self.flat),
            ("3D", Act::GraphView(false), !self.flat),
            ("Pfade", Act::GraphRoutes, self.routes),
        ];
        for (label, act, active) in items.iter() {
            let w = Fb::text_w(label, 12, FONT_BOLD) + 26;
            x -= w;
            ui::chip(ui, x, y, label, *active, *act, true);
            x -= if matches!(act, Act::GraphZoom(-1)) { 14 } else { 6 };
        }
        // Bottom: legend left, hint and zoom right.
        let fb = &mut ui.fb;
        let mut lx = r.x + 14;
        let ly = r.bottom() - 22;
        for (name, c) in LEGEND.iter() {
            let tw = Fb::text_w(name, 11, FONT_REG);
            if lx + tw + 22 > r.right() - 250 {
                break;
            }
            fb.glow(lx as f32 + 4.0, ly as f32 + 7.0, 7.0, *c, 0.5);
            fb.disc(lx as f32 + 4.0, ly as f32 + 7.0, 3.0, *c, 255);
            fb.text(lx + 12, ly, 11, FONT_REG, ui::TEXT_DIM, name);
            lx += tw + 26;
        }
        let hint = if self.flat {
            format!("Ziehen: verschieben · Rad: zoomen · ×{:.1}", self.zoom)
        } else {
            format!("Ziehen: drehen · Rad: zoomen · ×{:.1}", self.zoom)
        };
        fb.text_right(r.right() - 14, ly, 11, FONT_REG, ui::TEXT_FAINT, &hint);
    }
}

fn overlaps(a: &Rect, b: &Rect) -> bool {
    a.x < b.right() && b.x < a.right() && a.y < b.bottom() && b.y < a.bottom()
}

fn branch_title(branch: Branch) -> String {
    match branch {
        Branch::Direct => String::from("Direkt"),
        Branch::Gateway(ip) => format!("{}", ip),
        Branch::Unknown(v6) => String::from(if v6 { "IPv6-Pfad unbekannt" } else { "IPv4-Pfad unbekannt" }),
    }
}

fn net_label(key: Option<(core::net::IpAddr, u8)>) -> String {
    match key {
        Some(k) => format!("{}/{}", k.0, k.1),
        None => String::new(),
    }
}
