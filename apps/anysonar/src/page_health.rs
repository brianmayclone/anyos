use crate::{
    gfx::{Fb, FONT_BOLD, FONT_REG},
    health, health_rules::{self, Diagnosis},
    page_sonar::header,
    ui::{self, Act, BtnStyle, Rect},
    util, App,
};
use anyos_std::{format, String};
use core::sync::atomic::Ordering;
fn wrapped(fb: &mut Fb, r: Rect, text: &str, color: u32, size: u16) {
    let mut line = String::new();
    let mut y = r.y;
    for word in text.split_whitespace() {
        let next = if line.is_empty() {
            String::from(word)
        } else {
            format!("{} {}", line, word)
        };
        if Fb::text_w(&next, size, FONT_REG) > r.w && !line.is_empty() {
            if y + size as i32 > r.bottom() {
                return;
            }
            fb.text_fit(r.x, y, size, FONT_REG, color, &line, r.w);
            y += size as i32 + 5;
            line = word.into();
        } else {
            line = next;
        }
    }
    if y + size as i32 <= r.bottom() {
        fb.text_fit(r.x, y, size, FONT_REG, color, &line, r.w);
    }
}
fn level_color(level: u8) -> u32 {
    match level {
        0 => ui::GREEN,
        1 => ui::YELLOW,
        _ => ui::RED,
    }
}
fn step_color(state: u8) -> u32 {
    match state {
        2 => ui::GREEN,
        3 => ui::YELLOW,
        4 => ui::RED,
        _ => ui::CYAN_DIM,
    }
}

/// One action per finding: the next sensible thing to do.
fn action_for(d: Diagnosis, public_tested: bool) -> Option<(&'static str, Act)> {
    Some(match d {
        Diagnosis::Portal => ("Anmeldeseite öffnen", Act::HealthPortal),
        Diagnosis::Dns if !public_tested => ("Öffentlichen DNS testen", Act::HealthPublicDns),
        Diagnosis::Dns | Diagnosis::DnsServer => ("DNS-Abfrage öffnen", Act::Nav(4)),
        Diagnosis::Gateway => ("Router anpingen", Act::Nav(2)),
        Diagnosis::Upstream | Diagnosis::Modem => ("Router-Seite öffnen", Act::HealthRouter),
        Diagnosis::Link | Diagnosis::Address | Diagnosis::Apipa => ("Netzwerk-Info öffnen", Act::Nav(5)),
        _ => return None,
    })
}

pub fn draw(app: &mut App, area: Rect) {
    if !health::LOADED.load(Ordering::Acquire) {
        health::load_runs();
    }
    let s = health::ST.lock().clone();
    let running = health::RUN.load(Ordering::Relaxed);
    let body = header(
        app,
        area,
        "Gesundheitscheck",
        "IPv4 und IPv6: Verbindung, Router, DNS und Internet",
    );
    ui::button(
        &mut app.ui,
        Rect::new(area.right() - 150, area.y + 6, 150, 38),
        if running { "Abbrechen" } else { "Netzwerk prüfen" },
        if running { Act::HealthStop } else { Act::HealthStart },
        if running { BtnStyle::Danger } else { BtnStyle::Primary },
        running || !app.health_pool.busy(),
    );

    // Options and report actions.
    let mut x = body.x;
    x += ui::chip(&mut app.ui, x, body.y, "Internettests", app.health_external, Act::HealthExternal, !running) + 8;
    x += ui::chip(&mut app.ui, x, body.y, "Wächter", app.health_watch, Act::HealthWatch, true) + 8;
    ui::chip(&mut app.ui, x, body.y, "Auto bei Netzwechsel", app.health_auto, Act::HealthAuto, true);
    let can_report = s.diagnosis.is_some();
    ui::button(
        &mut app.ui,
        Rect::new(body.right() - 96, body.y, 96, 28),
        "Speichern",
        Act::HealthSave,
        BtnStyle::Secondary,
        can_report,
    );
    ui::button(
        &mut app.ui,
        Rect::new(body.right() - 96 - 8 - 130, body.y, 130, 28),
        "Bericht kopieren",
        Act::HealthCopy,
        BtnStyle::Secondary,
        can_report,
    );

    // Verdict + signal path.
    let vr = Rect::new(body.x, body.y + 38, body.w, 140);
    let c = ui::card(&mut app.ui, vr, "ERGEBNIS");
    let level=s.diagnosis.map(|d|d.level());
    let vcol = level.map(level_color).unwrap_or(ui::CYAN_DIM);
    let t = app.ui.t;
    if running {
        ui::spinner(&mut app.ui.fb, (c.x + 11) as f32, (c.y + 8) as f32, 10.0, t, ui::CYAN);
    } else {
        app.ui.fb.glow((c.x + 11) as f32, (c.y + 8) as f32, 14.0, vcol, 0.35);
        app.ui.fb.disc((c.x + 11) as f32, (c.y + 8) as f32, 7.0, vcol, 255);
    }
    let action = if running { None } else { s.diagnosis.and_then(|d| {
        if !s.families[0].configured && matches!(d, Diagnosis::Gateway | Diagnosis::Upstream | Diagnosis::Modem) {
            Some(("Netzwerk-Info öffnen", Act::Nav(5)))
        } else { action_for(d, s.public_tested) }
    }) };
    let family_title = crate::dual_health::summary(&s.families[0],&s.families[1]);
    let title = match s.diagnosis {
        Some(d) => d.title(),
        None if running => "Prüfung läuft…",
        None if !s.status.is_empty() => s.status.as_str(),
        None => "Bereit für den Netzwerkcheck",
    };
    let tw = c.w - 34 - if action.is_some() { 196 } else { 0 };
    app.ui.fb.text_fit(c.x + 30, c.y - 2, 17, FONT_BOLD, ui::TEXT, title, tw);
    if let Some((label, act)) = action {
        ui::button(&mut app.ui, Rect::new(c.right() - 190, c.y - 6, 190, 28), label, act, BtnStyle::Secondary, true);
    }
    let help = s.diagnosis.map(|d| d.help()).unwrap_or(
        "Der Check ändert keine Netzwerkeinstellungen. Internettests lassen sich oben zuschalten.",
    );
    wrapped(&mut app.ui.fb, Rect::new(c.x + 30, c.y + 22, c.w - 30, 34), help, ui::TEXT_DIM, 12);
    if s.diagnosis.is_some() {
        app.ui
            .fb
            .text_fit(c.x + 30, c.y + 54, 11, FONT_REG, ui::TEXT_DIM, &family_title, c.w - 30);
    }
    // Signal path: device → router → DNS → internet; a pulse runs while checking.
    let ly = c.bottom() - 20;
    let (x0, x1) = (c.x + 30, c.right() - 30);
    let nodes = ["Gerät", "Router", "DNS", "Internet"];
    let nx = |i: usize| x0 + (x1 - x0) * i as i32 / 3;
    let combined_state = |i: usize| {
        let a = s.steps.get(i).map(|s|s.state).unwrap_or(0);
        let b = s.steps6.get(i).map(|s|s.state).unwrap_or(0);
        if a == 1 || b == 1 { 1 }
        else if (a == 2 && b >= 3) || (b == 2 && a >= 3) { 3 }
        else { a.max(b) }
    };
    for i in 0..3 {
        let st = combined_state(i + 1);
        app.ui.fb.hline(nx(i), ly, nx(i + 1) - nx(i), step_color(st), if st == 0 { 70 } else { 200 });
    }
    for (i, name) in nodes.iter().enumerate() {
        let st = combined_state(i);
        let col = step_color(st);
        app.ui.fb.disc(nx(i) as f32, ly as f32, 4.0, col, 255);
        app.ui.fb.text_center(nx(i), ly + 7, 10, FONT_REG, ui::TEXT_FAINT, name);
    }
    if running {
        let ph = t * 0.7;
        let p = ph - (ph as i32) as f32;
        let px = x0 as f32 + (x1 - x0) as f32 * p;
        app.ui.fb.glow(px, ly as f32, 10.0, ui::CYAN, 0.8);
        app.ui.fb.disc(px, ly as f32, 2.5, ui::TEXT, 255);
    }

    // Step cards.
    let top = vr.bottom() + 10;
    let gap = 12;
    let cw = (body.w - gap) / 2;
    let ch = 112;
    for (i, title) in ["1 · VERBINDUNG", "2 · ROUTER", "3 · DNS", "4 · INTERNET"].iter().enumerate() {
        let r = Rect::new(body.x + (i % 2) as i32 * (cw + gap), top + (i / 2) as i32 * (ch + gap), cw, ch);
        let c = ui::card(&mut app.ui, r, title);
        for (family, steps, y) in [("IPv4", &s.steps, c.y), ("IPv6", &s.steps6, c.y+36)] {
            let state=steps.get(i).map(|s|s.state).unwrap_or(0);
            app.ui.fb.disc((c.x+4) as f32,(y+8) as f32,3.5,step_color(state),255);
            if state==1 {ui::spinner(&mut app.ui.fb,(c.x+4) as f32,(y+8) as f32,7.0,t,ui::CYAN);}
            app.ui.fb.text_fit(c.x+14,y,11,FONT_BOLD,ui::TEXT,family,34);
            wrapped(&mut app.ui.fb,Rect::new(c.x+50,y,c.w-50,34),steps.get(i).map(|s|s.detail.as_str()).unwrap_or("Noch nicht geprüft"),ui::TEXT_DIM,11);
        }
    }

    // Usage lights.
    let qy = top + 2 * ch + gap + 10;
    let v4: anyos_std::Vec<_> = s.series.iter().map(|v| health_rules::quality(v)).collect();
    let v6: anyos_std::Vec<_> = s.series6.iter().map(|v| health_rules::quality(v)).collect();
    let use_v6 = !v4.iter().skip(1).any(Option::is_some) && (v6.iter().skip(1).any(Option::is_some) || (v4.iter().all(Option::is_none) && v6.iter().any(Option::is_some)));
    let series = if use_v6 { &v6 } else { &v4 };
    if series.iter().any(|q| q.is_some()) {
        let shown = series.iter().skip(1).flatten().next().or(series[0].as_ref()).copied();
        for (i, usage) in health_rules::USAGES.iter().enumerate() {
            let w = (body.w - 24) / 3;
            let (g, why) = health_rules::assess(series, i).unwrap_or((0, None));
            let col = level_color(g);
            let r = Rect::new(body.x + i as i32 * (w + 12), qy, w, 64);
            app.ui.fb.rrect(r.x, r.y, r.w, r.h, 10, ui::PANEL, 190);
            app.ui.fb.disc((r.right() - 16) as f32, (r.y + 15) as f32, 4.0, col, 255);
            app.ui.fb.text_fit(r.x + 10, r.y + 7, 12, FONT_BOLD, col, usage.name, r.w - 36);
            if let Some((avg, jitter, loss)) = shown {
                app.ui.fb.text_fit(
                    r.x + 10,
                    r.y + 28,
                    10,
                    FONT_REG,
                    ui::TEXT_DIM,
                    &format!("{} · {} · Jitter {} · {}.{}% Verlust", if use_v6 { "IPv6" } else { "IPv4" }, util::fmt_us(avg), util::fmt_us(jitter), loss / 10, loss % 10),
                    r.w - 20,
                );
            }
            app.ui.fb.text_fit(
                r.x + 10,
                r.y + 44,
                10,
                FONT_REG,
                if g == 0 { ui::TEXT_FAINT } else { col },
                why.unwrap_or("Keine Auffälligkeiten"),
                r.w - 20,
            );
        }
    } else {
        app.ui.fb.text_fit(
            body.x,
            qy + 6,
            12,
            FONT_REG,
            ui::TEXT_DIM,
            "Qualität nicht bewertet: keine erfolgreichen Ping-Messungen (Router ohne ICMP, Internettests aus oder gesperrt).",
            body.w,
        );
    }
    app.ui.fb.text_fit(
        body.x,
        qy + 70,
        10,
        FONT_REG,
        ui::TEXT_FAINT,
        if series.iter().skip(1).all(|s| s.is_none()) {
            "Nur Routerqualität gemessen; Internet, Upload und HD-/4K-Streaming sind nicht bewertet."
        } else {
            "* Nur Latenz/Jitter/Verlust. Upload und HD-/4K-Streaming sind ohne Speedtest nicht bewertet."
        },
        body.w,
    );

    // Timeline of earlier checks in this network.
    let ty = qy + 90;
    if ty + 70 <= body.bottom() {
        let tr = Rect::new(body.x, ty, body.w, body.bottom() - ty);
        let c = ui::card(&mut app.ui, tr, "VERLAUF DIESES NETZES");
        let runs = health::RUNS.lock();
        if runs.is_empty() {
            app.ui.fb.text_fit(c.x, c.y + 4, 12, FONT_REG, ui::TEXT_FAINT, "Noch keine Checks gespeichert.", c.w);
        } else {
            let base = health_rules::baseline(&runs);
            let line = match health_rules::since(&runs) {
                Some((n, lvl)) => format!(
                    "Seit {} {} ({} {})",
                    runs[runs.len() - n].at,
                    if lvl == 0 { "in Ordnung" } else { "mit Hinweisen oder Störung" },
                    n,
                    if n == 1 { "Check" } else { "Checks" }
                ),
                None => String::new(),
            };
            let line = match base {
                Some(b) => format!("{} · üblich: {}", line, util::fmt_us(b)),
                None => line,
            };
            app.ui.fb.text_fit(c.x, c.y - 2, 12, FONT_REG, ui::TEXT_DIM, &line, c.w);
            let samples: anyos_std::Vec<u32> = runs.iter().filter(|r| r.avg > 0).map(|r| r.avg).collect();
            let spark_h = (c.h - 40).max(12);
            ui::sparkline(&mut app.ui.fb, Rect::new(c.x, c.y + 18, c.w, spark_h), &samples, ui::CYAN);
            let n = runs.len();
            let dy = c.y + 18 + spark_h + 8;
            for (i, r) in runs.iter().enumerate() {
                let dx = if n == 1 { c.x + c.w / 2 } else { c.x + (c.w - 8) * i as i32 / (n as i32 - 1) + 4 };
                app.ui.fb.disc(dx as f32, dy as f32, 3.0, level_color(r.diag.level()), 255);
            }
        }
    }
}
