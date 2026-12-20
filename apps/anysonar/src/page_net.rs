//! "Mein Netzwerk": own interfaces, public IP, live throughput and the
//! TCP connections this machine currently holds.

use crate::diag::{self, IfInfo};
use crate::gfx::{rgb, Fb, FONT_BOLD, FONT_MONO, FONT_REG};
use crate::page_diag::globe;
use crate::page_sonar::header;
use crate::ui::{self, Act, BtnStyle, Rect};
use crate::{geo, util, wan, App};
use anyos_std::{format, String, Vec};

const RATE_KEEP: usize = 90;

/// Connection list sort keys.
const C_REMOTE: u8 = 0;
const C_PORT: u8 = 1;
const C_STATE: u8 = 2;
const C_LAND: u8 = 3;

pub struct NetPage {
    info: Option<IfInfo>,
    info_at: u32,
    last_stats: Option<(u64, u64, u32)>,
    rx_rate: Vec<u32>,
    tx_rate: Vec<u32>,
    totals: (u64, u64, u64, u64),
    tcp: (u64, u64, u32, u64),
    conns: Vec<anyos_std::net::TcpConnInfo>,
    pub conn_scroll: usize,
}

impl NetPage {
    pub fn new() -> Self {
        NetPage {
            info: None,
            info_at: 0,
            last_stats: None,
            rx_rate: Vec::new(),
            tx_rate: Vec::new(),
            totals: (0, 0, 0, 0),
            tcp: (0, 0, 0, 0),
            conns: Vec::new(),
            conn_scroll: 0,
        }
    }

    pub fn enter(&mut self, pool: &mut util::Pool) {
        self.info_at = 0;
        let p = diag::PUBLIC.lock();
        let need = p.ip.is_empty() && !p.busy;
        drop(p);
        if need {
            diag::public_ip_start(pool);
        }
    }

    /// Refresh cached data once per second.
    fn tick(&mut self) {
        let now = util::now_ms();
        if self.info_at != 0 && now.wrapping_sub(self.info_at) < 1000 {
            return;
        }
        self.info_at = now;
        self.info = Some(diag::read_ifaces());
        self.conns = anyos_std::net::tcp_list();
        if let Some(s) = anyos_std::net::net_stats() {
            if let Some((rx, tx, at)) = self.last_stats {
                let dt = now.wrapping_sub(at).max(1) as u64;
                let r = (s.rx_bytes.saturating_sub(rx) * 1000 / dt) as u32;
                let t = (s.tx_bytes.saturating_sub(tx) * 1000 / dt) as u32;
                self.rx_rate.push(r);
                self.tx_rate.push(t);
                if self.rx_rate.len() > RATE_KEEP {
                    self.rx_rate.remove(0);
                    self.tx_rate.remove(0);
                }
            }
            self.last_stats = Some((s.rx_bytes, s.tx_bytes, now));
            self.totals = (s.rx_bytes, s.tx_bytes, s.rx_packets, s.tx_packets);
            self.tcp = (s.tcp_active_opens, s.tcp_retransmits, s.tcp_curr_established, s.tcp_segments_recv);
        }
    }
}

pub fn draw(app: &mut App, area: Rect) {
    app.net.tick();
    geo::ensure(&mut app.geo_pool);
    let body = header(app, area, "Mein Netzwerk", "Eigene Schnittstellen, öffentliche IP, Datenverkehr und aktive Verbindungen");
    let busy = diag::PUBLIC.lock().busy;
    let br = Rect::new(area.right() - 190, area.y + 6, 190, 38);
    ui::button(&mut app.ui, br, if busy { "Ermittle…" } else { "Öffentliche IP neu" }, Act::PublicIp, BtnStyle::Secondary, !busy);
    ui::button(&mut app.ui, Rect::new(br.x - 8 - 150, br.y, 150, 38), "Länderdaten", Act::TraceSettings, BtnStyle::Secondary, true);

    let Some(info) = app.net.info.take() else { return };
    let t = app.ui.t;

    // Hero: globe + public identity.
    let wan_in = wan::inputs();
    let verdict = crate::wan_rules::evaluate(&wan_in);
    let (verdict_text, verdict_col) = wan::describe(&wan_in, verdict);
    let hero_h = 236;
    let hero = Rect::new(body.x, body.y, body.w, hero_h);
    ui::card(&mut app.ui, hero, "");
    {
        let fb = &mut app.ui.fb;
        let compact = hero.w < 900;
        let verdict_y = hero.y + 164;
        let gr = if compact { 58.0 } else { 74.0 };
        let gcx = hero.x as f32 + if compact { 30.0 } else { 70.0 } + gr;
        let gcy = hero.y as f32 + hero_h as f32 / 2.0;
        globe(fb, gcx, gcy, gr, t, 0xC0FFEE);
        let x = (gcx + gr + if compact { 44.0 } else { 60.0 }) as i32;
        let (pip, src, err, pbusy) = {
            let p = diag::PUBLIC.lock();
            (p.ip.clone(), p.source.clone(), p.error, p.busy)
        };
        fb.text(x, hero.y + 30, 11, FONT_BOLD, ui::TEXT_FAINT, "ÖFFENTLICHE IP-ADRESSE");
        let (pv, pc) = if !pip.is_empty() {
            (pip.clone(), ui::TEXT)
        } else if pbusy {
            (String::from("wird ermittelt…"), ui::CYAN)
        } else if err {
            (String::from("nicht erreichbar"), ui::RED)
        } else {
            (String::from("—"), ui::TEXT_DIM)
        };
        fb.text(x, hero.y + 48, 34, FONT_BOLD, pc, &pv);
        // Country of the public IP, then where it came from.
        let mut sx0 = x;
        if let Ok(ip) = pip.parse::<core::net::IpAddr>() {
            let w = geo::draw_tag(fb, x, hero.y + 92, ip, true, 260);
            if w > 0 {
                sx0 = x + w + 10;
            }
        }
        if !src.is_empty() {
            fb.text(sx0, hero.y + 93, 11, FONT_REG, ui::TEXT_FAINT, &format!("{}ermittelt über {}", if sx0 > x { "· " } else { "" }, src));
        }
        let cfg = info.cfg;
        let link = cfg.link && cfg.ip != [0; 4];
        let col = if link { ui::GREEN } else { ui::RED };
        let lx = x;
        let ly = hero.y + 128;
        ui::pill(fb, lx, ly, if link { "LINK AKTIV" } else { "KEIN LINK" }, col);
        let w2 = Fb::text_w(if link { "LINK AKTIV" } else { "KEIN LINK" }, 11, FONT_BOLD) + 24;
        let mut px = lx + w2;
        if !info.driver.is_empty() {
            let d = format!("Treiber {}", info.driver);
            ui::pill(fb, px, ly, &d, ui::CYAN);
            px += Fb::text_w(&d, 11, FONT_BOLD) + 24;
        }
        // Local address as a pill; the interface card has the details.
        let local = format!("LAN {}/{}", util::ip_str(&cfg.ip), util::prefix_len(&cfg.mask));
        let lw = Fb::text_w(&local, 11, FONT_BOLD) + 24;
        let chart_x = (x + Fb::text_w(&pv, 34, FONT_BOLD).max(230) + 30).max(hero.x + hero.w / 2 + 40);
        if px + lw < chart_x - 12 || hero.right() - 24 - chart_x <= 110 {
            ui::pill(fb, px, ly, &local, ui::TEXT_DIM);
        }
        // Traffic sparkline on the right side of the hero.
        let info_w = Fb::text_w(&pv, 34, FONT_BOLD).max(230);
        let sx = (x + info_w + 30).max(hero.x + hero.w / 2 + 40);
        let sw = hero.right() - 24 - sx;
        if sw > 110 {
            let last_rx = app.net.rx_rate.last().copied().unwrap_or(0);
            let last_tx = app.net.tx_rate.last().copied().unwrap_or(0);
            let rx_s = format!("↓ {}", util::fmt_rate(last_rx as u64));
            let tx_s = format!("↑ {}", util::fmt_rate(last_tx as u64));
            fb.text_fit(sx, hero.y + 30, 11, FONT_BOLD, ui::TEXT_FAINT, "DATENVERKEHR LIVE", sw);
            // Rates side by side when there is room, else stacked.
            let stacked = sw < 240;
            fb.text(sx, hero.y + 48, 15, FONT_BOLD, ui::TEAL, &rx_s);
            let gy = if stacked {
                fb.text(sx, hero.y + 68, 15, FONT_BOLD, ui::VIOLET, &tx_s);
                hero.y + 96
            } else {
                fb.text(sx + sw / 2, hero.y + 48, 15, FONT_BOLD, ui::VIOLET, &tx_s);
                hero.y + 78
            };
            let gr = Rect::new(sx, gy, sw, verdict_y - 14 - gy);
            rate_chart(fb, gr, &app.net.rx_rate, &app.net.tx_rate);
        }
    }

    // Access check: does the public IP belong to this connection?
    {
        let compact = hero.w < 900;
        let gr = if compact { 58.0 } else { 74.0 };
        let x = (hero.x as f32 + if compact { 30.0 } else { 70.0 } + 2.0 * gr + if compact { 44.0 } else { 60.0 }) as i32;
        let y = hero.y + 176;
        let router_busy = wan::ROUTER.lock().busy;
        let home = wan::home_str();
        // "Remember" only without a stronger reference; "forget" once set.
        let (btn, act) = if !home.is_empty() {
            (Some("Gemerktes Land vergessen"), Act::WanForget)
        } else if wan_in.public_cc.is_some() && verdict == crate::wan_rules::Verdict::Unknown {
            (Some("Als Anschlussland merken"), Act::WanRemember)
        } else {
            (None, Act::Noop)
        };
        let bw = btn.map(|b| Fb::text_w(b, 12, FONT_BOLD) + 28).unwrap_or(0);
        let text = if verdict_text.is_empty() && router_busy { String::from("Frage den Router nach seiner WAN-Adresse…") } else { verdict_text };
        let tw = hero.right() - 24 - x - if bw > 0 { bw + 12 } else { 0 };
        if !text.is_empty() {
            app.ui.fb.text(x, y - 12, 11, FONT_BOLD, ui::TEXT_FAINT, "ANSCHLUSS");
            if let Some((b, bc)) = wan::badge(verdict) {
                ui::pill(&mut app.ui.fb, x + Fb::text_w("ANSCHLUSS", 11, FONT_BOLD) + 12, y - 17, b, bc);
            }
            // Up to two lines; the second ends in an ellipsis if needed.
            let lines = word_wrap(&text, tw);
            for (i, l) in lines.iter().take(2).enumerate() {
                let l = if i == 1 && lines.len() > 2 { format!("{} …", l) } else { l.clone() };
                app.ui.fb.text_fit(x, y + 4 + i as i32 * 16, 12, FONT_REG, verdict_col, &l, tw);
            }
        }
        if let Some(b) = btn {
            ui::button(&mut app.ui, Rect::new(hero.right() - 24 - bw, y - 8, bw, 30), b, act, BtnStyle::Secondary, true);
        }
    }

    // Detail cards.
    let top = body.y + hero_h + 14;
    let ch = body.bottom() - top;
    let cw = (body.w - 28) / 3;
    let c1 = Rect::new(body.x, top, cw, ch);
    let c2 = Rect::new(body.x + cw + 14, top, cw, ch);
    let c3 = Rect::new(body.x + 2 * (cw + 14), top, body.right() - body.x - 2 * (cw + 14), ch);

    // Interfaces.
    let c = ui::card(&mut app.ui, c1, "SCHNITTSTELLEN");
    {
        let fb = &mut app.ui.fb;
        let cfg = info.cfg;
        let mut y = c.y;
        let rows: Vec<(&str, String)> = alloc::vec![
            ("IPv4-ADRESSE", util::ip_str(&cfg.ip)),
            ("SUBNETZMASKE", format!("{}  (/{})", util::ip_str(&cfg.mask), util::prefix_len(&cfg.mask))),
            ("STANDARD-GATEWAY", util::ip_str(&cfg.gw)),
            ("DNS-SERVER", util::ip_str(&cfg.dns)),
            ("MAC-ADRESSE", util::mac_str(&cfg.mac)),
            ("IPv6 LINK-LOCAL", ui::or_dash(&info.v6_link)),
            ("IPv6 GLOBAL", ui::or_dash(&info.v6_global)),
        ];
        for (l, v) in rows {
            if y + 32 > c.bottom() {
                break;
            }
            ui::label_value(fb, c.x, y, c.w, l, &v, ui::TEXT);
            y += 38;
        }
        if y + 26 < c.bottom() {
            let mut x = c.x;
            for f in &info.ifaces {
                let label = if f.ip == [0; 4] {
                    format!("{} · {}", f.name, f.method)
                } else {
                    format!("{} · {} · {}", f.name, f.method, util::ip_str(&f.ip))
                };
                let w = Fb::text_w(&label, 11, FONT_BOLD) + 22;
                if x + w > c.right() {
                    break;
                }
                ui::pill(fb, x, y + 4, &label, if f.method == "Loopback" { ui::TEXT_DIM } else { ui::TEAL });
                x += w;
            }
            y += 30;
        }
        if let Some((ssid, ch, conn)) = &info.wifi {
            if y + 32 < c.bottom() {
                let v = if *conn { format!("{}  (Kanal {})", ssid, ch) } else { String::from("nicht verbunden") };
                ui::label_value(fb, c.x, y, c.w, "WLAN", &v, if *conn { ui::GREEN } else { ui::TEXT_DIM });
            }
        }
    }

    // Statistics.
    let c = ui::card(&mut app.ui, c2, "STATISTIK");
    {
        let fb = &mut app.ui.fb;
        let (rx, tx, rxp, txp) = app.net.totals;
        let (opens, retrans, est, segs) = app.net.tcp;
        let tiles: [(&str, String, u32); 6] = [
            ("EMPFANGEN", util::fmt_bytes(rx), ui::TEAL),
            ("GESENDET", util::fmt_bytes(tx), ui::VIOLET),
            ("PAKETE ↓", format!("{}", rxp), ui::TEXT),
            ("PAKETE ↑", format!("{}", txp), ui::TEXT),
            ("TCP AKTIV", format!("{}", est), ui::GREEN),
            ("RETRANSMITS", format!("{}", retrans), if retrans > 0 && segs > 0 && retrans * 100 / segs.max(1) > 2 { ui::YELLOW } else { ui::TEXT }),
        ];
        let tw = (c.w - 10) / 2;
        for (i, (l, v, col)) in tiles.iter().enumerate() {
            let x = c.x + (i % 2) as i32 * (tw + 10);
            let y = c.y + (i / 2) as i32 * 66;
            if y + 58 > c.bottom() {
                break;
            }
            fb.rrect(x, y, tw, 58, 10, ui::PANEL_HI, 140);
            fb.text(x + 12, y + 9, 10, FONT_BOLD, ui::TEXT_FAINT, l);
            let mut size = 18u16;
            while size > 12 && Fb::text_w(v, size, FONT_BOLD) > tw - 20 {
                size -= 1;
            }
            fb.text_fit(x + 12, y + 26 + (18 - size as i32) / 2, size, FONT_BOLD, *col, v, tw - 20);
        }
        let y = c.y + 3 * 66 + 4;
        if y + 20 < c.bottom() {
            fb.text_fit(c.x, y, 11, FONT_REG, ui::TEXT_FAINT, &format!("{} ausgehende TCP-Verbindungen seit Systemstart", opens), c.w);
        }
    }

    // Active connections.
    let c = ui::card(&mut app.ui, c3, "AKTIVE VERBINDUNGEN");
    let mut conns: Vec<_> = app.net.conns.iter().filter(|cn| cn.state != 0).collect();
    {
        let n = format!("{}", conns.len());
        let nw = Fb::text_w(&n, 11, FONT_BOLD);
        app.ui.fb.text_right(c3.right() - 18, c3.y + 14, 11, FONT_BOLD, ui::CYAN, &n);
        // Sort switches between title and count, when there is room.
        let sort = app.sorts[ui::SORT_CONNS as usize];
        let room = c3.w - 26 - Fb::text_w("AKTIVE VERBINDUNGEN", 12, FONT_BOLD) - nw - 18 - 24;
        if room >= 190 {
            ui::sort_chips(&mut app.ui, c3.right() - 18 - nw - 16, c3.y + 14, &[("Ziel", C_REMOTE), ("Land", C_LAND), ("Port", C_PORT), ("Status", C_STATE)], ui::SORT_CONNS, sort);
        } else if room >= 140 {
            ui::sort_chips(&mut app.ui, c3.right() - 18 - nw - 16, c3.y + 14, &[("Ziel", C_REMOTE), ("Port", C_PORT), ("Status", C_STATE)], ui::SORT_CONNS, sort);
        }
        let land = |cn: &anyos_std::net::TcpConnInfo| -> String {
            match geo::country(core::net::IpAddr::V4(cn.remote_ip.into())) {
                Some(c) => geo::name(c),
                None => String::new(),
            }
        };
        ui::apply_sort(
            &mut conns,
            sort,
            |cn, k| (k == C_REMOTE && cn.remote_ip == [0; 4]) || (k == C_LAND && land(cn).is_empty()),
            |a, b, k| match k {
                C_REMOTE => (util::ip_u32(&a.remote_ip), a.remote_port).cmp(&(util::ip_u32(&b.remote_ip), b.remote_port)),
                C_PORT => a.local_port.cmp(&b.local_port),
                C_STATE => a.state.cmp(&b.state),
                C_LAND => ui::cmp_ci(&land(a), &land(b)),
                _ => core::cmp::Ordering::Equal,
            },
        );
    }
    let row_h = 38;
    let list = Rect::new(c.x - 6, c.y, c.w + 12, c.h + 6);
    let visible = (list.h / row_h).max(1) as usize;
    app.net.conn_scroll = app.net.conn_scroll.min(conns.len().saturating_sub(visible));
    app.ui.scrolls.push((list, 4));
    let fb = &mut app.ui.fb;
    for (vi, cn) in conns.iter().skip(app.net.conn_scroll).take(visible).enumerate() {
        let y = list.y + vi as i32 * row_h;
        if vi % 2 == 1 {
            fb.rrect(list.x, y, list.w - 8, row_h - 2, 8, ui::PANEL_HI, 50);
        }
        let (state, col) = tcp_state(cn.state);
        let listening = cn.remote_ip == [0; 4];
        let line1 = if listening {
            format!("Port {}", cn.local_port)
        } else {
            format!("{}:{}", util::ip_str(&cn.remote_ip), cn.remote_port)
        };
        let svc = crate::ports::service_name(if listening { cn.local_port } else { cn.remote_port }, crate::ports::Proto::Tcp);
        fb.disc(list.x as f32 + 14.0, y as f32 + 18.0, 3.5, col, 255);
        let text_w = list.w - 26 - Fb::text_w(state, 11, FONT_BOLD) - 30;
        fb.text_fit(list.x + 26, y + 4, 13, FONT_MONO, ui::TEXT, &line1, text_w);
        let svc_s = if svc.is_empty() { String::new() } else { format!(" · {}", svc) };
        let sub = if listening { format!("lauscht{}", svc_s) } else { format!("lokal :{}{}", cn.local_port, svc_s) };
        // Country of the remote end in front of the second line.
        let tag_w = if listening { 0 } else { geo::draw_tag(fb, list.x + 26, y + 21, core::net::IpAddr::V4(cn.remote_ip.into()), false, text_w / 2) };
        let sx = list.x + 26 + if tag_w > 0 { tag_w + 8 } else { 0 };
        fb.text_fit(sx, y + 21, 11, FONT_REG, ui::TEXT_FAINT, &sub, text_w - (sx - list.x - 26));
        fb.text_right(list.right() - 16, y + 11, 11, FONT_BOLD, col, state);
    }
    if conns.is_empty() {
        fb.text_center(c.x + c.w / 2, c.y + c.h / 2 - 8, 12, FONT_REG, ui::TEXT_FAINT, "Keine offenen TCP-Verbindungen");
    }
    ui::scrollbar(fb, Rect::new(list.right() - 6, list.y, 4, list.h), conns.len(), visible, app.net.conn_scroll);
    geo::draw_attribution(fb, c.x, c3.bottom() - 16, c.w);
    app.net.info = Some(info);
}

/// Word wrap for 12 px regular text.
fn word_wrap(text: &str, w: i32) -> Vec<String> {
    let mut out = Vec::new();
    let mut line = String::new();
    for word in text.split_whitespace() {
        let next = if line.is_empty() { String::from(word) } else { format!("{} {}", line, word) };
        if !line.is_empty() && Fb::text_w(&next, 12, FONT_REG) > w {
            out.push(core::mem::replace(&mut line, String::from(word)));
        } else {
            line = next;
        }
    }
    if !line.is_empty() {
        out.push(line);
    }
    out
}

fn tcp_state(s: u8) -> (&'static str, u32) {
    // Kernel TcpState order (kernel/src/net/tcp/tcb.rs).
    match s {
        1 => ("SYN-SENT", ui::YELLOW),
        2 => ("VERBUNDEN", ui::GREEN),
        3 | 4 => ("FIN-WAIT", ui::TEXT_DIM),
        5 => ("TIME-WAIT", ui::TEXT_FAINT),
        6 => ("CLOSE-WAIT", ui::ORANGE),
        7 => ("LAST-ACK", ui::TEXT_DIM),
        8 => ("LISTEN", ui::CYAN),
        9 => ("SYN-RECV", ui::YELLOW),
        _ => ("?", ui::TEXT_FAINT),
    }
}

fn rate_chart(fb: &mut Fb, r: Rect, rx: &[u32], tx: &[u32]) {
    fb.rrect(r.x, r.y, r.w, r.h, 8, rgb(2, 12, 26), 160);
    let max = rx.iter().chain(tx.iter()).copied().max().unwrap_or(1).max(2048) as f32;
    for k in 1..4 {
        fb.hline(r.x + 4, r.y + r.h * k / 4, r.w - 8, ui::GRID, 40);
    }
    for (data, col) in [(rx, ui::TEAL), (tx, ui::VIOLET)] {
        if data.len() < 2 {
            continue;
        }
        let step = (r.w - 8) as f32 / (RATE_KEEP - 1) as f32;
        let x0 = (r.right() - 4) as f32 - (data.len() - 1) as f32 * step;
        let mut prev: Option<(f32, f32)> = None;
        for (i, &v) in data.iter().enumerate() {
            let x = x0 + i as f32 * step;
            let y = (r.bottom() - 4) as f32 - v as f32 / max * (r.h - 10) as f32;
            fb.blend_rect(x as i32, y as i32, step as i32 + 1, r.bottom() - 4 - y as i32, col, 20);
            if let Some((px, py)) = prev {
                fb.line(px, py, x, y, 5.0, col, 40, true);
                fb.line(px, py, x, y, 1.8, col, 240, false);
            }
            prev = Some((x, y));
        }
    }
}
