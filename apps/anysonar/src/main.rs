//! anySonar — network reconnaissance for anyOS.
//!
//! The whole interface is rendered in software into one canvas (HUD look,
//! animated background, radar). Real TextFields are embedded transparently
//! where input is needed. Network work runs on worker threads that publish
//! results into locked global state (see scan.rs, ports.rs, diag.rs); the
//! UI timer redraws ~25 times per second from that state.

#![no_std]
#![no_main]


#[macro_use]
mod tr;
mod activity;
mod page_drives;
mod nfs_discovery;
mod file_discovery;
mod storage_discovery;
mod drive_transport;
mod remote_paths;
mod remote_credentials;
mod drive_rules;
mod drive_endpoint;
mod speed;
mod page_speed;
mod subnet;
mod page_tools;
mod security_rules;
mod security_model;
mod security;
mod page_security;
mod tools_worker;
mod tools_report;
mod report_rules;
mod address;
mod inventory;
mod dual_health;
mod diag;
mod diag_stats;
mod dns;
mod gfx;
mod geo;
mod geo_db;
mod geo_city;
mod wan;
mod wan_rules;
mod map_camera;
mod sea_cables;
mod worldmap;
mod graph;
mod graph_routes;
mod names;
mod devid;
mod osfp;
mod osprobe;
mod webid;
mod netscan;
mod page_activity;
mod page_diag;
mod page_net;
mod page_ports;
mod page_sonar;
mod ports;
mod port_rules;
mod port_log;
mod port_history;
mod port_certificate;
mod port_tls;
mod radar;
mod scan;
mod ui;
mod util;
mod targets;
mod store;
mod book;
mod book_rules;
mod discovery_wire;
mod discovery;
mod wol;
mod wake;
mod health_rules;
mod health;
mod health_report;
mod dual_acceptance;
mod health_acceptance;
mod page_health;
mod page_device;
mod page_device_stats;
mod devdata;
mod portcheck;

use core::sync::atomic::Ordering;
use anyos_std::{format, String, Vec};
use gfx::{rgb, Fb, FONT_BOLD, FONT_REG};
#[allow(unused_imports)]
use libanyui_client::Widget;
use libanyui_client as anyui;
use ui::{Act, Rect, Ui};

anyos_std::entry!(main);

pub const NAV_W: i32 = 232;
const FRAME_MS: u32 = 40;
/// Interval of the background watcher.
const WATCH_MS: u32 = 300_000;

pub const PAGES: [(&str, &str); 12] = [
    ("Sonar", "Device radar"),
    ("Port scanner", "Find services"),
    ("Ping monitor", "Latency & loss"),
    ("Traceroute", "Trace a route"),
    ("DNS lookup", "Query records"),
    ("My network", "Interfaces"),
    ("Health check", "Check the connection"),
    ("Device monitor", "All data of a device"),
    ("Network drives", "Connect a NAS"),
    ("Speed test", "Data rate & latency"),
    ("Tools", "Subnet & certificate"),
    ("Security", "Findings & advice"),
];

/// Stands for the page itself in the list of what scrolls.
const PAGE_SCROLL: u8 = 230;

/// Height a page needs for all it shows. It scrolls in a lower window.
/// `graph`: the port scanner shows several targets.
fn page_height(page: usize, graph: bool) -> i32 {
    match page {
        1 if graph => 680,
        0 => 560,
        1 => 590,
        3 => 640,
        2 => 540,
        4 | 5 => 580,
        6 => 840,
        9 | 10 => 840 + book::ROW_H,
        8 => 1100 + book::ROW_H,
        _ => 0,
    }
}

/// Fits a screen of 1920x1080 at 200 %, below the menu bar and above the Dock.
const MIN_H: u32 = 400;
pub const TF_PORTS_TARGET: usize = 0;
pub const TF_PORTS_RANGE: usize = 1;
pub const TF_PING: usize = 2;
pub const TF_TRACE: usize = 3;
pub const TF_DNS: usize = 4;
pub const TF_DNS_SERVER: usize = 5;
pub const TF_MULTI: usize = 6;
pub const TF_ALIAS: usize = 7;
pub const TF_SCAN_PARALLEL: usize = 8;
pub const TF_SCAN_TIMEOUT: usize = 9;
pub const TF_SSH_USER: usize = 10;
pub const TF_SCAN_DELAY: usize = 11;
pub const TF_DRIVE_SOURCE: usize = 12;
pub const TF_DRIVE_MOUNT: usize = 13;
pub const TF_SPEED: usize = 14;
pub const TF_SUBNET: usize = 15;
pub const TF_CERT: usize = 16;
pub const TF_DRIVE_USER: usize = 17;
pub const TF_DRIVE_PASSWORD: usize = 18;
pub const TF_SECURITY_REASON: usize = 19;
pub const TF_SPEED_HOST: usize = 20;
pub const TF_SPEED_PORT: usize = 21;
pub const TF_SPEED_URL: usize = 22;
pub const TF_CERT_CA: usize = 23;
pub const TF_DRIVE_SEARCH: usize = 24;
const TF_COUNT: usize = 25;

pub struct App {
    pub drives: page_drives::DrivePage,
    pub speed_consent: bool,
    pub report_private: bool,
    /// How far each page is scrolled.
    pub page_scroll: [usize; PAGES.len()],
    pub book_pages: [book::Page; book::KINDS],
    pub extra_pool: util::Pool,
    pub win: anyui::Window,
    pub canvas: anyui::Canvas,
    pub ui: Ui,
    pub bg: ui::Background,
    pub radar: radar::Radar,
    pub page: usize,
    pub page_since: u32,
    last_ms: u32,
    start_ms: u32,
    // Worker pools, one per engine.
    pub scan_pool: util::Pool,
    pub ports_pool: util::Pool,
    pub ping_pool: util::Pool,
    pub trace_pool: util::Pool,
    pub dns_pool: util::Pool,
    pub pub_pool: util::Pool,
    pub netscan_pool: util::Pool,
    pub health_pool: util::Pool,
    pub wake_pool: util::Pool,
    pub check_pool: util::Pool,
    save_pool: util::Pool,
    save_at: u32,
    settings_json: String,
    pub health_external: bool,
    pub health_watch: bool,
    pub health_auto: bool,
    watch_at: u32,
    auto_pending: bool,
    net_sig: Option<([u8;4],[u8;4],[u8;4],[u8;4],bool,[u8;16],[u8;16],[u8;16],[u8;16],u8,String)>,
    net_sig_at: u32,
    pub editor: Option<core::net::IpAddr>,
    pub edit_kind: usize,
    wake_was_running: bool,
    // Embedded text fields: wanted vs. applied frame rects.
    pub tf: Vec<anyui::TextField>,
    pub tf_want: [Option<Rect>; TF_COUNT],
    tf_applied: [Option<Rect>; TF_COUNT],
    // Sonar.
    pub selected: Option<core::net::IpAddr>,
    pub dev_scroll: usize,
    /// Sonar: device row hovered last frame (lights its radar blip).
    pub dev_hover: Option<core::net::IpAddr>,
    /// Sonar: keep the selected device's row in view until this time (ms);
    /// the list still reorders while a scan runs.
    pub dev_reveal: u32,
    pub mon_scroll: usize,
    pub drive_device: Option<scan::Device>,
    pub mon_tab: u8,
    pub mon_range: u8,
    sample_at: u32,
    // Port scanner.
    pub ports_mode: u8,
    pub drive_port_target: Option<core::net::IpAddr>,
    pub ports_expert: bool,
    pub ports_settings: bool,
    pub port_detail: Option<(core::net::IpAddr, ports::PortResult)>,
    pub detail_scroll: usize,
    pub ssh_target: Option<(core::net::IpAddr,u16)>,
    pub ports_proto: u8,
    pub port_scroll: usize,
    /// 0 = single target, 1 = multiple targets with graph.
    pub ports_tab: u8,
    /// Slow scan: one probe at a time, pause from TF_SCAN_DELAY.
    pub slow_scan: bool,
    pub syn_scan: bool,
    /// Probe external ports again even if an earlier run checked them.
    pub rescan: bool,
    pub hist_scroll: usize,
    pub hist_detail: Option<(crate::address::PortAddress, u16, bool)>,
    pub hist_detail_scroll: usize,
    /// Time of the first click on "Historie löschen" (needs a second click).
    pub hist_clear_at: u32,
    /// History dialog: shown kind, opened run, scroll position, first click of "Verlauf löschen".
    pub act_view: Option<&'static str>,
    pub act_sel: Option<usize>,
    pub act_scroll: usize,
    pub act_clear_at: u32,
    pub multi_mode: u8,
    pub multi_scroll: usize,
    pub graph: graph::Graph,
    // Ping.
    pub ping_interval: u32,
    /// Statistics/chart window in ms (`diag::WINDOWS`).
    pub ping_window: u32,
    /// Bitmask of targets shown in the chart (lowest one feeds the tiles).
    pub ping_sel: u8,
    // Traceroute.
    pub trace_scroll: usize,
    /// Traceroute: marked hops (TTL range, 0 = own location), hops hovered
    /// last frame in route, map or table, scroll the marked rows into view.
    pub trace_sel: Option<(u8, u8)>,
    pub trace_hover: Option<(u8, u8)>,
    pub trace_reveal: bool,
    /// World map as 3D globe (else flat 2D map).
    pub trace_map_3d: bool,
    pub map_view: worldmap::MapView,
    /// Loads the geo tables in the background.
    pub geo_pool: util::Pool,
    /// Asks the router for its WAN address (UPnP IGD).
    pub wan_pool: util::Pool,
    /// Traceroute settings dialog open / showing the DB-IP consent step.
    pub trace_settings: bool,
    pub geo_confirm: bool,
    // DNS.
    pub dns_type: u16,
    pub dns_server: usize,
    pub dns_scroll: usize,
    /// Per-list sort state (index = `ui::SORT_*`).
    pub sorts: [ui::Sort; ui::SORT_LISTS],
    // My network.
    pub net: page_net::NetPage,
    // Transient message at the bottom.
    pub toast: Option<(String, u32)>,
    last_click: (u32, Act),
    /// Tool start requested from the dossier; runs once the tool is idle.
    pending: Option<(Act, u32)>,
}

static mut APP: Option<App> = None;

fn save_all() {
    store::flush();
    port_history::flush();
    devdata::flush();
}

pub fn app() -> &'static mut App {
    unsafe { (*core::ptr::addr_of_mut!(APP)).as_mut().unwrap() }
}

impl App {
    pub fn toast(&mut self, msg: &str) {
        self.toast = Some((String::from(msg), util::now_ms()));
    }

    pub fn field_text(&self, i: usize) -> String {
        let mut buf = [0u8; 512];
        let n = self.tf[i].get_text(&mut buf) as usize;
        String::from(core::str::from_utf8(&buf[..n.min(512)]).unwrap_or("").trim())
    }

    pub fn set_field(&self, i: usize, s: &str) {
        self.tf[i].set_text(s);
    }

    /// Place a text field inside a frame rect for this frame.
    pub fn want_field(&mut self, i: usize, frame: Rect, label: &str) {
        let focused = false;
        ui::field_frame(&mut self.ui, frame, label, focused);
        self.tf_want[i] = Some(frame);
    }

    fn apply_fields(&mut self) {
        for i in 0..TF_COUNT {
            let want = self.tf_want[i];
            if want == self.tf_applied[i] {
                continue;
            }
            match want {
                Some(r) => {
                    let inner = Rect::new(r.x + 10, r.y + 3, (r.w - 20).max(20), (r.h - 6).max(16));
                    self.tf[i].set_position(inner.x, inner.y);
                    self.tf[i].set_size(inner.w as u32, inner.h as u32);
                    self.tf[i].set_visible(true);
                }
                None => self.tf[i].set_visible(false),
            }
            self.tf_applied[i] = want;
        }
    }

    pub fn goto(&mut self, page: usize) {
        if self.page != page {
            if self.page == 7 { self.drive_device = None; }
            if self.page == 1 { self.drive_port_target = None; }
            self.page = page;
            self.page_since = util::now_ms();
            if page == 5 {
                self.net.enter(&mut self.pub_pool);
                if !wan::ROUTER.lock().done { wan::start(&mut self.wan_pool); }
            }
        }
    }

    fn reap(&mut self) {
        self.extra_pool.reap();
        security::tick(&mut self.extra_pool);
        security::persist();
        self.scan_pool.reap();
        self.ports_pool.reap();
        self.ping_pool.reap();
        self.trace_pool.reap();
        self.dns_pool.reap();
        self.pub_pool.reap();
        self.netscan_pool.reap();
        self.health_pool.reap(); self.wake_pool.reap(); self.check_pool.reap(); self.save_pool.reap(); self.geo_pool.reap(); self.wan_pool.reap();
    }

    fn settings(&self) -> anyos_std::json::Value {
        use anyos_std::json::Value;
        let mut v=Value::new_object();
        for (key,num) in [("page",self.page as i64),("ports_mode",self.ports_mode as i64),("ports_proto",self.ports_proto as i64),
            ("ports_tab",self.ports_tab as i64),("multi_mode",self.multi_mode as i64),("ping_interval",self.ping_interval as i64),("ping_window",self.ping_window as i64),
            ("dns_type",self.dns_type as i64),("dns_server",self.dns_server as i64)] { v.set(key,num.into()); }
        v.set("ping_family",(util::PING_FAMILY.load(Ordering::Acquire) as i64).into());
        v.set("view_family",(util::VIEW_FAMILY.load(Ordering::Acquire)as i64).into());
        v.set("port_family",(util::PORT_FAMILY.load(Ordering::Acquire) as i64).into());
        v.set("ports_expert", self.ports_expert.into());
        v.set("scan_parallel",self.field_text(TF_SCAN_PARALLEL).into());
        v.set("scan_timeout",self.field_text(TF_SCAN_TIMEOUT).into());
        v.set("scan_delay",self.field_text(TF_SCAN_DELAY).into());
        v.set("slow_scan",self.slow_scan.into()); v.set("syn_scan",self.syn_scan.into()); v.set("rescan",self.rescan.into());
        v.set("trace_map_3d",self.trace_map_3d.into());
        v.set("geo_source",(geo::SOURCE.load(Ordering::Acquire) as i64).into()); v.set("geo_dbip_ok",geo::DBIP_OK.load(Ordering::Acquire).into()); v.set("geo_city",geo::CITY_ON.load(Ordering::Acquire).into()); v.set("home_country",wan::home_str().into());
        v.set("flat_graph",self.graph.flat.into()); v.set("route_graph",self.graph.routes.into()); v.set("internet_tests",self.health_external.into()); v.set("health_watch",self.health_watch.into()); v.set("health_auto",self.health_auto.into());
        let mut tools=Value::new_array();for i in [TF_SPEED,TF_SUBNET,TF_CERT,TF_CERT_CA,TF_SPEED_HOST,TF_SPEED_PORT,TF_SPEED_URL]{tools.push(self.field_text(i).into());}v.set("tool_fields",tools);
        let mut fields=Value::new_array(); for i in 0..TF_ALIAS { fields.push(self.field_text(i).into()); } v.set("fields",fields);
        v
    }
    fn restore_settings(&mut self) {
        let v=store::settings();
        for (index,field) in [TF_SPEED,TF_SUBNET,TF_CERT,TF_CERT_CA,TF_SPEED_HOST,TF_SPEED_PORT,TF_SPEED_URL].iter().enumerate(){if let Some(text)=v["tool_fields"][index].as_str(){if !text.is_empty(){self.set_field(*field,&text.chars().take(512).collect::<String>());}}}
        let num=|key:&str,default:usize,max:usize|v[key].as_u64().map(|n|(n as usize).min(max)).unwrap_or(default);
        util::PING_FAMILY.store(num("ping_family",0,2) as u32,Ordering::Release);
        util::VIEW_FAMILY.store(num("view_family",0,2)as u32,Ordering::Release);
        util::PORT_FAMILY.store(num("port_family",0,2) as u32,Ordering::Release);
        self.page=num("page",6,PAGES.len()-1); self.ports_mode=num("ports_mode",0,3) as u8;
        self.ports_proto=num("ports_proto",0,2) as u8; self.ports_tab=num("ports_tab",0,2) as u8;
        self.slow_scan=v["slow_scan"].as_bool().unwrap_or(false); self.syn_scan=v["syn_scan"].as_bool().unwrap_or(false); self.rescan=v["rescan"].as_bool().unwrap_or(false);
        if let Some(text)=v["scan_delay"].as_str() { self.set_field(TF_SCAN_DELAY,&text.chars().take(8).collect::<String>()); }
        self.multi_mode=num("multi_mode",0,3) as u8; self.dns_server=num("dns_server",0,3);
        self.dns_type=num("dns_type",1,65535) as u16;
        self.ping_interval=num("ping_interval",1000,10000).max(250) as u32;
        self.ping_window=num("ping_window",60_000,3_600_000) as u32;
        if !diag::WINDOWS.iter().any(|w|w.1==self.ping_window) { self.ping_window=60_000; }
        self.ports_expert=v["ports_expert"].as_bool().unwrap_or(false);
        if !self.ports_expert { self.ports_mode=0; self.multi_mode=0; }
        for (key,i) in [("scan_parallel",TF_SCAN_PARALLEL),("scan_timeout",TF_SCAN_TIMEOUT)] {
            if let Some(text)=v[key].as_str() { self.set_field(i,&text.chars().take(5).collect::<String>()); }
        }
        self.graph.flat=v["flat_graph"].as_bool().unwrap_or(false);
        self.graph.routes=v["route_graph"].as_bool().unwrap_or(false);
        self.trace_map_3d=v["trace_map_3d"].as_bool().unwrap_or(true);
        let ok=v["geo_dbip_ok"].as_bool().unwrap_or(false);
        geo::DBIP_OK.store(ok,Ordering::Release);
        geo::CITY_ON.store(ok && v["geo_city"].as_bool().unwrap_or(false),Ordering::Release);
        geo::SOURCE.store(if ok && num("geo_source",0,1)==1 {geo::SRC_DBIP}else{geo::SRC_RIR},Ordering::Release);
        wan::set_home(v["home_country"].as_str().unwrap_or(""));
        self.health_external=v["internet_tests"].as_bool().unwrap_or(false);
        self.health_watch=v["health_watch"].as_bool().unwrap_or(false); self.health_auto=v["health_auto"].as_bool().unwrap_or(true);
        if let Some(fields)=v["fields"].as_array() {
            for (i,f) in fields.iter().take(TF_ALIAS).enumerate() { if let Some(text)=f.as_str() { self.set_field(i,&text.chars().take(400).collect::<String>()); } }
        }
        self.settings_json=self.settings().to_json_string();
    }
    fn draw_editor(&mut self,w:i32,h:i32) {
        // Modal hit map: underlying page actions and input fields are suspended.
        self.ui.hits.clear(); self.ui.scrolls.clear(); self.tf_want=[None;TF_COUNT]; self.graph.rect=None;
        self.ui.fb.texts.clear(); // page text is queued above all pixels; drop it under the modal
        self.ui.fb.blend_rect(0,0,w,h,gfx::rgb(0,4,12),210);
        let r=Rect::new((w-560.min(w-40))/2,(h-270)/2,560.min(w-40),270);
        let c=ui::card(&mut self.ui,r,"EDIT DEVICE");
        self.want_field(TF_ALIAS,Rect::new(c.x,c.y+20,c.w,34),"CUSTOM NAME");
        self.ui.fb.text(c.x,c.y+74,11,FONT_BOLD,ui::TEXT_FAINT,"DEVICE TYPE");
        let kind=if self.edit_kind==0 {"Detect automatically"}else{names::Kind::from_id(self.edit_kind-1).label()};
        self.ui.fb.text_fit(c.x+50,c.y+104,14,FONT_BOLD,ui::TEXT,kind,c.w-100);
        ui::button(&mut self.ui,Rect::new(c.x,c.y+94,38,32),"‹",Act::EditKind(-1),ui::BtnStyle::Secondary,true);
        ui::button(&mut self.ui,Rect::new(c.right()-38,c.y+94,38,32),"›",Act::EditKind(1),ui::BtnStyle::Secondary,true);
        ui::button(&mut self.ui,Rect::new(c.right()-250,c.bottom()-38,118,34),"Cancel",Act::EditCancel,ui::BtnStyle::Secondary,true);
        ui::button(&mut self.ui,Rect::new(c.right()-120,c.bottom()-38,120,34),"Save",Act::EditSave,ui::BtnStyle::Primary,true);
    }

    // ── Frame ───────────────────────────────────────────────────────────────

    /// Start a tool requested from the dossier as soon as a previous run of
    /// it has wound down (gives up after 5 s).
    /// Background watcher and automatic check after a network change.
    fn health_tick(&mut self, now: u32) {
        if let Some(n)=health::take_notice() { self.toast(&n); }
        let idle=!health::RUN.load(Ordering::Acquire) && !self.health_pool.busy();
        if now.wrapping_sub(self.net_sig_at)>=2000 {
            self.net_sig_at=now;
            let c=util::net_cfg();
            let c6=util::net_cfg6();
            let sig=(c.ip,c.mask,c.gw,c.dns,c.link,c6.global,c6.link_local,c6.gateway,c6.dns,c6.prefix,util::active_link());
            let changed=self.net_sig.as_ref().map(|old|old!=&sig).unwrap_or(false);
            self.net_sig=Some(sig);
            if changed && self.health_auto && c.link {
                // Let DHCP and ARP settle before measuring.
                self.watch_at=now.wrapping_sub(WATCH_MS).wrapping_add(3000);
                self.auto_pending=true;
            }
        }
        if idle && (self.health_watch || self.auto_pending) && now.wrapping_sub(self.watch_at)>=WATCH_MS {
            self.watch_at=now;
            self.auto_pending=false;
            let _=health::start(&mut self.health_pool,self.health_external,false,true);
        }
    }

    fn run_pending(&mut self, now: u32) {
        let Some((act, since)) = self.pending else { return };
        let idle = match act {
            Act::PortsStart => !ports::RUN.load(Ordering::Acquire) && !self.ports_pool.busy(),
            Act::PingStart => !diag::PING_RUN.load(Ordering::Acquire) && !self.ping_pool.busy(),
            Act::TraceStart => !diag::TRACE_RUN.load(Ordering::Acquire) && !self.trace_pool.busy(),
            _ => true,
        };
        if idle {
            self.pending = None;
            self.perform(act, false);
        } else if now.wrapping_sub(since) > 5000 {
            self.pending = None;
        }
    }

    fn frame(&mut self) {
        let now = util::now_ms();
        let dt = (now.wrapping_sub(self.last_ms).min(200)) as f32 / 1000.0;
        self.last_ms = now;
        self.ui.t = now.wrapping_sub(self.start_ms) as f32 / 1000.0;
        self.reap();
        self.run_pending(now);
        if let Some(n) = portcheck::take_notice() { self.toast(&n); }
        if now.wrapping_sub(self.sample_at) > 30_000 { self.sample_at = now; devdata::sample(); }
        self.health_tick(now);
        if now.wrapping_sub(self.save_at)>3000 && !self.save_pool.busy() {
            self.save_at=now;
            let settings=self.settings(); let json=settings.to_json_string();
            if json!=self.settings_json { store::set_settings(settings); self.settings_json=json; }
            if (store::dirty() || port_history::dirty() || devdata::dirty()) && !self.save_pool.busy() { self.save_pool.spawn(save_all,"sonar-save"); }
        }
        // A port that was just seen open is written out within a frame or two.
        if port_history::urgent() && !self.save_pool.busy() { self.save_pool.spawn(save_all,"sonar-save"); }
        let waking=wake::RUN.load(Ordering::Acquire);
        if self.wake_was_running && !waking { self.toast(&wake::STATUS.lock().clone()); }
        self.wake_was_running=waking;

        let w = self.canvas.get_stride() as i32;
        let h = self.canvas.get_height() as i32;
        if w < 64 || h < 64 {
            return;
        }
        if self.ui.fb.w != w || self.ui.fb.h != h {
            self.ui.fb.resize(w, h);
        }
        self.ui.fb.texts.clear();
        self.ui.fb.reset_clip();
        self.ui.hits.clear();
        self.ui.scrolls.clear();
        self.tf_want = [None; TF_COUNT];
        self.graph.rect = None;
        self.radar.forget_rect();
        self.map_view.rect = None;

        let t = self.ui.t;
        self.bg.ensure(w, h);
        self.bg.draw(&mut self.ui.fb, t, dt);
        self.draw_nav(h);

        let viewport = Rect::new(NAV_W + 26, 22, w - NAV_W - 50, h - 44);
        let mut area=viewport;
        let page_hits=self.ui.hits.len();let page_texts=self.ui.fb.texts.len();
        let extent = page_height(self.page, self.ports_tab == 1);
        let scrolls = extent > viewport.h;
        if scrolls {
            let scroll = &mut self.page_scroll[self.page];
            *scroll = (*scroll).min((extent - viewport.h) as usize);
            area.y -= *scroll as i32;
            area.h = extent;
            area.w -= 12;
            self.ui.fb.page = Some((viewport.x, viewport.y, viewport.right(), viewport.bottom()));
            self.ui.fb.reset_clip();
        }
        match self.page {
            0 => page_sonar::draw(self, area),
            1 => page_ports::draw(self, area),
            2 => page_diag::draw_ping(self, area),
            3 => page_diag::draw_trace(self, area),
            4 => page_diag::draw_dns(self, area),
            5 => page_net::draw(self, area),
            6 => page_health::draw(self, area),
            8 => page_drives::draw(self, area),
            9 => tools_worker::draw_speed(self, area),
            10 => tools_worker::draw_tools(self, area),
            11 => page_security::draw(self, area),
            _ => page_device::draw(self, area),
        }
        if scrolls {
            let hits = self.ui.hits.split_off(page_hits);
            self.ui.hits.extend(hits.into_iter().filter(|(r, _)| r.y >= viewport.y && r.bottom() <= viewport.bottom()));
            let texts = self.ui.fb.texts.split_off(page_texts);
            self.ui.fb.texts.extend(texts.into_iter().filter(|t| t.y >= viewport.y && t.y + t.size as i32 + 4 <= viewport.bottom()));
            for r in &mut self.tf_want {
                if r.is_some_and(|r| r.y < viewport.y || r.bottom() > viewport.bottom()) {
                    *r = None;
                }
            }
            // First, so the lists on the page are found before the page.
            self.ui.scrolls.insert(0, (viewport, PAGE_SCROLL));
            self.ui.fb.page = None;
            self.ui.fb.reset_clip();
            ui::scrollbar(&mut self.ui.fb, Rect::new(viewport.right() - 6, viewport.y, 5, viewport.h), extent as usize, viewport.h as usize, self.page_scroll[self.page]);
        }
        if self.editor.is_some() { self.draw_editor(w,h); }
        if self.ports_settings || self.port_detail.is_some() || self.ssh_target.is_some() || self.hist_detail.is_some() { page_ports::draw_modal(self,w,h); }
        if self.act_view.is_some() { page_activity::draw_modal(self,w,h); }
        if self.trace_settings { page_diag::draw_geo_modal(self,w,h); }
        self.draw_toast(w, h);

        // Present: pixels first, then queued text on top.
        self.canvas.copy_pixels_from(&self.ui.fb.px);
        let texts = core::mem::take(&mut self.ui.fb.texts);
        for tc in &texts {
            self.canvas.draw_text(tc.x, tc.y, tc.color, tc.font, tc.size, &tc.text);
        }
        self.ui.fb.texts = texts;
        self.apply_fields();
    }

    fn draw_nav(&mut self, h: i32) {
        // A low window has a smaller head and rows closer to each other.
        let low = h < 505;
        let up = if low { 16 } else { 0 };
        let t = self.ui.t;
        let fb = &mut self.ui.fb;
        // Rail glass.
        fb.blend_rect(0, 0, NAV_W, h, rgb(2, 10, 22), 175);
        fb.vline(NAV_W, 0, h, ui::CYAN, 60);
        fb.vline(NAV_W + 1, 0, h, ui::CYAN, 18);
        // Logo.
        radar::mini(fb, 46.0, (52 - up) as f32, 22.0, t);
        fb.text(80, 32 - up, 22, FONT_BOLD, ui::TEXT, "anySonar");
        fb.text(81, 59 - up, 11, FONT_REG, ui::CYAN, "NETWORK INTELLIGENCE");
        fb.hline(20, if low { 68 } else { 100 }, NAV_W - 40, ui::CYAN, 40);

        // Items.
        let mut y = if low { 74 } else { 120 };
        let nav_step = ((h - if low { 80 } else { 145 }) / PAGES.len() as i32).clamp(26, 58);
        for (i, (title, sub)) in PAGES.iter().enumerate() {
            let r = Rect::new(14, y, NAV_W - 28, nav_step - 4);
            let active = self.page == i;
            let hov = self.ui.hovered(&r);
            let fb = &mut self.ui.fb;
            if active {
                fb.rrect_glow(r.x, r.y, r.w, r.h, 12, 8, ui::CYAN, 70);
                fb.rrect(r.x, r.y, r.w, r.h, 12, rgb(10, 70, 120), 210);
                fb.rrect_stroke(r.x, r.y, r.w, r.h, 12, 1, ui::CYAN, 190);
                let bar = (r.h - 10).min(24);
                fb.rrect(r.x + 4, r.y + (r.h - bar) / 2, 3, bar, 1, ui::CYAN, 255);
            } else if hov {
                fb.rrect(r.x, r.y, r.w, r.h, 12, ui::PANEL_HI, 160);
            }
            let ic = if active { rgb(200, 250, 255) } else { ui::CYAN_DIM };
            if active {
                fb.glow(r.x as f32 + 30.0, r.y as f32 + r.h as f32 / 2.0, 22.0, ui::CYAN, 0.35);
            }
            ui::nav_icon(fb, i, r.x as f32 + 30.0, r.y as f32 + r.h as f32/2.0, ic, t);
            fb.text_fit(r.x + 54, r.y + if nav_step >= 48 { 9 } else { (r.h - 17) / 2 }, 14, FONT_BOLD, if active { ui::TEXT } else { ui::TEXT_DIM }, title, r.w - 78);
            if nav_step >= 48 { fb.text_fit(r.x + 54, r.y + 29, 11, FONT_REG, if active { ui::CYAN } else { ui::TEXT_FAINT }, sub, r.w - 62); }
            // Live activity dot per tool.
            let busy = match i {
                0 => scan::RUN.load(core::sync::atomic::Ordering::Relaxed),
                1 => ports::RUN.load(core::sync::atomic::Ordering::Relaxed) || netscan::RUN.load(core::sync::atomic::Ordering::Relaxed),
                2 => diag::PING_RUN.load(core::sync::atomic::Ordering::Relaxed),
                3 => diag::TRACE_RUN.load(core::sync::atomic::Ordering::Relaxed),
                4 => self.dns_pool.busy(),
                6 => health::RUN.load(Ordering::Relaxed),
                _ => false,
            };
            if busy {
                let p = 0.5 + 0.5 * gfx::sin(t * 5.0 + i as f32);
                let fb = &mut self.ui.fb;
                fb.glow(r.right() as f32 - 16.0, r.y as f32 + r.h as f32 / 2.0, 9.0, ui::GREEN, 0.4 + 0.5 * p);
                fb.disc(r.right() as f32 - 16.0, r.y as f32 + r.h as f32 / 2.0, 3.0, ui::GREEN, 255);
            }
            self.ui.hit(r, Act::Nav(i));
            y += nav_step;
        }

        // Status card at the bottom.
        let cfg = util::net_cfg();
        let (n_dev, n_on) = {
            let st = scan::ST.lock();
            (st.devices.len(), st.devices.iter().filter(|d| d.online).count())
        };
        let r = Rect::new(14, h - 128, NAV_W - 28, 112);
        if r.y > y + 8 {
            let fb = &mut self.ui.fb;
            fb.rrect(r.x, r.y, r.w, r.h, 12, ui::PANEL, 200);
            fb.rrect_stroke(r.x, r.y, r.w, r.h, 12, 1, ui::CYAN, 50);
            let cfg6=util::net_cfg6();
            let link = cfg.link && (cfg.ip != [0;4] || cfg6.global != [0;16] || cfg6.link_local != [0;16]);
            let col = if link { ui::GREEN } else { ui::RED };
            let p = 0.5 + 0.5 * gfx::sin(t * 3.0);
            fb.glow(r.x as f32 + 20.0, r.y as f32 + 22.0, 10.0, col, 0.3 + 0.4 * p);
            fb.disc(r.x as f32 + 20.0, r.y as f32 + 22.0, 4.0, col, 255);
            fb.text(r.x + 34, r.y + 14, 12, FONT_BOLD, ui::TEXT, if link { "Connected" } else { "No network" });
            // Rights mode: root may do more (e.g. scan beyond the subnet).
            let (mode, mc) = if util::is_root() { ("Admin (root)", ui::ORANGE) } else { ("User", ui::TEAL) };
            let mw = Fb::text_w(mode, 11, FONT_BOLD) + 16;
            ui::pill(fb, r.right() - 12 - mw, r.y + 36, mode, mc);
            fb.text(r.x + 14, r.y + 40, 11, FONT_REG, ui::TEXT_FAINT, "Local IP");
            gfx_text_mono(fb, r.x + 14, r.y + 55, &util::ip_str(&cfg.ip));
            fb.text(r.x + 14, r.y + 78, 11, FONT_REG, ui::TEXT_FAINT, "Devices online");
            fb.text(r.x + 14, r.y + 92, 12, FONT_BOLD, ui::CYAN, &anyos_std::format!("{} / {}", n_on, n_dev));
        }
    }

    fn draw_toast(&mut self, w: i32, h: i32) {
        let Some((msg, at)) = &self.toast else { return };
        let age = util::now_ms().wrapping_sub(*at);
        if age > 4500 {
            self.toast = None;
            return;
        }
        let msg = msg.clone();
        let tw = Fb::text_w(&msg, 13, FONT_BOLD) + 40;
        let slide = gfx::clamp01(age as f32 / 200.0);
        let x = NAV_W + (w - NAV_W - tw) / 2;
        let y = h - 20 - (52.0 * slide) as i32;
        let fb = &mut self.ui.fb;
        fb.cover_texts(x, y, tw, 38);
        fb.rrect_glow(x, y, tw, 38, 19, 8, ui::CYAN, 90);
        fb.rrect(x, y, tw, 38, 19, rgb(8, 50, 90), 255);
        fb.rrect_stroke(x, y, tw, 38, 19, 1, ui::CYAN, 200);
        fb.text(x + 20, y + 11, 13, FONT_BOLD, ui::TEXT, &msg);
    }

    // ── Input ───────────────────────────────────────────────────────────────

    fn mouse_down(&mut self, x: i32, y: i32) {
        self.ui.mx = x;
        self.ui.my = y;
        if self.ui.hits.iter().any(|(r, _)| r.contains(x, y)) {
            self.click(x, y);
        } else if self.page == 1 && self.ports_tab == 1 {
            self.graph.mouse_down(x, y);
        } else if self.page == 0 {
            self.radar.mouse_down(x, y);
        } else if self.page == 3 {
            self.map_view.mouse_down(x, y);
        }
    }

    fn show_graph_port(&mut self,ip:core::net::IpAddr,port:u16,proto:ports::Proto) {
        let result={ let st=netscan::ST.lock(); st.hosts.iter().find(|h|h.ip==ip)
            .and_then(|h|h.ports.iter().find(|p|p.port==port && p.proto==proto)).cloned() };
        if let Some(result)=result { self.port_detail=Some((ip.into(),result)); self.detail_scroll=0; }
    }

    fn open_drive_device(&mut self, ip: core::net::IpAddr) {
        // Keep the requested address and link for the monitor. It can resolve
        // the inventory entry again as new addresses and devices are found.
        let mut d = scan::Device::new(ip, [0; 6]);
        d.online = false;
        self.drive_device = Some(d);
        self.selected = Some(ip);
        self.dev_reveal = util::now_ms().wrapping_add(2500);
        self.mon_tab = 0;
        self.mon_scroll = 0;
        self.goto(7);
    }

    fn open_port_service(&mut self,ip:impl Into<core::net::IpAddr>,port:u16,service:&str) {
        let ip = ip.into();
        if ip.is_ipv4() && (service.eq_ignore_ascii_case("SSH") || port==22) {
            self.ssh_target=Some((ip,port)); self.set_field(TF_SSH_USER,"");
        } else { self.toast(&ports::open_service(ip,port,service)); }
    }

    fn mouse_up(&mut self, x: i32, y: i32) {
        self.radar.mouse_up();
        self.map_view.mouse_up();
        let Some(node) = self.graph.mouse_up(x, y) else { return };
        match node {
            graph::Node::Host(ip) => {
                self.graph.toggle_host(ip);
                self.graph.reveal = true;
            }
            graph::Node::Port(ip, port, ports::Proto::Tcp) => {
                self.show_graph_port(ip,port,ports::Proto::Tcp);
            }
            graph::Node::Port(ip,port,proto) => self.show_graph_port(ip,port,proto),
            graph::Node::Net(_) | graph::Node::Branch(_) => {
                self.graph.wheel(1, x, y);
                self.graph.wheel(1, x, y);
            }
            graph::Node::Me => self.graph.reset_view(),
        }
    }

    fn click(&mut self, x: i32, y: i32) {
        self.ui.mx = x;
        self.ui.my = y;
        let act = self
            .ui
            .hits
            .iter()
            .rev()
            .find(|(r, _)| r.contains(x, y))
            .map(|(_, a)| *a);
        let Some(act) = act else { return };
        let now = util::now_ms();
        let double = self.last_click.1 == act && now.wrapping_sub(self.last_click.0) < 400;
        self.last_click = (now, act);
        self.perform(act, double);
    }

    pub fn perform(&mut self, act: Act, double: bool) {
        match act {
            Act::SecurityWatch => security::toggle_watch(),
            Act::SecurityOwn => security::toggle_owned(),
            Act::SecurityAccept(index) => {let reason=self.field_text(TF_SECURITY_REASON);if !security::accept(index,&reason){self.toast("Enter a reason");}}
            Act::SecuritySave => {if let Some(path)=anyui::FileDialog::save_file("anysonar-security.txt"){if anyos_std::fs::write_bytes(&path,page_security::report().as_bytes()).is_err(){self.toast("The report could not be saved");}}}
            Act::SecurityPage(d) => page_security::step(d),
            Act::SecurityCopy => {anyui::clipboard_set(&page_security::report());self.toast("Redacted security report copied");}
            Act::DriveMounted(index) => page_drives::mounted(self,index),
            Act::DriveForget(index) => page_drives::forget(self,index),
            Act::DriveView(view) => page_drives::view(self,view),
            Act::DriveSharePage(delta) => page_drives::share_page(self,delta),
            Act::DriveServer(index) => page_drives::server(self,index),
            Act::DriveScan => page_drives::scan(self),
            Act::DriveScanStop => page_drives::scan_stop(self),
            Act::DriveDiscover => page_drives::discover(self),
            Act::DriveShare(index) => page_drives::share(self,index),
            Act::DriveDevice(ip) => self.open_drive_device(ip),
            Act::DrivePort(ip, port) => {
                // Prepare the next scan without interrupting an active one.
                if matches!(self.pending, Some((Act::PortsStart, _))) {
                    self.pending = None;
                }
                self.drive_port_target = Some(ip);
                self.ports_tab = 0;
                self.ports_expert = true;
                self.ports_mode = 1;
                self.ports_proto = 0;
                self.set_field(TF_PORTS_TARGET, &util::target_for_ip(ip).display());
                self.set_field(TF_PORTS_RANGE, &format!("{}", port));
                self.goto(1);
                if ports::RUN.load(Ordering::Acquire) || self.ports_pool.busy() {
                    self.toast("The running scan stays active · target and port selected for the next scan");
                }
            }
            Act::DriveRefresh => page_drives::refresh(self),
            Act::DriveChoosePath => {
                if let Some(path) = anyui::FileDialog::open_folder() {
                    self.tf[TF_DRIVE_MOUNT].set_text(&path);
                }
            }
            Act::SpeedChoosePath => {
                if let Some(path) = anyui::FileDialog::open_folder() {
                    self.set_field(TF_SPEED, &path);
                }
            }
            Act::CertChoosePath => {
                if let Some(path) = anyui::FileDialog::open_file() {
                    self.set_field(TF_CERT_CA, &path);
                }
            }
            Act::DriveOpen => page_drives::open(self),
            Act::DriveSaved(index) => page_drives::saved(self,index),
            Act::DriveSavedPage(delta) => page_drives::saved_page(self,delta),
            Act::DriveAuto => page_drives::toggle_auto(self),
            Act::DriveRemember => page_drives::toggle_remember(self),
            Act::DriveMount => page_drives::mount(self),
            Act::DriveUnmount => page_drives::unmount(self),
            Act::SpeedStart => { let path=self.field_text(TF_SPEED); if let Err(e)=speed::start(&mut self.extra_pool,&path) {self.toast(e);} }
            Act::SpeedConsent => self.speed_consent = !self.speed_consent,
            Act::SpeedHttp => {let url=self.field_text(TF_SPEED_URL);if !self.speed_consent {self.toast("Agree to the test endpoint first");} else if let Err(e)=speed::http_start(&mut self.extra_pool,&url){self.toast(e);}}
            Act::SpeedPeerClient | Act::SpeedPeerServer => {let host=self.field_text(TF_SPEED_HOST);let port=self.field_text(TF_SPEED_PORT).parse::<u16>().unwrap_or(0);if let Err(e)=speed::peer_start(&mut self.extra_pool,&host,port,act==Act::SpeedPeerServer){self.toast(e);}else if act==Act::SpeedPeerClient{book::record(book::K_SPEED,&host);}}
            Act::SpeedStop => speed::cancel(),
            Act::ReportPrivate => self.report_private = !self.report_private,
            Act::ReportCopy => {anyui::clipboard_set(&tools_report::build(self.report_private,false));self.toast("Diagnostic report copied");}
            Act::ReportSave => {if let Some(path)=anyui::FileDialog::save_file("anysonar-diagnostics.html"){let extension=path.to_ascii_lowercase();let html=extension.ends_with(".html")||extension.ends_with(".htm");if anyos_std::fs::write_bytes(&path,tools_report::build(self.report_private,html).as_bytes()).is_err(){self.toast("The report could not be saved");}}}
            Act::ToolsCopy => {anyui::clipboard_set(&tools_worker::report());self.toast("Tool result copied (contains target information)");}
            Act::DomainConsent => {tools_worker::PUBLIC.fetch_xor(true,Ordering::AcqRel);}
            Act::DomainStart => {let host=self.field_text(TF_CERT);let consent=tools_worker::PUBLIC.load(Ordering::Acquire);if let Err(e)=tools_worker::domain_start(&mut self.extra_pool,&host,consent){self.toast(e);}else{book::record(book::K_CERT,&host);}}
            Act::SubnetProbe => {let input=self.field_text(TF_SUBNET);if let Err(e)=tools_worker::subnet_probe(&mut self.extra_pool,&input){self.toast(e);}else{book::record(book::K_SUBNET,&input);}}
            Act::CertStart => {let host=self.field_text(TF_CERT); let ca=self.field_text(TF_CERT_CA); if let Err(e)=tools_worker::start(&mut self.extra_pool,&host,&ca) {self.toast(e);}else{book::record(book::K_CERT,&host);} }
            Act::Nav(p) => self.goto(p),
            Act::ScanStart => {
                if scan::start(&mut self.scan_pool) {
                    self.selected = None;
                    self.dev_scroll = 0;
                } else {
                    self.toast("The previous scan is still finishing…");
                }
            }
            Act::ScanStop => scan::stop(),
            Act::HealthStart => { if let Err(e)=health::start(&mut self.health_pool,self.health_external,false,false) { self.toast(&e); } }
            Act::HealthPublicDns => { if let Err(e)=health::start(&mut self.health_pool,self.health_external,true,false) { self.toast(&e); } }
            Act::HealthPortal => {
                // An HTTP URL that a captive portal intercepts and redirects to its login page.
                if anyos_std::process::launch_app("/Applications/Surf.app","Surf http://connectivitycheck.gstatic.com/generate_204")==u32::MAX { self.toast("Surf could not be started"); }
            }
            Act::HealthRouter => {
                let gw=util::net_cfg().gw;
                if gw==[0;4] || anyos_std::process::launch_app("/Applications/Surf.app",&format!("Surf http://{}/",util::ip_str(&gw)))==u32::MAX { self.toast("The router page could not be opened"); }
            }
            Act::HealthWatch => { self.health_watch=!self.health_watch; self.watch_at=util::now_ms(); }
            Act::HealthAuto => self.health_auto=!self.health_auto,
            Act::HealthCopy => {
                let text=health_report::build(&health::ST.lock().clone(),&health::RUNS.lock());
                anyui::clipboard_set(&text); self.toast("Report copied (private IPs masked)");
            }
            Act::HealthSave => {
                let text=health_report::build(&health::ST.lock().clone(),&health::RUNS.lock());
                match store::dir() {
                    Some(dir) => {
                        let path=format!("{}/health-report.md",dir);
                        if anyos_std::fs::write_bytes(&path,text.as_bytes()).is_ok() { self.toast(&tr!("Report saved: {}",path)); } else { self.toast("The report could not be saved"); }
                    }
                    None => self.toast("No user folder available"),
                }
            }
            Act::HealthStop => health::stop(),
            Act::HealthExternal => self.health_external=!self.health_external,
            Act::DeviceEdit(ip) => {
                let selected=scan::ST.lock().devices.iter().find(|d|d.ip==ip).cloned();
                if let Some(d)=selected { self.editor=Some(ip); self.set_field(TF_ALIAS,&d.alias); self.edit_kind=d.kind_override.map(|k|k as usize+1).unwrap_or(0); }
            }
            Act::EditKind(dir) => { self.edit_kind=(self.edit_kind as i32+dir as i32+17).rem_euclid(17) as usize; }
            Act::EditSave => {
                if let Some(ip)=self.editor.take() {
                    scan::edit(ip,&self.field_text(TF_ALIAS),if self.edit_kind==0 {None}else{Some(names::Kind::from_id(self.edit_kind-1))});
                    self.toast("Device name and type saved");
                }
            }
            Act::EditCancel => self.editor=None,
            Act::DeviceAddress(ip,index)=>{
                self.drive_device = None;
                let target={let st=scan::ST.lock();st.devices.iter().find(|d|d.ip==ip).and_then(|d|d.addresses.get(index)).map(|a|a.target.clone())};
                if let Some(target)=target{
                    if let Err(e)=util::validate_target(&target){self.toast(&e);}
                    else{let mut st=scan::ST.lock();if let Some(d)=st.devices.iter_mut().find(|d|d.ip==ip){d.ip=target.ip;d.address_choice=true;d.ports.clear();d.fingerprinted=false;self.selected=Some(target.ip);}}
                }
            }
            Act::DeviceTrust(ip) => { scan::trust(ip); self.toast("Device marked as known"); }
            Act::DeviceWake(ip) => {
                match wake::start(&mut self.wake_pool,ip) {
                    Err(e)=>self.toast(&e),
                    Ok(())=>{ self.wake_was_running=true; self.toast("Wake-on-LAN started – waiting for an answer"); }
                }
            }
            Act::Family(ping) => {
                if !ping { self.drive_port_target = None; }
                let value=if ping{&util::PING_FAMILY}else{&util::PORT_FAMILY};
                value.store((value.load(Ordering::Acquire)+1)%3,Ordering::Release);
            }
            Act::WakeStop => wake::stop(),
            Act::SelectDevice(ip) => {
                self.selected = Some(ip);
                self.dev_reveal = util::now_ms().wrapping_add(2500);
                if double {
                    self.perform(Act::DeviceTool(ip, 1), false);
                }
            }
            Act::DeviceOpen(ip) => { self.drive_device = None; self.selected = Some(ip); self.mon_scroll = 0; self.goto(7); }
            Act::DeviceTool(ip, tool) => {
                let s = util::target_for_ip(ip).display();
                match tool {
                    1 => {
                        self.set_field(TF_PORTS_TARGET, &s);
                        self.goto(1);
                        ports::stop();
                        self.pending = Some((Act::PortsStart, util::now_ms()));
                    }
                    2 => {
                        self.set_field(TF_PING, &s);
                        self.goto(2);
                        diag::ping_stop();
                        self.pending = Some((Act::PingStart, util::now_ms()));
                    }
                    4 => {
                        self.set_field(TF_DNS, &util::ip_str(&ip));
                        self.goto(4);
                        self.pending = Some((Act::DnsRun, util::now_ms()));
                    }
                    _ => {
                        self.set_field(TF_TRACE, &s);
                        self.goto(3);
                        diag::trace_stop();
                        self.pending = Some((Act::TraceStart, util::now_ms()));
                    }
                }
            }
            Act::DeviceWeb(ip, port) => {
                let svc = ports::service_name(port, ports::Proto::Tcp);
                let msg = ports::open_service(ip, port, svc);
                self.toast(&msg);
            }
            Act::MonCheck(ip, port, udp) => { if let Err(e) = portcheck::start(&mut self.check_pool, ip, port, udp) { self.toast(&e); } }
            Act::MonTab(t) => { self.mon_tab = t.min(1); self.mon_scroll = 0; }
            Act::MonRange(r) => { self.mon_range = r.min(1); }
            Act::MonSelect(ip) => { if self.selected != Some(ip) { self.drive_device = None; } self.selected = Some(ip); self.mon_scroll = 0; }
            Act::MonJump(ip, what) => match what {
                page_device::J_PORTS => self.perform(Act::DeviceTool(ip, 1), false),
                page_device::J_PING => self.perform(Act::DeviceTool(ip, 2), false),
                page_device::J_TRACE => self.perform(Act::DeviceTool(ip, 3), false),
                page_device::J_DNS => self.perform(Act::DeviceTool(ip, 4), false),
                _ => {
                    self.selected = Some(ip);
                    self.goto(0);
                    if !scan::RUN.load(Ordering::Relaxed) { self.perform(Act::ScanStart, false); self.selected = Some(ip); }
                }
            },
            Act::PortsSettings => self.ports_settings = true,
            Act::TraceSettings => { self.trace_settings=true; self.geo_confirm=false; }
            Act::TraceSettingsClose => { self.trace_settings=false; self.geo_confirm=false; }
            Act::TraceMap(on) => { if self.trace_map_3d != on { self.map_view.reset_view(); } self.trace_map_3d=on; }
            Act::GeoSource(src) => {
                if src==geo::SRC_DBIP && !geo::DBIP_OK.load(Ordering::Acquire) { self.geo_confirm=true; }
                else { geo::SOURCE.store(src,Ordering::Release); }
            }
            Act::GeoAgree => {
                geo::DBIP_OK.store(true,Ordering::Release);
                if !geo::CITY_ON.load(Ordering::Acquire) && geo::dbip_installed() {
                    geo::SOURCE.store(geo::SRC_DBIP,Ordering::Release);
                }
                self.geo_confirm=false;
                self.toast("DB-IP Lite active – the source is named below the world map");
            }
            Act::GeoCancel => { self.geo_confirm=false; if !geo::DBIP_OK.load(Ordering::Acquire) { geo::CITY_ON.store(false,Ordering::Release); } }
            Act::GeoCity => {
                let on=!(geo::CITY_ON.load(Ordering::Acquire) && geo::DBIP_OK.load(Ordering::Acquire));
                geo::CITY_ON.store(on,Ordering::Release);
                if on && !geo::DBIP_OK.load(Ordering::Acquire) { self.geo_confirm=true; }
            }
            Act::GeoRevoke => {
                geo::DBIP_OK.store(false,Ordering::Release);
                geo::CITY_ON.store(false,Ordering::Release);
                geo::SOURCE.store(geo::SRC_RIR,Ordering::Release);
                self.toast("Consent withdrawn – registration data of the RIRs is active");
            }
            Act::PortsExpert => {
                self.ports_expert = !self.ports_expert;
                if !self.ports_expert { self.ports_mode=0; self.multi_mode=0; }
            }
            Act::PortsModalClose => { self.ports_settings=false; self.port_detail=None; self.ssh_target=None; self.hist_detail=None; self.hist_detail_scroll=0; }
            Act::PortsSlow => self.slow_scan=!self.slow_scan,
            Act::PortsSyn => self.syn_scan=!self.syn_scan,
            Act::PortsRescan => self.rescan=!self.rescan,
            Act::PortsExport => {
                if let Some(path)=anyui::FileDialog::save_file("anysonar-export.json") {
                    let json=port_history::export_all();
                    self.toast(if anyos_std::fs::write_bytes(&path,json.as_bytes()).is_ok() {"Data exported as JSON"} else {"Export failed"});
                }
            }
            Act::PortsImport => {
                if let Some(path)=anyui::FileDialog::open_file() {
                    match read_import(&path) {
                        Ok(bytes) => match port_history::import_all(&bytes) {
                            Ok(msg) => self.toast(&msg),
                            Err(e) => self.toast(&e),
                        },
                        Err(e) => self.toast(e),
                    }
                }
            }
            Act::ActOpen(i) => page_activity::open(self,i),
            Act::ActClose => page_activity::close(self),
            Act::ActBack => { self.act_sel=None; self.act_scroll=0; }
            Act::ActClear => page_activity::clear(self),
            Act::ActSelect(i) => { self.act_sel=Some(i); self.act_scroll=0; }
            Act::ActScroll(d) => self.act_scroll=(self.act_scroll as i32+d as i32).max(0) as usize,
            Act::HistOpen(ip,port,udp) => { self.hist_detail=Some((ip,port,udp)); self.hist_detail_scroll=0; }
            Act::HistScroll(d) => self.hist_detail_scroll=(self.hist_detail_scroll as i32+d as i32).max(0) as usize,
            Act::HistClear => {
                let now=util::now_ms();
                if self.hist_clear_at!=0 && now.wrapping_sub(self.hist_clear_at)<4000 {
                    port_history::clear(); self.hist_clear_at=0; self.hist_scroll=0; self.toast("Port history deleted");
                } else { self.hist_clear_at=now; self.toast("Click again to delete for good"); }
            }
            Act::PortsDetailScroll(d) => self.detail_scroll = (self.detail_scroll as i32+d as i32).max(0) as usize,
            Act::PortsDetailAction => {
                if let Some((ip,p))=self.port_detail.take() { self.open_port_service(ip,p.port,&p.service); }
            }
            Act::PortsCopy => {
                if let Some((ip,p))=&self.port_detail {
                    let report=page_ports::detail_report(*ip,p);
                    anyui::clipboard_set(&report); self.toast("Port details copied");
                }
            }
            Act::SshConnect => {
                if let Some((ip,port))=self.ssh_target {
                    if let Some(cmd)=port_rules::ssh_command(&format!("{}", ip),port,&self.field_text(TF_SSH_USER)) {
                        anyui::clipboard_set(&cmd);
                        let tid=anyos_std::process::launch_app("/Applications/Terminal.app", &anyos_std::format!("Terminal --run {}",cmd));
                        self.toast(if tid==u32::MAX {"Terminal could not be started"}else{"SSH started in Terminal"});
                        self.ssh_target=None; self.set_field(TF_SSH_USER,"");
                    } else { self.toast("Enter a valid SSH user name"); }
                }
            }
            Act::PortsMode(m) => { if self.ports_expert || m==0 { self.ports_mode = m; } },
            Act::PortsProto(p) => self.ports_proto = p,
            Act::PortsStart => page_ports::start(self),
            Act::PortsStop => ports::stop(),
            Act::PortsPause => if ports::paused() { ports::resume() } else { ports::pause() },
            Act::PortsTab(t) => self.ports_tab = t,
            Act::MultiMode(m) => { if self.ports_expert || m==0 { self.multi_mode = m; } },
            Act::MultiStart => page_ports::multi_start(self),
            Act::MultiStop => netscan::stop(),
            Act::MultiPause => if netscan::paused() { netscan::resume() } else { netscan::pause() },
            Act::MultiSelect(ip) => {
                self.graph.toggle_host(ip);
            }
            Act::GraphFamily=>{util::VIEW_FAMILY.store((util::VIEW_FAMILY.load(Ordering::Acquire)+1)%3,Ordering::Release);}
            Act::GraphRoutes => {
                self.graph.routes = !self.graph.routes;
                self.graph.reset_view();
            }
            Act::GraphView(flat) => {
                if self.graph.flat != flat {
                    self.graph.flat = flat;
                    self.graph.reset_view();
                }
            }
            Act::GraphZoom(d) => self.graph.zoom_by(if d > 0 { 1.4 } else { 1.0 / 1.4 }),
            Act::GraphReset => self.graph.reset_view(),
            Act::TraceSelect(a, b) => {
                self.trace_sel = if self.trace_sel == Some((a, b)) { None } else { Some((a, b)) };
                self.trace_reveal = true;
            }
            Act::MapReset => self.map_view.reset_view(),
            Act::MapZoom(d) => self.map_view.zoom_by(if d > 0 { 1.4 } else { 1.0 / 1.4 }, self.trace_map_3d),
            Act::RadarReset => self.radar.reset_view(),
            Act::RadarZoom(d) => self.radar.zoom_by(if d > 0 { 1.4 } else { 1.0 / 1.4 }),
            Act::PortOpen(port, udp) => {
                let result = { let st=ports::ST.lock(); st.results.iter().find(|r|r.port==port && (r.proto==ports::Proto::Udp)==udp).cloned().map(|r|(st.ip,r)) };
                if let Some(result)=result { self.port_detail=Some(result); self.detail_scroll=0; }
            }
            Act::PingInterval(ms) => {
                self.ping_interval = ms;
                diag::PING_INTERVAL.store(ms, Ordering::Relaxed);
            }
            Act::PingWindow(ms) => self.ping_window = ms,
            Act::PingSelect(i) => {
                // Toggle; at least one target stays selected.
                let next = self.ping_sel ^ (1u8 << (i & 7));
                if next != 0 { self.ping_sel = next; }
            }
            Act::PingPreset(i) => {
                let gw = util::net_cfg().gw;
                let value = match i {
                    0 if gw != [0; 4] => util::ip_str(&gw),
                    0 => { self.toast("No router known"); return; }
                    1 => String::from("1.1.1.1"),
                    2 => String::from("9.9.9.9"),
                    _ => String::from("8.8.8.8"),
                };
                let text = self.field_text(TF_PING);
                let mut list: Vec<String> = text.split(|c: char| c == ',' || c == ';' || c.is_whitespace())
                    .filter(|t| !t.is_empty()).map(String::from).collect();
                if let Some(p) = list.iter().position(|t| *t == value) { list.remove(p); }
                else if list.len() >= diag::MAX_TARGETS { self.toast(&tr!("At most {} targets at the same time", diag::MAX_TARGETS)); return; }
                else { list.push(value); }
                self.set_field(TF_PING, &list.join(", "));
            }
            Act::PingStart => {
                let target = self.field_text(TF_PING);
                match diag::ping_start(&mut self.ping_pool, &target, self.ping_interval) {
                    Ok(_) => book::record(book::K_PING, &target),
                    Err(e) => self.toast(&e),
                }
            }
            Act::PingStop => diag::ping_stop(),
            Act::TraceStart => {
                let target = self.field_text(TF_TRACE);
                self.trace_scroll = 0;
                self.trace_sel = None;
                self.map_view.reset_view();
                match diag::trace_start(&mut self.trace_pool, &target) {
                    Ok(_) => book::record(book::K_TRACE, &target),
                    Err(e) => self.toast(&e),
                }
            }
            Act::TraceStop => diag::trace_stop(),
            Act::DnsType(t) => self.dns_type = t,
            Act::DnsServer(i) => self.dns_server = i,
            Act::DnsRun => page_diag::dns_run(self),
            Act::PublicIp => { diag::public_ip_start(&mut self.pub_pool); wan::start(&mut self.wan_pool); }
            Act::WanRemember => { if let Some(cc)=wan::public_ip().and_then(geo::code) { wan::set_home(&cc); self.toast("Country of the connection remembered"); } }
            Act::WanForget => wan::set_home(""),
            Act::Sort(list, col) => {
                let l = list as usize;
                if l < ui::SORT_LISTS {
                    self.sorts[l] = self.sorts[l].clicked(col);
                    match list {
                        ui::SORT_DEVICES => self.dev_scroll = 0,
                        ui::SORT_PORTS => self.port_scroll = 0,
                        ui::SORT_HOPS => self.trace_scroll = 0,
                        ui::SORT_DNS => self.dns_scroll = 0,
                        ui::SORT_HOSTS => self.multi_scroll = 0,
                        _ => self.net.conn_scroll = 0,
                    }
                }
            }
            Act::BookStar(kind) => book::toggle_star(self, kind),
            Act::BookPick(kind, idx) => book::pick(self, kind, idx),
            Act::BookMore(kind) => book::more(self, kind),
            Act::Noop => {}
        }
    }

    fn list_scroll(&mut self, id: u8) -> &mut usize {
        match id {
            0 => { self.dev_reveal = 0; &mut self.dev_scroll }
            1 => &mut self.port_scroll,
            2 => &mut self.trace_scroll,
            3 => &mut self.dns_scroll,
            5 => &mut self.multi_scroll,
            6 => &mut self.hist_scroll,
            page_device::SCROLL_ID => &mut self.mon_scroll,
            page_activity::SCROLL_ID => &mut self.act_scroll,
            _ => &mut self.net.conn_scroll,
        }
    }

    fn wheel(&mut self, dz: i32) {
        let (mx, my) = (self.ui.mx, self.ui.my);
        if self.graph.contains(mx, my) {
            self.graph.wheel(dz, mx, my);
            return;
        }
        if self.page == 0 && self.radar.contains(mx, my) {
            self.radar.wheel(dz);
            return;
        }
        if self.page == 3 && self.map_view.contains(mx, my) {
            self.map_view.wheel(dz, mx, my, self.trace_map_3d);
            return;
        }
        let Some(id) = self.ui.scrolls.iter().rev().find(|(r, _)| r.contains(mx, my)).map(|(_, id)| *id) else {
            return;
        };
        // Down moves the page to its end and then the list below the pointer,
        // up the other way round.
        if let Some(&(view, PAGE_SCROLL)) = self.ui.scrolls.first() {
            let end = (page_height(self.page, self.ports_tab == 1) - view.h).max(0) as usize;
            let list = if id == PAGE_SCROLL { 0 } else { *self.list_scroll(id) };
            let at = &mut self.page_scroll[self.page];
            if dz < 0 && *at < end {
                *at = (*at + 56).min(end);
                return;
            }
            if dz > 0 && list == 0 {
                *at = at.saturating_sub(56);
                return;
            }
            if id == PAGE_SCROLL {
                return;
            }
        }
        let target = self.list_scroll(id);
        let step = 3;
        if dz > 0 {
            *target = target.saturating_sub(step);
        } else if dz < 0 {
            *target += step;
        }
    }

    fn submit(&mut self, field: usize) {
        match field {
            TF_ALIAS => self.perform(Act::EditSave,false),
            TF_SSH_USER => self.perform(Act::SshConnect, false),
            TF_SCAN_PARALLEL | TF_SCAN_TIMEOUT | TF_SCAN_DELAY => {},
            TF_DRIVE_SEARCH => self.perform(Act::DriveScan, false),
            TF_DRIVE_SOURCE => self.perform(Act::DriveDiscover, false),
            TF_DRIVE_MOUNT | TF_DRIVE_USER | TF_DRIVE_PASSWORD => self.perform(Act::DriveMount, false),
            TF_MULTI => self.perform(Act::MultiStart, false),
            TF_PORTS_RANGE if self.ports_tab == 1 => self.perform(Act::MultiStart, false),
            TF_PORTS_TARGET | TF_PORTS_RANGE => self.perform(Act::PortsStart, false),
            TF_PING => self.perform(Act::PingStart, false),
            TF_TRACE => self.perform(Act::TraceStart, false),
            _ => self.perform(Act::DnsRun, false),
        }
    }
}

fn gfx_text_mono(fb: &mut Fb, x: i32, y: i32, s: &str) {
    fb.text(x, y, 13, gfx::FONT_MONO, ui::TEXT, s);
}

/// Read an export file; never trust the reported size.
fn read_import(path:&str)->Result<Vec<u8>,&'static str>{
    const LIMIT:usize=8*1024*1024;
    let fd=anyos_std::fs::open(path,0);
    if fd==u32::MAX { return Err("The file could not be opened"); }
    let mut bytes=Vec::new(); let mut chunk=[0u8;4096];
    while bytes.len()<=LIMIT {
        let n=anyos_std::fs::read(fd,&mut chunk);
        if n==0 || n==u32::MAX { break; }
        bytes.extend_from_slice(&chunk[..(n as usize).min(chunk.len())]);
    }
    anyos_std::fs::close(fd);
    if bytes.len()>LIMIT { Err("The file is too large for an anySonar export") } else { Ok(bytes) }
}

fn main() {
    let mut raw=[0u8;512];let raw_args=anyos_std::process::args(&mut raw);
    let args=anyos_std::args::tokenize(raw_args);
    if let Some(i) = args.iter().position(|a| a == "--health-reference-selftest") {
        if let Some(case) = args.get(i + 1) {
            health_acceptance::run(case, args.iter().any(|a| a == "--ipv4-only"), args.iter().any(|a| a == "--ipv6-only"));
        }
        return;
    }
    if args.iter().any(|a|a=="--dual-selftest") {dual_acceptance::run(args.iter().any(|a|a=="--ipv6-only"));return;}
    if let Some(i)=args.iter().position(|a|a=="--tools-selftest") {
        if let (Some(endpoint),Some(ca))=(args.get(i+1),args.get(i+2)){tools_worker::acceptance(endpoint,ca);}return;
    }
    if args.iter().any(|a|a=="--nas-auto-launch-setup") {page_drives::acceptance_auto_launch_setup();return;}
    if args.iter().any(|a|a=="--nas-auto-setup") {page_drives::acceptance_auto_setup();return;}
    if args.iter().any(|a|a=="--nas-auto-verify") {page_drives::acceptance_auto_verify();return;}
    if args.iter().any(|a|a=="--nas-auth-selftest") {page_drives::acceptance_auth();return;}
    if let Some(i)=args.iter().position(|a|a=="--network-block-selftest"){if let Some(source)=args.get(i+1){page_drives::block_selftest(source);}return;}
    if args.iter().any(|a|a=="--protocol-discovery-selftest") {page_drives::protocol_selftest();return;}
    if args.iter().any(|a|a=="--drive-discovery-selftest") {page_drives::discovery_selftest();return;}
    if args.iter().any(|a|a=="--nas-selftest") {page_drives::acceptance();return;}
    if let Some(i)=args.iter().position(|a|a=="--speed-selftest") {if let Some(endpoint)=args.get(i+1){speed::acceptance(endpoint);}return;}
    if args.iter().any(|a|a=="--reconnect") {page_drives::reconnect_saved();return;}
    if !anyui::init() {
        return;
    }
    anyos_std::i18n::init();
    gfx::init_math();
    store::init();
    security::init();
    port_history::init();
    devdata::init();

    let (_, _, area_w, area_h) = anyui::work_area();
    let w = 1280u32.min(area_w.saturating_sub(40)).max(900);
    let h = 820u32.min(area_h.saturating_sub(48)).max(MIN_H);
    let win = anyui::Window::new("anySonar", -1, -1, w, h);
    win.set_min_size(900, MIN_H);
    win.set_color(0xFF02_0814);

    let canvas = anyui::Canvas::new(w, h);
    canvas.set_dock(anyui::DOCK_FILL);
    win.add(&canvas);

    let placeholders = [
        "IP address or domain",
        "e.g. 1-1024, 3389, 8000-8100",
        "e.g. 1.1.1.1 or example.com",
        "e.g. anyos.org or 8.8.8.8",
        "Domain or IP, e.g. wikipedia.org",
        "Server IP",
        "e.g. 192.168.1.0/24, 10.0.0.5-40, nas.local",
        "Own device name (empty = automatic)",
        "", "", "",
        "e.g. 500ms, 5s, 2min",
        "//server/share", "/mnt/nas", "/mnt/nas", "192.168.1.42/24", "example.org", "User", "Password", "Reason", "LAN peer", "5201", "http://server/test", "CA file (PEM/DER, empty = system)", "IP range or several servers",
    ];
    let mut tf = Vec::new();
    for (i, ph) in placeholders.iter().enumerate() {
        let f = anyui::TextField::new();
        f.set_placeholder(tr::t(ph));
        f.set_color(0x0000_0000); // transparent: the canvas draws the frame
        f.set_text_color(0xFFDE_F0FF);
        f.set_font_size(14);
        f.set_size(200, 26);
        f.set_visible(false);
        win.add(&f);
        let idx = i;
        f.on_submit(move |_| app().submit(idx));
        tf.push(f);
    }
    tf[TF_DRIVE_PASSWORD].set_password_mode(true);
    let cfg=util::net_cfg();
    tf[TF_SUBNET].set_text(&format!("{}/{}",util::ip_str(&cfg.ip),util::prefix_len(&cfg.mask)));
    tf[TF_SPEED_PORT].set_text("5201");
    tf[TF_SCAN_PARALLEL].set_text("32");
    tf[TF_SCAN_TIMEOUT].set_text("1200");
    tf[TF_PORTS_RANGE].set_text("1-1024");
    tf[TF_DNS].set_text("wikipedia.org");
    tf[TF_DNS_SERVER].set_text("9.9.9.9");
    tf[TF_PING].set_text("1.1.1.1");
    tf[TF_TRACE].set_text("1.1.1.1");
    tf[TF_MULTI].set_text(&util::own_subnet());
    tf[TF_DRIVE_SEARCH].set_text(&util::own_subnet());
    let gw = util::net_cfg().gw;
    if gw != [0; 4] {
        tf[TF_PORTS_TARGET].set_text(&util::ip_str(&gw));
    }

    let now = util::now_ms();
    unsafe {
        APP = Some(App {
            win,
            canvas,
            ui: Ui { fb: Fb::new(), hits: Vec::new(), scrolls: Vec::new(), mx: -1, my: -1, t: 0.0 },
            bg: ui::Background::new(),
            radar: radar::Radar::new(),
            page: 6,
            page_since: now,
            last_ms: now,
            start_ms: now,
            scan_pool: util::Pool::new(),
            ports_pool: util::Pool::new(),
            ping_pool: util::Pool::new(),
            trace_pool: util::Pool::new(),
            dns_pool: util::Pool::new(),
            pub_pool: util::Pool::new(),
            netscan_pool: util::Pool::new(),
            health_pool: util::Pool::new(), wake_pool: util::Pool::new(), check_pool: util::Pool::new(), save_pool: util::Pool::new(),
            save_at: now, settings_json: String::new(), health_external: false, health_watch: false, health_auto: true, watch_at: now, auto_pending: false, net_sig: None, net_sig_at: now,
            editor: None, edit_kind: 0, wake_was_running: false,
            tf,
            tf_want: [None; TF_COUNT],
            tf_applied: [Some(Rect::new(-1, -1, 0, 0)); TF_COUNT],
            selected: None, drive_device: None,
            dev_scroll: 0, dev_hover: None, dev_reveal: 0,
            ports_mode: 0, drive_port_target: None,
            ports_expert:false, ports_settings:false, port_detail:None, detail_scroll:0, ssh_target:None,
            ports_proto: 0,
            port_scroll: 0,
            ports_tab: 0,
            slow_scan: false, syn_scan: false, rescan: false, hist_scroll: 0, hist_detail: None, hist_detail_scroll: 0, hist_clear_at: 0, act_view: None, act_sel: None, act_scroll: 0, act_clear_at: 0,
            multi_mode: 0,
            multi_scroll: 0,
            graph: graph::Graph::new(),
            ping_interval: 1000,
            ping_window: 60_000,
            ping_sel: 1,
            trace_scroll: 0, trace_sel: None, trace_hover: None, trace_reveal: false,
            trace_map_3d: true, map_view: worldmap::MapView::new(), geo_pool: util::Pool::new(), wan_pool: util::Pool::new(), trace_settings: false, geo_confirm: false,
            dns_type: dns::T_A,
            dns_server: 0,
            dns_scroll: 0,
            sorts: [ui::Sort::NONE; ui::SORT_LISTS],
            net: page_net::NetPage::new(),
            drives: page_drives::DrivePage::new(),
            speed_consent: false,
            report_private: false,
            page_scroll: [0; PAGES.len()],
            book_pages: [book::Page::default(); book::KINDS],
            extra_pool: util::Pool::new(),
            toast: None,
            last_click: (0, Act::Noop),
            pending: None,
            mon_scroll: 0,
            mon_tab: 0,
            mon_range: 0,
            sample_at: now,
        });
    }

    let a = app();
    geo::detect_optional_tables();
    a.restore_settings();
    if let Some(i)=args.iter().position(|s|s=="--page") {if let Some(page)=args.get(i+1).and_then(|s|s.parse::<usize>().ok()).filter(|p|*p<PAGES.len()){a.goto(page);}}

    let error=store::error(); if !error.is_empty() { a.toast(&error); }
    let error=port_history::error(); if !error.is_empty() { a.toast(&error); }
    a.canvas.on_mouse_down(|x, y, b| {
        if b == 1 {
            app().mouse_down(x, y);
        }
    });
    a.canvas.on_mouse_up(|x, y, _b| app().mouse_up(x, y));
    a.canvas.on_mouse_move(|x, y| {
        let a = app();
        a.ui.mx = x;
        a.ui.my = y;
        a.graph.mouse_move(x, y);
        a.radar.mouse_move(x, y);
        let three_d = a.trace_map_3d;
        a.map_view.mouse_move(x, y, three_d);
    });
    a.canvas.on_wheel(|dz| app().wheel(dz));
    // Before the window goes: on_close comes after its text fields are gone, and
    // the settings would be saved with empty inputs.
    a.win.on_close_request(|_| {
        scan::stop();
        ports::stop();
        netscan::stop();
        health::stop(); wake::stop();
        scan::checkpoint();
        store::set_settings(app().settings());
        save_all();
        diag::ping_stop();
        diag::trace_stop();
        anyui::quit();
    });

    // Vendor database (~0.5 MB) is loaded once, then discovery starts.
    names::load_oui();
    scan::start(&mut a.scan_pool);

    anyui::set_timer(FRAME_MS, || app().frame());
    a.frame();
    anyui::run();
}
