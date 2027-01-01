//! Settings page: Display.
//!
//! What people change often comes first: the design as pictures, the displays
//! and the wallpaper. Everything else is folded away under "Advanced".

use crate::keep_focus::{self, Choice};
use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use anyos_std::fs;
use anyos_std::i18n;
use anyos_std::ipc;
use anyos_std::process;
use anyos_std::ui::window;
use core::sync::atomic::AtomicBool;
use libanyui_client as ui;
use ui::Widget;

use crate::layout;

mod driver_notice;
pub(crate) mod graphics_card;

// ── Constants ───────────────────────────────────────────────────────────────

const WALLPAPER_DIR: &str = "/media/wallpapers";
const THUMB_W: u32 = 120;
const THUMB_H: u32 = 80;
const MAX_WALLPAPERS: usize = 24;

const STYLE_DIR: &str = "/System/compositor/themes/style";
const CURRENT_STYLE_PATH: &str = "/System/compositor/themes/current_style";

// ── Accent style entry ──────────────────────────────────────────────────────

struct AccentStyle {
    name: String,
    dark_accent: u32,
    dark_hover: u32,
    light_accent: u32,
    light_hover: u32,
}

/// Active wallpaper loading timer — kill this before destroying the page.
pub(crate) static mut WP_TIMER: u32 = 0;
pub(crate) static mut GLASSY_TIMER: u32 = 0;
static ADVANCED: AtomicBool = AtomicBool::new(false);

// ── Build ───────────────────────────────────────────────────────────────────

/// Build the Display settings panel. Returns the panel View ID.
pub fn build(parent: &ui::ScrollView) -> u32 {
    keep_focus::forget();
    let panel = ui::View::new();
    panel.set_dock(ui::DOCK_TOP);
    panel.set_auto_size(true);
    panel.set_color(layout::bg());

    // ── Page header ─────────────────────────────────────────────────────
    layout::build_page_header(
        &panel,
        i18n::t("Display"),
        "",
    );

    driver_notice::build(&panel);
    build_look_card(&panel);
    crate::page_display_multimon::build(&panel);

    // ── Wallpaper card (async loading) ──────────────────────────────────
    let wp_card = layout::build_auto_card(&panel);

    // Section title inside card
    let hdr_row = ui::View::new();
    hdr_row.set_dock(ui::DOCK_TOP);
    hdr_row.set_size(552, 36);
    hdr_row.set_margin(24, 8, 24, 0);
    let hdr_lbl = ui::Label::new(i18n::t("Wallpaper"));
    hdr_lbl.set_position(0, 8);
    hdr_lbl.set_size(200, 20);
    hdr_lbl.set_text_color(layout::text());
    hdr_lbl.set_font_size(14);
    hdr_row.add(&hdr_lbl);
    wp_card.add(&hdr_row);

    // Scan directory for wallpaper file names (fast — no image decode)
    let names = scan_wallpaper_names();

    if names.is_empty() {
        let empty = ui::Label::new(i18n::t("No wallpapers found in /media/wallpapers/"));
        empty.set_dock(ui::DOCK_TOP);
        empty.set_size(552, 30);
        empty.set_font_size(12);
        empty.set_text_color(layout::text_dim());
        empty.set_margin(24, 4, 24, 8);
        wp_card.add(&empty);
    } else {
        // Progress bar — shown while thumbnails load
        let progress_row = ui::View::new();
        progress_row.set_dock(ui::DOCK_TOP);
        progress_row.set_size(552, 28);
        progress_row.set_margin(24, 4, 24, 4);

        let progress_label = ui::Label::new(i18n::t("Loading wallpapers..."));
        progress_label.set_position(0, 4);
        progress_label.set_size(160, 18);
        progress_label.set_font_size(11);
        progress_label.set_text_color(layout::text_dim());
        progress_row.add(&progress_label);

        let progress = ui::ProgressBar::new(0);
        progress.set_position(168, 6);
        progress.set_size(340, 12);
        progress_row.add(&progress);

        wp_card.add(&progress_row);

        // Flow panel for thumbnails — grows as wallpapers load
        let flow = ui::FlowPanel::new();
        flow.set_dock(ui::DOCK_TOP);
        let cols = 4usize;
        let rows = (names.len() + cols - 1) / cols;
        let flow_h = (rows as u32) * (THUMB_H + 36) + 16;
        flow.set_size(552, flow_h);
        flow.set_margin(16, 4, 16, 8);
        wp_card.add(&flow);

        // Capture for the timer closure
        let progress_row_id = progress_row.id();
        let progress_id = progress.id();
        let total = names.len();

        // Mmap shared decode buffers once (reused across all ticks)
        const MAX_PIX: usize = 1920 * 1200;
        const FILE_BUF_SIZE: usize = 4 * 1024 * 1024;
        const SCRATCH_SIZE: usize = 32768 + (1920 * 4 + 1) * 1200 + FILE_BUF_SIZE;

        let file_ptr = process::mmap(FILE_BUF_SIZE);
        let pixel_ptr = process::mmap(MAX_PIX * 4);
        let scratch_ptr = process::mmap(SCRATCH_SIZE);
        let can_decode = !file_ptr.is_null() && !pixel_ptr.is_null() && !scratch_ptr.is_null();

        let mut index = 0usize;

        let timer_id = ui::set_timer(16, move || {
            if index >= total {
                // All done — hide progress, free buffers, kill timer
                ui::Control::from_id(progress_row_id).set_visible(false);

                if !scratch_ptr.is_null() {
                    process::munmap(scratch_ptr, SCRATCH_SIZE);
                }
                if !pixel_ptr.is_null() {
                    process::munmap(pixel_ptr, MAX_PIX * 4);
                }
                if !file_ptr.is_null() {
                    process::munmap(file_ptr, FILE_BUF_SIZE);
                }

                let tid = unsafe { WP_TIMER };
                if tid != 0 {
                    ui::kill_timer(tid);
                    unsafe {
                        WP_TIMER = 0;
                    }
                }
                return;
            }

            let name = &names[index];
            let path = format!("{}/{}", WALLPAPER_DIR, name);
            let display = wallpaper_title(name);

            // Load and decode one thumbnail
            let thumbnail = if can_decode {
                load_thumbnail(
                    &path,
                    file_ptr,
                    pixel_ptr,
                    scratch_ptr,
                    FILE_BUF_SIZE,
                    MAX_PIX,
                    SCRATCH_SIZE,
                )
            } else {
                Vec::new()
            };

            // Create cell and add to flow
            let tc = ui::theme::colors();

            let cell = ui::View::new();
            cell.set_size(THUMB_W + 8, THUMB_H + 28);
            cell.set_margin(4, 4, 4, 4);

            let canvas = ui::Canvas::new(THUMB_W, THUMB_H);
            canvas.set_position(4, 4);
            canvas.set_size(THUMB_W, THUMB_H);
            let (width, height) = thumb_pixels();
            canvas.set_pixel_size(width, height);

            if !thumbnail.is_empty() {
                canvas.copy_pixels_from(&thumbnail);
            } else {
                canvas.clear(tc.placeholder_bg);
            }

            let click_path = path.clone();
            canvas.on_click(move |_| {
                set_wallpaper_ipc(&click_path);
            });
            cell.add(&canvas);

            let name_label = ui::Label::new(display);
            name_label.set_position(4, THUMB_H as i32 + 6);
            name_label.set_size(THUMB_W, 18);
            name_label.set_font_size(10);
            name_label.set_text_color(ui::theme::colors().text_secondary);
            cell.add(&name_label);

            flow.add(&cell);

            index += 1;

            // Update progress bar
            let pct = (index * 100) / total;
            ui::Control::from_id(progress_id).set_state(pct as u32);
        });

        unsafe {
            WP_TIMER = timer_id;
        }
    }

    let advanced = layout::build_fold(&panel, i18n::t("Advanced"), &ADVANCED);
    crate::page_display_multimon::build_orientation(&advanced);
    build_effects_card(&advanced);

    layout::section_title(&advanced, i18n::t("Graphics"));
    let info = layout::build_auto_card(&advanced);
    layout::build_info_row(&info, i18n::t("GPU Driver"), &window::gpu_name(), true);
    for (label, available) in [
        ("2D Acceleration", window::gpu_has_accel()),
        ("3D Acceleration", window::gpu_has_3d()),
    ] {
        layout::build_separator(&info);
        let value = if available {
            i18n::t("Available")
        } else {
            i18n::t("Not available")
        };
        layout::build_info_row(&info, i18n::t(label), value, false);
    }
    for card in libdevices::at_work::all() {
        let mut name = card.name;
        if !card.version.is_empty() {
            name = format!("{}   ·   {}", name, card.version);
        }
        layout::build_separator(&info);
        layout::build_info_row(&info, i18n::t("Manufacturer driver"), &name, false);
        layout::build_separator(&info);
        let done = if card.done == 0 { i18n::t("None yet").into() } else { format!("{}", card.done) };
        layout::build_info_row(&info, i18n::t("Finished 3D work"), &done, false);
    }
    graphics_card::build(&info);

    parent.add(&panel);
    panel.id()
}

// ── Theme Appearance card ────────────────────────────────────────────────────

fn glassy_modes(available: bool) -> String {
    let auto = i18n::t("Automatic");
    let off = i18n::t("Off");
    if available {
        format!("{}|{}|{}", auto, off, i18n::t("On"))
    } else {
        format!("{} ({})|{}", auto, off, off)
    }
}

fn glassy_selection(available: bool) -> u32 {
    let mode = libconf_schema::profile("settings")
        .read_i64("glassy_mode").unwrap_or(0).clamp(0, 2) as u32;
    if !available && mode == 2 { 1 } else { mode }
}

/// The design as two pictures, and the accent colour below them.
fn build_look_card(panel: &ui::View) {
    const WIDE: u32 = 176;
    let card = layout::build_auto_card(panel);
    // In a narrow window the second picture continues below the first.
    let row = ui::FlowPanel::new();
    row.set_dock(ui::DOCK_TOP);
    row.set_margin(20, 5, 20, 4);
    let size = (WIDE + 28, crate::look::height(WIDE) + 64);
    row.set_size(552, size.1);
    for light in [true, false] {
        let place = ui::View::new();
        place.set_size(size.0, size.1);
        crate::look::picture(&place, (6, 14), WIDE, layout::card_bg(), light, |light| ui::set_theme(light));
        row.add(&place);
    }
    card.add(&row);
    build_accent_row(&card);
}

/// Movement, glass and the edges of letters.
fn build_effects_card(panel: &ui::View) {
    let card = layout::build_auto_card(panel);
    let motion_row = layout::build_setting_row(&card, i18n::t("Animations"), true);
    let motion = ui::DropDown::new(&format!("{}|{}|{}", i18n::t("Automatic"), i18n::t("Off"), i18n::t("On")));
    motion.set_dock(ui::DOCK_FILL);
    motion.set_margin(196, 8, 0, 8);
    motion.set_size(280, 28);
    let motion_mode = || libconf_schema::profile("settings")
        .read_i64("motion_mode").unwrap_or(0).clamp(0, 2) as u32;
    motion.set_selected_index(motion_mode());
    motion.on_selection_changed(move |e| {
        if e.index <= 2 && libconf_schema::profile("settings").write_i64("motion_mode", e.index as i64).is_ok() {
            ipc::evt_chan_emit(ui::get_compositor_channel(), &[0x103E, 0, 0, 0, 0]);
        } else {
            motion.set_selected_index(motion_mode());
            ui::show_notification(i18n::t("Settings"), i18n::t("Could not save your preference."), None, 3500);
        }
    });
    motion_row.add(&motion);

    layout::build_separator(&card);
    let row = layout::build_setting_row(&card, i18n::t("Glassy"), false);
    let mut available = ui::theme::glassy_available();
    let glass = ui::DropDown::new(&glassy_modes(available));
    glass.set_dock(ui::DOCK_FILL);
    glass.set_margin(196, 8, 0, 8);
    glass.set_size(280, 28);
    let profile = libconf_schema::profile("settings");
    glass.set_selected_index(glassy_selection(available));
    row.add(&glass);

    layout::build_separator(&card);
    let blur_row = layout::build_setting_row(&card, i18n::t("Blur"), false);
    blur_row.set_size(552, 60);
    let blur = profile.read_i64("glassy_blur").unwrap_or(25).clamp(10, 60) as u32;
    let slider = ui::Slider::new((blur - 10) * 2);
    slider.set_dock(ui::DOCK_FILL);
    slider.set_margin(196, 6, 0, 0);
    slider.set_size(316, 24);
    slider.set_enabled(available && glass.selected_index() != 1);
    glass.on_selection_changed(move |e| {
        let ready = ui::theme::glassy_available();
        if e.index > 2 || (e.index == 2 && !ready) {
            glass.set_selected_index(glassy_selection(ready));
            slider.set_enabled(false);
            return;
        }
        let profile = libconf_schema::profile("settings");
        if profile.write_i64("glassy_mode", e.index as i64).is_ok() {
            ipc::evt_chan_emit(ui::get_compositor_channel(), &[0x103A, e.index, u32::MAX, 0, 0]);
        } else {
            glass.set_selected_index(glassy_selection(ready));
            ui::show_notification(i18n::t("Settings"), i18n::t("Could not save your preference."), None, 3500);
        }
        slider.set_enabled(ready && glass.selected_index() != 1);
    });
    let timer = ui::set_timer(250, move || {
        // A display was plugged in or out: this page is gone afterwards.
        if crate::page_display_multimon::follow() {
            return;
        }
        let ready = ui::theme::glassy_available();
        if ready != available {
            available = ready;
            glass.set_items(&glassy_modes(ready));
            glass.set_selected_index(glassy_selection(ready));
            slider.set_enabled(ready && glass.selected_index() != 1);
        }
    });
    unsafe {
        if GLASSY_TIMER != 0 { ui::kill_timer(GLASSY_TIMER); }
        GLASSY_TIMER = timer;
    }
    let mut previous = blur;
    slider.on_value_changed(move |e| {
        if !ui::theme::glassy_available() || glass.selected_index() == 1 { return; }
        // The last pixel inside the track usually reports 99.
        let amount = match e.value {
            0..=1 => 10,
            99.. => 60,
            value => 10 + value.div_ceil(2),
        };
        if amount == previous { return; }
        let profile = libconf_schema::profile("settings");
        if profile.write_i64("glassy_blur", amount as i64).is_ok() {
            previous = amount;
            ipc::evt_chan_emit(ui::get_compositor_channel(), &[0x103A, u32::MAX, amount, 0, 0]);
        } else {
            slider.set_state((previous - 10) * 2);
            ui::show_notification(i18n::t("Settings"), i18n::t("Could not save your preference."), None, 3500);
        }
    });
    // The ends of the scale, below the slider at every width of the window
    let ends = ui::View::new();
    ends.set_dock(ui::DOCK_BOTTOM);
    ends.set_margin(196, 0, 0, 8);
    ends.set_size(316, 20);
    for (key, dock, align) in [
        ("Minimal", ui::DOCK_LEFT, ui::TEXT_ALIGN_LEFT),
        ("Much", ui::DOCK_RIGHT, ui::TEXT_ALIGN_RIGHT),
    ] {
        let label = ui::Label::new(i18n::t(key));
        label.set_dock(dock);
        label.set_size(150, 20);
        label.set_font_size(12);
        label.set_text_color(layout::text_dim());
        label.set_text_align(align);
        label.set_padding(0, 2, 0, 0);
        ends.add(&label);
    }
    blur_row.add(&ends);
    blur_row.add(&slider);

    layout::build_separator(&card);
    build_font_smoothing_row(&card);
}

fn build_accent_row(card: &ui::Card) {
    let styles = scan_accent_styles();
    if styles.is_empty() {
        return;
    }
    layout::build_separator(card);

    let style_row = layout::build_setting_row(card, i18n::t("Accent"), false);

    // Read current style preference to highlight the active swatch
    let current_style = read_current_style_name();

    let flow = ui::FlowPanel::new();
    // In a narrow window the colours continue on a second line.
    style_row.set_auto_size(true);
    flow.set_dock(ui::DOCK_TOP);
    flow.set_margin(192, 4, 0, 4);
    flow.set_size(344, 36);

    let is_light = ui::theme::is_light();

    for style in &styles {
        let swatch_color = if is_light {
            style.light_accent
        } else {
            style.dark_accent
        };

        // A ring in the text colour marks the current one.
        let disc = |size: u32, inset: i32, color: u32| {
            let view = ui::View::new();
            view.set_size(size, size);
            view.set_position(inset, inset);
            view.set_style(ui::STYLE_RADIUS, size / 2);
            view.set_color(color);
            view
        };
        let swatch = disc(36, 0, 0);
        if style.name == current_style {
            swatch.add(&disc(28, 4, layout::text()));
            swatch.add(&disc(24, 6, ui::theme::colors().card_bg));
        }
        swatch.add(&disc(20, 8, swatch_color));
        // A button, so the keyboard reaches it. Its frame is outside of the ring.
        let hit = ui::IconButton::new("");
        hit.set_flat_style(true);
        hit.set_size(36, 36);
        swatch.add(&hit);
        keep_focus::add(Choice::Accent, hit.id(), style.name == current_style);

        // Capture values for closure
        let da = style.dark_accent;
        let dh = style.dark_hover;
        let la = style.light_accent;
        let lh = style.light_hover;
        let name = style.name.clone();

        hit.on_click(move |_| {
            if libconf_schema::profile("settings")
                .write_string("accent", &name)
                .is_err()
            {
                ui::show_notification(
                    i18n::t("Settings"),
                    i18n::t("Could not save your preference."),
                    None,
                    3500,
                );
                return;
            }
            ui::theme::apply_accent_style(da, dh, la, lh);
            crate::invalidate_all_pages();
        });

        flow.add(&swatch);
    }

    style_row.add(&flow);

    // Bottom padding
    let pad = ui::View::new();
    pad.set_dock(ui::DOCK_TOP);
    pad.set_size(552, 8);
    card.add(&pad);
}

// ── Font smoothing ───────────────────────────────────────────────────────────

fn build_font_smoothing_row(card: &ui::Card) {
    let row = layout::build_setting_row(card, i18n::t("Font Smoothing"), false);

    let smoothing_items = format!(
        "{}|{}|{}",
        i18n::t("None"),
        i18n::t("Greyscale"),
        i18n::t("Subpixel (LCD)")
    );
    let dd = ui::DropDown::new(&smoothing_items);
    dd.set_dock(ui::DOCK_FILL);
    dd.set_margin(196, 8, 0, 8);
    dd.set_size(280, 28);
    dd.set_selected_index(ui::theme::get_font_smoothing());

    dd.on_selection_changed(move |e| {
        ui::theme::set_font_smoothing(e.index);
        crate::invalidate_all_pages();
    });
    row.add(&dd);
}

// ── Accent style scanning ────────────────────────────────────────────────────

/// Scan the style directory and parse all `.conf` files.
fn scan_accent_styles() -> Vec<AccentStyle> {
    let mut styles = Vec::new();

    let mut dir_buf = [0u8; 64 * 16];
    let count = fs::readdir(STYLE_DIR, &mut dir_buf);
    if count == u32::MAX || count == 0 {
        return styles;
    }

    let mut names: Vec<String> = Vec::new();
    for i in 0..count as usize {
        let raw = &dir_buf[i * 64..(i + 1) * 64];
        let entry_type = raw[0];
        let name_len = raw[1] as usize;
        if entry_type != 0 || name_len == 0 {
            continue;
        }
        let nlen = name_len.min(56);
        let name = match core::str::from_utf8(&raw[8..8 + nlen]) {
            Ok(s) => s,
            Err(_) => continue,
        };
        if name.ends_with(".conf") {
            names.push(String::from(name));
        }
    }

    names.sort_unstable();

    for filename in &names {
        let path = format!("{}/{}", STYLE_DIR, filename);
        let style_name = filename.strip_suffix(".conf").unwrap_or(filename);

        let mut buf = [0u8; 512];
        let fd = fs::open(&path, 0);
        if fd == u32::MAX {
            continue;
        }
        let n = fs::read(fd, &mut buf) as usize;
        fs::close(fd);
        if n == 0 {
            continue;
        }

        if let Some((da, dh, la, lh)) = parse_style_conf(&buf[..n]) {
            styles.push(AccentStyle {
                name: String::from(style_name),
                dark_accent: da,
                dark_hover: dh,
                light_accent: la,
                light_hover: lh,
            });
        }
    }

    styles
}

/// Parse an accent style `.conf` file, extracting the 4 accent color values.
fn parse_style_conf(data: &[u8]) -> Option<(u32, u32, u32, u32)> {
    let text = core::str::from_utf8(data).ok()?;
    let mut da = None;
    let mut dh = None;
    let mut la = None;
    let mut lh = None;

    for line in text.split('\n') {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let eq = line.find('=')?;
        let key = line[..eq].trim();
        let val_str = line[eq + 1..].trim();
        let val = parse_hex_color(val_str)?;

        match key {
            "ACCENT_DARK" => da = Some(val),
            "ACCENT_HOVER_DARK" => dh = Some(val),
            "ACCENT_LIGHT" => la = Some(val),
            "ACCENT_HOVER_LIGHT" => lh = Some(val),
            _ => {}
        }
    }

    Some((da?, dh?, la?, lh?))
}

/// Parse a `0xAARRGGBB` hex string.
fn parse_hex_color(s: &str) -> Option<u32> {
    let hex = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X"))?;
    if hex.len() != 8 {
        return None;
    }
    let mut val: u32 = 0;
    for &b in hex.as_bytes() {
        let digit = match b {
            b'0'..=b'9' => b - b'0',
            b'a'..=b'f' => b - b'a' + 10,
            b'A'..=b'F' => b - b'A' + 10,
            _ => return None,
        };
        val = (val << 4) | digit as u32;
    }
    Some(val)
}

// ── Style preference persistence ─────────────────────────────────────────────

/// Prefer ConfD, retaining the old file only as a migration source.
fn read_current_style_name() -> String {
    libconf_schema::profile("settings")
        .read_string("accent")
        .or_else(|| {
            fs::read_to_string(CURRENT_STYLE_PATH)
                .ok()
                .map(|s| String::from(s.trim()))
        })
        .unwrap_or_else(|| String::from("blue"))
}

// ── Wallpaper scanning ──────────────────────────────────────────────────────

/// Our own pictures have a name in the language of the user.
fn wallpaper_title(file: &str) -> &str {
    match file.rfind('.').map_or(file, |dot| &file[..dot]) {
        "bridge" => i18n::t("Bridge"),
        "default" => i18n::t("Balloons"),
        "mountains" => i18n::t("Mountains"),
        "night" => i18n::t("Night"),
        "setup" => i18n::t("Twilight"),
        "village" => i18n::t("Village"),
        "waves" => i18n::t("Waves"),
        other => other,
    }
}

/// Fast directory scan — returns sorted file names only, no image decode.
fn scan_wallpaper_names() -> Vec<String> {
    let mut names = Vec::new();

    let mut dir_buf = [0u8; 64 * 32];
    let count = fs::readdir(WALLPAPER_DIR, &mut dir_buf);
    if count == u32::MAX || count == 0 {
        return names;
    }

    for i in 0..count as usize {
        if names.len() >= MAX_WALLPAPERS {
            break;
        }
        let raw = &dir_buf[i * 64..(i + 1) * 64];
        let entry_type = raw[0];
        let name_len = raw[1] as usize;
        if entry_type != 0 || name_len == 0 {
            continue;
        }
        let nlen = name_len.min(56);
        let name = match core::str::from_utf8(&raw[8..8 + nlen]) {
            Ok(s) => s,
            Err(_) => continue,
        };
        if is_image(name) {
            names.push(String::from(name));
        }
    }

    names.sort_unstable();
    names
}

/// A preview in pixels of the screen.
fn thumb_pixels() -> (u32, u32) {
    let scale = ui::theme::get_scale_factor();
    (ui::dpi::scale_size(THUMB_W, scale), ui::dpi::scale_size(THUMB_H, scale))
}

fn load_thumbnail(
    path: &str,
    file_ptr: *mut u8,
    pixel_ptr: *mut u8,
    scratch_ptr: *mut u8,
    file_buf_size: usize,
    max_pix: usize,
    scratch_size: usize,
) -> Vec<u32> {
    let fd = fs::open(path, 0);
    if fd == u32::MAX {
        return Vec::new();
    }

    let mut stat_buf = [0u32; 7];
    if fs::stat(path, &mut stat_buf) != 0 {
        fs::close(fd);
        return Vec::new();
    }
    let file_size = stat_buf[1] as usize;
    if file_size == 0 || file_size > file_buf_size {
        fs::close(fd);
        return Vec::new();
    }

    let file_buf = unsafe { core::slice::from_raw_parts_mut(file_ptr, file_buf_size) };
    let bytes_read = fs::read(fd, &mut file_buf[..file_size]) as usize;
    fs::close(fd);
    if bytes_read == 0 {
        return Vec::new();
    }

    let info = match libimage_client::probe(&file_buf[..bytes_read]) {
        Some(i) => i,
        None => return Vec::new(),
    };

    let pixel_count = (info.width * info.height) as usize;
    if pixel_count > max_pix {
        return Vec::new();
    }

    let scratch_needed = info.scratch_needed as usize;
    if scratch_needed > scratch_size {
        return Vec::new();
    }

    let pixel_buf = unsafe { core::slice::from_raw_parts_mut(pixel_ptr as *mut u32, max_pix) };
    let scratch_buf = unsafe { core::slice::from_raw_parts_mut(scratch_ptr, scratch_size) };

    for p in pixel_buf[..pixel_count].iter_mut() {
        *p = 0;
    }

    if libimage_client::decode(
        &file_buf[..bytes_read],
        &mut pixel_buf[..pixel_count],
        &mut scratch_buf[..scratch_needed],
    )
    .is_err()
    {
        return Vec::new();
    }

    let (width, height) = thumb_pixels();
    let thumb_count = (width * height) as usize;
    let mut thumb = vec![0u32; thumb_count];
    if libimage_client::scale_image(
        &pixel_buf[..pixel_count],
        info.width,
        info.height,
        &mut thumb,
        width,
        height,
        libimage_client::MODE_COVER,
    ) {
        thumb
    } else {
        Vec::new()
    }
}

// ── Wallpaper IPC ───────────────────────────────────────────────────────────

fn set_wallpaper_ipc(path: &str) {
    let path_len = path.len() as u32;
    if path_len == 0 || path_len > 255 {
        return;
    }

    let shm_id = ipc::shm_create(path_len + 1);
    if shm_id == 0 {
        return;
    }
    let shm_addr = ipc::shm_map(shm_id);
    if shm_addr == 0 {
        ipc::shm_destroy(shm_id);
        return;
    }

    unsafe {
        let dst = shm_addr as *mut u8;
        core::ptr::copy_nonoverlapping(path.as_ptr(), dst, path_len as usize);
        *dst.add(path_len as usize) = 0;
    }

    const CMD_SET_WALLPAPER: u32 = 0x100F;
    let cmd: [u32; 5] = [CMD_SET_WALLPAPER, shm_id, 0, 0, 0];
    ipc::evt_chan_emit(ui::get_compositor_channel(), &cmd);

    process::sleep(32);
    ipc::shm_unmap(shm_id);
    ipc::shm_destroy(shm_id);
}

// ── Helpers ─────────────────────────────────────────────────────────────────

fn is_image(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.ends_with(".png")
        || lower.ends_with(".jpg")
        || lower.ends_with(".jpeg")
        || lower.ends_with(".bmp")
}
