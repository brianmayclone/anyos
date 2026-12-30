//! Select a supported edition without starting its installer.
use super::*;
pub(super) fn cards(
    state: &AppState,
    view: &ui::View,
    l: &Layout,
    index: usize,
    mut y: i32,
    ready: bool,
) -> i32 {
    let options: Vec<_> = state
        .variants(index)
        .into_iter()
        .filter(|&i| {
            let p = &state.packages[i];
            p.level() != Some(0) && p.mac.as_ref().is_none_or(|mac| mac.offered.is_some())
        })
        .collect();
    if options.len() < 2 {
        return y;
    }
    let tc = ui::theme::colors();
    let (x, w) = (l.right_x, l.right);
    heading(view, "Choose a version", x, y, w);
    y += 34;
    let multiple_windows = options
        .iter()
        .filter(|&&i| state.packages[i].product.is_some())
        .count()
        > 1;
    for (pos, i) in options.into_iter().enumerate() {
        let pkg = &state.packages[i];
        let selected = i == index;
        let (p, id) = pkg.source_id();
        let name = match p {
            Platform::Native => "anyOS",
            Platform::Linux => "Linux",
            Platform::Mac => "macOS",
            Platform::Android => "Android",
            Platform::Windows => "Windows",
        };
        let title = match id {
            _ if p == Platform::Windows && multiple_windows => pkg.pkg_type.clone(),
            "kid3" => format!("{} · KDE", name),
            "kid3-qt" | "transmission-qt" => format!("{} · Qt", name),
            "transmission-gtk" => format!("{} · GTK", name),
            "firefox-esr" => {
                format!("{} · {}", name, pkg.title())
            }
            _ => String::from(name),
        };
        let m = edition(pkg, ready);
        let download = size(m.download, m.estimate);
        let status = match apkg::get_status(pkg, &state.installed) {
            PkgStatus::Updatable => t("Update available"),
            PkgStatus::Installed => t("Installed"),
            _ => "",
        };
        let recommended = crate::grouping::recommend(pos, pkg.level());
        let hint = if recommended {
            t("Recommended")
        } else {
            evidence(pkg)
        };
        let bw = ui::measure_text(hint, 1, 11).0 + 16;
        let available = w - 91;
        let next = if recommended { bw + 8 } else { 0 };
        let mut desc = if recommended {
            download.clone()
        } else if download.is_empty() {
            String::from(hint)
        } else {
            format!("{hint} · {download}")
        };
        let below = !download.is_empty() && ui::measure_text(&desc, 0, 12).0 + next > available;
        if below {
            desc = download;
        }
        let extra = (u32::from(!status.is_empty()) + u32::from(below)) * 20;
        let height = 76 + extra;
        let bg = if selected {
            if tc.window_bg & 255 < 128 {
                0xff1a334c
            } else {
                0xffe6f2ff
            }
        } else {
            tc.window_bg
        };
        for (d, c) in [
            (0, if selected { link() } else { tc.control_hover }),
            (1, bg),
        ] {
            let fill = art::rounded(w - 2 * d, height - 2 * d, 11 - d, c);
            fill.set_position(x + d as i32, y + d as i32);
            view.add(&fill);
        }
        // A clickable View groups the available alternatives for Tab and arrow keys.
        let row = ui::View::new();
        row.set_position(x, y);
        row.set_size(w, height);
        row.set_color(0);
        let middle = y + (height / 2) as i32;
        let icon = symbols::platform(p, tc.text);
        icon.set_position(13, middle - y - 12);
        row.add(&icon);
        if selected {
            let cx = x + w as i32 - 33;
            let circle = art::rounded(20, 20, 10, 0xff0873e0);
            circle.set_position(cx, middle - 10);
            view.add(&circle);
            let check = glyph("check", 16, 0xffffffff);
            check.set_position(cx + 2, middle - 8);
            view.add(&check);
        }
        let tx = x + 49;
        row.add(&text(
            &fit(&title, available, 14),
            49,
            13,
            available,
            14,
            tc.text,
            true,
        ));
        let base = y + 40;
        if recommended {
            let badge = art::rounded(bw, 20, 10, 0xff157143);
            badge.set_position(tx, base);
            view.add(&badge);
            let label = text(hint, tx, base, bw, 11, 0xffffffff, true);
            label.set_size(bw, 20);
            label.set_text_align(ui::TEXT_ALIGN_CENTER);
            view.add(&label);
        } else if below {
            view.add(&text(hint, tx, base, available, 12, tc.text_secondary, false));
        }
        // The badge fills the full line height. Leave space before the next row.
        let next_row = base + if recommended { 24 } else { 20 };
        if !desc.is_empty() {
            let dx = if below { 0 } else { next };
            view.add(&text(
                &fit(&desc, available - dx, 12),
                tx + dx as i32,
                if below { next_row } else { base },
                available - dx,
                12,
                tc.text_secondary,
                false,
            ));
        }
        if !status.is_empty() {
            view.add(&text(
                status,
                tx,
                next_row + if below { 20 } else { 0 },
                available,
                12,
                tc.text,
                true,
            ));
        }
        if !selected {
            row.on_click(move |_| {
                let s = crate::app();
                if s.detail == Some(index) {
                    s.detail = Some(i);
                    s.render();
                }
            });
        }
        view.add(&row);
        y += height as i32 + 8;
    }
    y + 13
}
