//! Words after the name of the program: the server and its orders, how the game
//! begins, and what tests and pictures ask for.

use crate::state::{AppMode, GameState};
use crate::{clock, demo, lessons, menu, net, save, session, settings, state, weather};

/// Whatever needs no window. True if that was all.
pub fn beside(opts: &str) -> bool {
    if opts.split_whitespace().any(|arg| arg == "--server") {
        // Services look at the exit code.
        if !net::alone::run(opts) {
            anyos_std::process::exit(1);
        }
        return true;
    }
    if let Some((_, order)) = opts.split_once("--tell=") {
        // --after=60 --tell=stop: an order for later.
        let after = opts.split_whitespace().find_map(|arg| arg.strip_prefix("--after=")).and_then(|v| v.parse::<u32>().ok());
        anyos_std::process::sleep(after.unwrap_or(0).min(86_400) * 1000);
        if !net::alone::tell(order.trim()) {
            anyos_std::process::exit(1);
        }
        return true;
    }
    // --outage: a server that falls over; --outage-watch runs beside the game.
    if opts.split_whitespace().any(|arg| arg == "--outage-watch") {
        demo::outage();
        return true;
    }
    if opts.split_whitespace().any(|arg| arg == "--outage") {
        anyos_std::process::spawn_here(demo::FORGER, "Forger --outage-watch");
        anyos_std::process::sleep(2500);
    }
    // --crowd=12 --join=127.0.0.1 --password=...: a server full of guests.
    {
        let of = |name: &str| opts.split_whitespace().find_map(|arg| arg.strip_prefix(name));
        if let Some(count) = of("--crowd-watch=") {
            demo::crowd::run(count.parse().unwrap_or(12));
            return true;
        }
        if opts.split_whitespace().any(|arg| arg == "--night-guest") {
            demo::night::guest();
            return true;
        }
        if opts.split_whitespace().any(|arg| arg == "--together-again") {
            demo::together::again();
            return true;
        }
        if let Some(count) = of("--crowd=") {
            demo::crowd::begin(count);
        }
        // --visitors: three guests who keep trying to come in.
        if opts.split_whitespace().any(|arg| arg == "--visitors") {
            anyos_std::process::spawn_here(demo::FORGER, "Forger --crowd-watch=3");
        }
        if opts.split_whitespace().any(|arg| arg == "--together") {
            demo::together::begin();
        }
    }
    // --company: a server and a second guest come along, for pictures. With
    // --join=127.0.0.1 this window is the guest.
    if opts.split_whitespace().any(|arg| arg == "--company") {
        demo::company(opts.contains("--join="));
    }
    false
}

/// How the game begins, as soon as everything is loaded.
pub fn begin(s: &mut GameState, opts: &str) {
    let number = |name: &str| {
        opts.split_whitespace().find_map(|arg| arg.strip_prefix(name)?.parse::<u32>().ok())
    };
    // --open=ID: go on with a saved world.
    if let Some(id) = opts.split_whitespace().find_map(|arg| arg.strip_prefix("--open=")) {
        menu::open_world(s, id);
        anyos_std::println!("forger: opened {} in {}: known={} deeds={:?} supplies={} cores={}", id, save::data_root(), s.sim.science.research.known, s.sim.science.research.deeds, s.inventory.counts_snapshot().iter().map(|n| *n as u32).sum::<u32>(), s.sim.reactors.units.len());
    }
    if opts.split_whitespace().any(|arg| arg == "--showcase") {
        // Scenes are started from a console, where a letter may be lost.
        anyos_std::println!("forger: showcase with {}", opts);
        state::load_runtime_world(s, save::fresh_world(number("--seed=").unwrap_or(164), number("--land=").unwrap_or(0) as u8, opts.split_whitespace().any(|arg| arg == "--tasks")));
        s.app_mode = AppMode::InGame;
        s.settings.shadows_enabled = true;
        // --rays: with traced light, if the card can.
        s.settings.rays |= opts.split_whitespace().any(|arg| arg == "--rays");
        // --depth=off, light or strong: what is out of focus.
        for (name, depth) in ["off", "light", "strong"].into_iter().zip(settings::DepthBlur::ALL) {
            if opts.split_whitespace().any(|arg| arg.strip_prefix("--depth=") == Some(name)) {
                s.settings.depth = depth;
            }
        }
        // --taa: edges from several pictures.
        if opts.split_whitespace().any(|arg| arg == "--taa") {
            s.settings.smoothing = settings::Smoothing::Pictures;
        }
        for (arg, way) in [("--dlaa", settings::Smoothing::Card), ("--dlss", settings::Smoothing::CardFine), ("--dlss-fast", settings::Smoothing::CardFast)] {
            if opts.split_whitespace().any(|a| a == arg) {
                s.settings.smoothing = way;
            }
        }
        // --lessons: with the introduction, as at the very first time.
        let first = opts.split_whitespace().any(|arg| arg == "--lessons");
        s.lessons = lessons::Lessons::new(if first { 0 } else { lessons::ALL });
        demo::scenes::set(s, opts);
        s.settings.reflections = true;
    }
    state::apply_settings(s);
    // --hour=18 --day=60: begin at six in the evening, a day per minute.
    // --hour=6:40 is possible too.
    let clock = opts.split_whitespace().find_map(|arg| arg.strip_prefix("--hour=")).and_then(|v| {
        let (h, m) = v.split_once(':').unwrap_or((v, "0"));
        Some(h.parse::<u32>().ok()?.min(23) as f32 + m.parse::<u32>().ok()?.min(59) as f32 / 60.0)
    });
    let (hour, day) = (clock, number("--day="));
    if hour.is_some() || day.is_some() {
        clock::set_day(day.unwrap_or(s.settings.day_seconds()), hour.unwrap_or(9.0));
    }
    menu::refresh_menu_state(s);
    // --host opens the showcase to others, --join=ADDRESS visits a game.
    if opts.split_whitespace().any(|arg| arg == "--host") {
        session::open(s, net::rules::Rules { title: s.current_world_name.clone(), ..Default::default() });
    }
    // --passenger: a second Forger comes and steps on the craft.
    if opts.split_whitespace().any(|arg| arg == "--passenger") {
        demo::visitor();
    }
    // --season=3 --weather=2: a winter day with snowfall.
    let (season, kind) = (number("--season="), number("--weather="));
    if season.is_some() || kind.is_some() {
        let season = season.map_or(1.15, |n| n as f32 + 0.5);
        let kind = weather::Kind::from_u8(kind.unwrap_or(0) as u8).unwrap_or(weather::Kind::Clear);
        let falls = matches!(kind, weather::Kind::Rain | weather::Kind::Storm) as u32 as f32;
        let w = &mut s.sim.weather;
        w.set(season, kind, falls, if season > 3.0 { 0.45 + falls * 0.4 } else { 0.0 });
        w.settle();
    }
    // --stage=100: high water, --stage=0: a drought, --stage=50: as usual.
    if let Some(n) = number("--stage=") {
        s.sim.weather.stage = n as f32 / 50.0 - 1.0;
    }
    if let Some(n) = number("--snow=") {
        s.sim.weather.snow = n as f32 / 100.0;
    }
    // --shadow-map=2048: pixels to each side.
    if let Some(n) = number("--shadow-map=") {
        s.renderer.shadow_map = n as u32;
    }
    // --sight=500: blocks up to there.
    if let Some(n) = number("--sight=") {
        s.renderer.set_view_quality(0.0, Some(n as f32));
    }
    if opts.split_whitespace().any(|arg| arg == "--workshop") {
        demo::workshop(s);
    }
    if opts.split_whitespace().any(|arg| arg == "--zoo") {
        demo::zoo(s);
    }
    if let Some(address) = opts.split_whitespace().find_map(|arg| arg.strip_prefix("--join=")) {
        let password = opts.split_whitespace().find_map(|arg| arg.strip_prefix("--password=")).unwrap_or("");
        session::join(s, address, password, false);
        if opts.split_whitespace().any(|arg| arg == "--aboard") {
            s.demo = Some(demo::Demo::passenger());
        }
        if opts.split_whitespace().any(|arg| arg == "--together") {
            s.demo = Some(demo::together::scene());
        }
    }
}
