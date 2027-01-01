use super::*;

fn long_license(m: &Metadata) -> bool {
    m.license.contains('\n') || m.license.len() > 64
}

// Keep long agreements out of the narrow value column and below the actions.
pub(super) fn license(view: &ui::View, l: &Layout, m: &Metadata, mut y: i32) -> i32 {
    if !long_license(m) {
        return y;
    }
    heading(view, "License", l.x, y, l.inner);
    y += 34;
    let color = ui::theme::colors().text;
    for line in wrap(&m.license, l.inner, |s| ui::measure_text(s, 0, 13).0) {
        if line.is_empty() {
            y += 9;
        } else {
            view.add(&text(&line, l.x, y, l.inner, 13, color, false));
            y += 20;
        }
    }
    y
}

pub(super) fn stats(
    view: &ui::View,
    l: &Layout,
    pkg: &apkg::PackageInfo,
    m: &Metadata,
    y: i32,
) -> i32 {
    let tc = ui::theme::colors();
    let download = size(m.download, m.estimate);
    let disk = size(m.installed, m.estimate);
    let license = if long_license(m) {
        ""
    } else {
        m.license.as_str()
    };
    let values = [
        ("Download", download.as_str()),
        ("On disk", &disk),
        ("Category", category_name(pkg)),
        ("Compatibility", evidence(pkg)),
        ("License", license),
    ];
    let known: Vec<_> = values.into_iter().filter(|(_, v)| !v.is_empty()).collect();
    let cols = (l.inner / 110).max(2).min(known.len() as u32);
    let col = l.inner / cols;
    let height = (known.len() as u32).div_ceil(cols) * 55;
    let bg = art::rounded(
        l.inner,
        height,
        12,
        if tc.window_bg & 255 < 128 {
            0xff28282b
        } else {
            0xffededf2
        },
    );
    bg.set_position(l.x, y);
    view.add(&bg);
    for (i, (caption, value)) in known.iter().enumerate() {
        let x = l.x + (i as u32 % cols * col) as i32;
        let y = y + (i as u32 / cols * 55) as i32;
        for (s, dy, fs, c, b) in [
            (t(caption), 7, 11, tc.text_secondary, false),
            (*value, 25, 12, tc.text, true),
        ] {
            let field = text(&fit(s, col - 6, fs), x, y + dy, col, fs as u32, c, b);
            field.set_text_align(ui::TEXT_ALIGN_CENTER);
            view.add(&field);
        }
    }
    let bottom = y + (known.len() as u32).div_ceil(cols) as i32 * 55;
    bottom + 21
}

pub(super) fn info(
    state: &AppState,
    view: &ui::View,
    l: &Layout,
    pkg: &apkg::PackageInfo,
    m: &Metadata,
    mut y: i32,
) -> i32 {
    let tc = ui::theme::colors();
    let (x, w) = (l.right_x, l.right);
    heading(view, "App information", x, y, w);
    y += 34;
    let source = if let Some(app) = &pkg.android {
        libaxe::source(app.source).map_or_else(|| t("Official release"), |s| s.name)
    } else if let Some(mac) = &pkg.mac {
        mac.source
    } else if pkg.linux.is_some() {
        if m.estimate {
            "Debian"
        } else {
            "Linux"
        }
    } else if pkg.product.is_some() {
        &pkg.pkg_type
    } else if pkg.windows.is_some() {
        "Windows"
    } else {
        "anyOS"
    };
    let permissions = m
        .privacy
        .split(", ")
        .map(|name| match name {
            "android.permission.MANAGE_EXTERNAL_STORAGE" => t("Manage all files"),
            "android.permission.READ_EXTERNAL_STORAGE" => t("Read shared files"),
            "android.permission.WRITE_EXTERNAL_STORAGE" => t("Write shared files"),
            "com.android.launcher.permission.INSTALL_SHORTCUT" => t("Create shortcuts"),
            _ => name,
        })
        .collect::<Vec<_>>()
        .join(", ");
    let version = crate::layout::short_version(&m.version, pkg.linux.is_some() && m.estimate);
    let installed = pkg.managed(&state.installed)
        .map(|entry| entry.version.as_str())
        .or_else(|| state.inventory.installed_version(pkg))
        .map(|v| if v.eq_ignore_ascii_case("unknown") { "" } else { v });
    let update = apkg::get_status(pkg, &state.installed) == PkgStatus::Updatable;
    let [current, available] = crate::layout::version_rows(installed, version, update);
    for (key, value) in [
        ("Publisher", m.publisher.as_str()),
        (
            "Website",
            m.website
                .trim_start_matches("https://")
                .trim_start_matches("www.")
                .split('/')
                .next()
                .unwrap_or(""),
        ),
        current,
        available,
        ("Source", source),
        (
            "License",
            if long_license(m) {
                ""
            } else {
                m.license.as_str()
            },
        ),
        ("Permissions", &permissions),
    ] {
        if value.is_empty() {
            continue;
        }
        let show_full = key == "Version" && version != m.version;
        let key = t(key);
        let kw = (ui::measure_text(key, 0, 13).0 + 13).min(w / 2);
        view.add(&text(
            &fit(key, kw, 13),
            x,
            y + 5,
            kw,
            13,
            tc.text_secondary,
            false,
        ));
        for line in wrap(value, w - kw, |s| ui::measure_text(s, 0, 13).0) {
            // Left-aligned labels use the same text baseline for both columns.
            let line_width = (ui::measure_text(&line, 0, 13).0 + 2).min(w - kw);
            let label = text(
                &line,
                x + (w - line_width) as i32,
                y + 5,
                line_width,
                13,
                tc.text,
                false,
            );
            if show_full {
                label.set_tooltip(&m.version);
            }
            view.add(&label);
            y += 20;
        }
        y += 13;
    }
    y + 21
}

fn preview() {
    let s = crate::app();
    let Some(bytes) = s.edition_page.gallery.image() else {
        return;
    };
    let (_, _, w, h) = ui::work_area();
    let (w, h) = (
        w.saturating_sub(42).min(1400),
        h.saturating_sub(55).min(900),
    );
    let win = ui::Window::new(s.edition_page.gallery.source(), -1, -1, w, h);
    win.set_modal(&s.win);
    let image = ui::ImageView::from_bytes(bytes, w, h);
    image.set_scale_mode(ui::SCALE_FIT);
    win.add(&image);
    win.on_close(|_| crate::app().edition_page.preview = None);
    s.edition_page.preview = Some(win);
}

// A page render starts a new strip. Between renders the gallery only
// appends photos. Keep pressed hit targets alive until button release.
#[derive(Default)]
pub(super) struct Photos {
    shown: usize,
    larger: Option<ui::Label>,
    counter: Option<ui::Label>,
}

impl Photos {
    pub(super) fn append(&mut self, g: &Gallery, view: &ui::View, l: &Layout) -> i32 {
        let Some(bytes) = g.image() else { return 0 };
        let tc = ui::theme::colors();
        let (x, w) = (l.x, l.left);
        let mut y = 0;
        if self.shown == 0 {
            let bg = art::rounded(w, l.image_h, 12, tc.control_hover);
            bg.set_position(x, y);
            view.add(&bg);
            let image = ui::ImageView::from_bytes(bytes, w - 8, l.image_h - 8);
            image.set_scale_mode(ui::SCALE_FIT);
            image.set_position(x + 4, y + 4);
            view.add(&image);
            let hit = text("", x, y, w, 12, 0, false);
            hit.set_size(w, l.image_h);
            hit.on_click(|_| preview());
            view.add(&hit);

            y += l.image_h as i32 + 5;
            let source = match g.source() {
                "screenshots.debian.net" => t("Debian · Version may differ"),
                "raw.githubusercontent.com" => "anyOS",
                s => s,
            };
            let label = text(
                &fit(source, w - 95, 12),
                x,
                y,
                w - 95,
                12,
                tc.text_secondary,
                false,
            );
            view.add(&label);
        } else {
            y = l.image_h as i32 + 5;
        }
        if g.count() == 1 {
            if self.larger.is_none() {
                let larger = text(t("View larger"), x + w as i32 - 92, y, 92, 12, link(), true);
                larger.set_text_align(ui::TEXT_ALIGN_RIGHT);
                larger.on_click(|_| preview());
                view.add(&larger);
                self.larger = Some(larger);
            }
            self.shown = 1;
            return y + 34;
        }
        if let Some(larger) = self.larger.take() {
            larger.set_visible(false);
        }
        if self.counter.is_none() {
            let at = x + w as i32 - 92;
            let label = text("", at + 28, y, 36, 12, tc.text, false);
            label.set_text_align(ui::TEXT_ALIGN_CENTER);
            view.add(&label);
            self.counter = Some(label);
            for (off, s, forward) in [(0, "chevron-left", false), (66, "chevron-right", true)] {
                let icon = glyph(s, 22, link());
                icon.set_position(at + off, y);
                let hit = text("", at + off, y, 25, 14, 0, false);
                hit.on_click(move |_| {
                    let s = crate::app();
                    s.edition_page.gallery.next(forward);
                    s.render();
                });
                view.add(&icon);
                view.add(&hit);
            }
        }
        if let Some(label) = &self.counter {
            label.set_text(&format!("{}/{}", g.index() + 1, g.count()));
        }
        y += 34;
        let n = g.slots() as u32;
        let width = ((w - 8 * (n - 1)) / n).min(112);
        let height = width * 618 / 1000;
        let start = if self.shown < 2 { 0 } else { self.shown };
        for i in start as u32..g.count() as u32 {
            let tx = x + (i * (width + 8)) as i32;
            let frame = art::rounded(
                width,
                height,
                6,
                if g.index() == i as usize {
                    link()
                } else {
                    tc.control_hover
                },
            );
            frame.set_position(tx, y);
            view.add(&frame);
            let image = ui::ImageView::new(width - 6, height - 6);
            let (pixels, pw, ph) = g.thumbnail(i as usize);
            image.set_pixels(pixels, pw, ph);
            image.set_scale_mode(ui::SCALE_FIT);
            image.set_position(tx + 3, y + 3);
            view.add(&image);
            let hit = text("", tx, y, width, 12, 0, false);
            hit.set_size(width, height);
            hit.on_click(move |_| {
                let s = crate::app();
                s.edition_page.gallery.choose(i as usize);
                s.render();
            });
            view.add(&hit);
        }
        self.shown = g.count();
        y + height as i32 + 13
    }
}
