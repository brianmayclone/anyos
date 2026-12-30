//! Layout and actions for a single package.
//! The parent module supplies the shared Store controls.
use super::*;
use core::cell::Cell;

/// Places the parts of a page below each other. Each has its usual place and
/// moves down if longer texts above it need the room.
struct Flow {
    x: i32,
    width: u32,
    /// A low window has no room for the usual gaps.
    low: bool,
    bottom: Cell<i32>,
    /// Where the next button of the row begins
    button: Cell<Option<(i32, i32)>>,
}

impl Flow {
    fn at(&self, usual: i32) -> i32 {
        if self.low {
            self.bottom.get()
        } else {
            self.bottom.get().max(usual)
        }
    }

    /// The next button, in a row of its own if this one is full.
    fn button(&self, usual: i32, width: u32) -> (i32, i32) {
        let (mut x, mut y) = self
            .button
            .get()
            .unwrap_or_else(|| (self.x, self.at(usual).max(self.bottom.get() + 8)));
        if x > self.x && x + width as i32 > self.x + self.width as i32 {
            (x, y) = (self.x, y + 42);
        }
        self.button.set(Some((x + width as i32 + 16, y)));
        self.bottom.set(y + 42);
        (x, y)
    }
}

fn platform(pkg: &apkg::PackageInfo) -> &'static str {
    use crate::identity::Platform::*;
    match pkg.source_id().0 {
        Native => "anyOS",
        Linux => "Linux",
        Windows => "Windows",
        Mac => "Mac",
        Android => "Android",
    }
}

fn version(state: &AppState, view: &ui::View, index: usize, inner: u32) -> i32 {
    let tc = ui::theme::colors();
    let pkg = &state.packages[index];
    let variants = state.variants(index);
    let status = |i| match apkg::get_status(&state.packages[i], &state.installed) {
        PkgStatus::Available => "",
        PkgStatus::Installed => t("Installed"),
        PkgStatus::Updatable => t("Update available"),
    };
    let evidence = |item: &apkg::PackageInfo| match item.level() {
        Some(3) => t(Coverage::Tested.label()),
        Some(2) => t(Coverage::Limited.label()),
        Some(1) => t("Started"),
        Some(0) if item.android.as_ref().is_some_and(|app| !app.runnable) => t("Not supported yet"),
        Some(0) => t("Launch failed"),
        _ => t(Coverage::Experimental.label()),
    };
    let x = M as i32;
    let mut y = 184;
    if variants.len() > 1 {
        let options: Vec<_> = variants
            .iter()
            .enumerate()
            .map(|(pos, &i)| {
                let item = &state.packages[i];
                let mut label = String::from(platform(item));
                match item.source_id() {
                    (crate::identity::Platform::Linux, "transmission-gtk") => {
                        label.push_str(" (GTK)")
                    }
                    (crate::identity::Platform::Linux, "kid3-qt" | "transmission-qt") => {
                        label.push_str(" (Qt)")
                    }
                    (crate::identity::Platform::Linux, "kid3") => label.push_str(" (KDE)"),
                    _ => {}
                }
                if pos == 0 && item.level() != Some(0) {
                    label.push_str(" · ");
                    label.push_str(t("Recommended"));
                }
                if !status(i).is_empty() {
                    label.push_str(" · ");
                    label.push_str(status(i));
                }
                let extra = format!(" · {}", evidence(item));
                if ui::measure_text(&label, 0, 14).0 + ui::measure_text(&extra, 0, 14).0 + 48
                    < inner.saturating_sub(88).min(440)
                {
                    label.push_str(&extra);
                }
                label
            })
            .collect();
        let dropdown = ui::DropDown::new(&options.join("|"));
        let selected = variants.iter().position(|&i| i == index).unwrap_or(0);
        dropdown.set_selected_index(selected as u32);
        let offset = if inner >= 420 { 88 } else { 0 };
        view.add(&text(t("Version"), x, y + 3, 84, 14, tc.text, true));
        if offset == 0 {
            y += 28;
        }
        dropdown.set_position(x + offset, y);
        dropdown.set_size((inner - offset as u32).min(440), 30);
        dropdown.on_selection_changed(move |event| {
            if let Some(&next) = variants.get(event.index as usize) {
                let state = crate::app();
                if state.detail == Some(index) && next != index {
                    state.detail = Some(next);
                    state.render();
                }
            }
        });
        view.add(&dropdown);
        y += 38;
    }
    let source = if let Some(app) = &pkg.android {
        libaxe::source(app.source).map_or_else(|| t("Official release"), |s| s.name)
    } else if let Some(mac) = &pkg.mac {
        mac.source
    } else {
        ""
    };
    let number = if pkg.linux.is_some() {
        ""
    } else {
        &pkg.version
    };
    let parts = [platform(pkg), evidence(pkg), status(index), number, source];
    let metadata = parts
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("  ·  ");
    view.add(&text(
        &fit(&metadata, inner, 13),
        x,
        y,
        inner,
        13,
        tc.text_secondary,
        false,
    ));
    y + 32
}

pub fn detail(state: &AppState, index: usize, w: u32, h: u32) {
    let scroll = ui::ScrollView::new();
    scroll.set_size(w, h.saturating_sub(54));
    scroll.set_color(ui::theme::colors().window_bg);
    let page = ui::View::new();
    page.set_color(ui::theme::colors().window_bg);
    let w = w - 12;
    let inner = w - 2 * M;
    let flow = Flow {
        x: M as i32,
        width: inner,
        low: h < 520,
        bottom: Cell::new(0),
        button: Cell::new(None),
    };
    page.set_size(w, h);
    scroll.add(&page);
    state.content.add(&scroll);
    body(state, &page, index, inner, &flow);
    page.set_size(w, (flow.bottom.get() as u32 + 16).max(h - 54));
}

fn body(state: &AppState, view: &ui::View, index: usize, inner: u32, flow: &Flow) {
    let pkg = &state.packages[index];
    let tc = ui::theme::colors();
    let x = M as i32;
    pill(
        view,
        x,
        24,
        100,
        t("Back"),
        tc.control_hover,
        link(),
        |_| {
            let s = crate::app();
            s.detail = None;
            s.render();
        },
    );
    let icon = state.artwork.icon(pkg, 90);
    icon.set_position(x, 86);
    view.add(&icon);
    view.add(&text(
        &fit(pkg.title(), inner - 110, 24),
        x + 110,
        89,
        inner - 110,
        24,
        tc.text,
        true,
    ));
    let width = inner - 110;
    view.add(&text(
        &fit(summary(pkg), width, 14),
        x + 110,
        123,
        width,
        14,
        tc.text_secondary,
        false,
    ));
    flow.bottom.set(version(state, view, index, inner));
    let line = |s: &str, y: i32, sz: u32, color: u32| {
        let y = flow.at(y);
        let mut part = String::new();
        let mut offset = y;
        for word in s.split_whitespace() {
            if ui::measure_text(&format!("{part} {word}"), 0, sz as u16).0 > inner {
                view.add(&text(&part, x, offset, inner, sz, color, false));
                offset += sz as i32 + 6;
                part.clear();
            }
            if !part.is_empty() {
                part.push(' ');
            }
            part.push_str(word);
        }
        let last = text(&part, x, offset, inner, sz, color, false);
        view.add(&last);
        flow.bottom.set(offset + sz as i32 + 12);
        last
    };
    let body = pkg.description.trim();
    let remaining = body.split_once(". ").map_or("", |(_, rest)| rest);
    let notes = if ui::measure_text(summary(pkg), 0, 14).0 > width {
        body
    } else {
        remaining
    };
    if !notes.is_empty() {
        line(&fit(notes, inner * 2 - 60, 15), 213, 15, tc.text);
    }
    if activity(view, state, index, x, flow.at(311), link()) {
        flow.bottom.set(flow.at(311) + 32);
        line(
            t(if state.removing {
                "Removing"
            } else {
                "Installing"
            }),
            352,
            15,
            tc.text_secondary,
        );
        return;
    }
    if let Some(app) = &pkg.android {
        let message = if app.runnable {
            t("Your data stays on this computer until you remove the app.")
        } else {
            t("AXE cannot run this app yet.")
        };
        line(message, 310, 14, tc.text_secondary);
        if state.catalog_job.is_some() {
            line(t("Updating package index..."), 398, 14, tc.text_secondary);
            return;
        }
        if app.runnable {
            let (x, y) = flow.button(398, 122);
            pill(
                view,
                x,
                y,
                122,
                if pkg.present { t("Open") } else { t("Install") },
                tc.accent,
                0xffffffff,
                move |_| {
                    if crate::app().packages[index].present {
                        crate::action(index);
                    } else {
                        crate::install_package(index, false);
                    }
                },
            );
        }
        if pkg.present {
            let (x, y) = flow.button(398, 130);
            remove_pill(view, x, y, move |_| crate::install_package(index, true));
            if app.runnable && app.update {
                let (x, y) = flow.button(398, 130);
                pill(
                    view,
                    x,
                    y,
                    130,
                    t("Update"),
                    tc.control_hover,
                    link(),
                    move |_| crate::install_package(index, false),
                );
            }
        }
    } else if let Some(entry) = &pkg.linux {
        let note=match entry.id.as_str(){
            "audacity"=>"A plug-in helper can close unexpectedly on exit.",
            "teams-web"=>"Installs Firefox ESR and a Teams web shortcut. Firefox reports reduced protection on LXE. Avoid sensitive accounts.",
            "chatgpt"|"claude-desktop"|"code"|"slack-desktop"=>"LXE downloads the official Linux package and verifies it before installation.",
            "claude-code"=>"Opens in Terminal. LXE downloads the official Linux package and verifies it. Requires an Anthropic account.",
            "geekbench"=>"Downloaded from Primate Labs. Use lxe geekbench in Terminal. Benchmarks may upload system details.",
            "google-chrome-stable"=>"Select your original Linux x64 package. Use Chrome for local files in an isolated environment.",
            "minecraft-launcher"=>"Choose the official Minecraft.deb package. Playing requires an account and a game license.",
            "mosaic"=>"Select the Linux x86-64 executable built from the anyOS Mosaic example.",
            "vulkan-tools"=>"Run lxe vulkan --cube to open the demo.",
            "feh"|"xloadimage"=>"Open images with this viewer from the LXE shell.",
            "default-jre"|"nodejs"|"gh"|"rustc"|"cargo"=>"Use this command-line tool in LXE Shell.",
            _ if entry.coverage==Coverage::Experimental=>"This Debian package has not been tested on anyOS. It may fail to install or run.",
            _=>"Desktop launchers appear directly in Applications.",
        };
        line(t(note), 213, 13, tc.text_secondary);
        let config = liblxecore::config::LxeConfig::load();
        let ready = lxe::ready(&config);
        if pkg.present && ready {
            if pkg.bundle.is_some() {
                let (x, y) = flow.button(312, 124);
                pill(
                    view,
                    x,
                    y,
                    124,
                    t("Open"),
                    tc.accent,
                    0xffffffff,
                    move |_| crate::action(index),
                );
            } else {
                line(t("Installed"), 312, 15, tc.text).set_mark(ui::Mark::Success);
                line(
                    t("No desktop launcher is available."),
                    346,
                    13,
                    tc.text_secondary,
                );
            }
            if pkg.outdated {
                let (x, y) = flow.button(398, 130);
                pill(
                    view,
                    x,
                    y,
                    130,
                    t("Update"),
                    tc.control_hover,
                    link(),
                    move |_| crate::install_linux(index, false),
                );
            }
            if lxe::removable(&config, entry) {
                let (x, y) = flow.button(398, 130);
                remove_pill(view, x, y, move |_| crate::remove_linux(index));
            }
            return;
        }
        let choice = if !ready {
            line(t("This app needs LXE. Set it up first?"), 310, 16, tc.text);
            line(
                t("The store will download the Linux environment, then install this app."),
                340,
                13,
                tc.text_secondary,
            );
            t("Install LXE and app")
        } else {
            line(t("LXE is ready"), 310, 15, tc.text).set_mark(ui::Mark::Success);
            line(
                t("Installation may download additional packages."),
                340,
                13,
                tc.text_secondary,
            );
            match entry.id.as_str() {
                "google-chrome-stable" | "minecraft-launcher" | "mosaic" => t("Choose file"),
                _ => t("Install"),
            }
        };
        let confirm = ui::Button::new(choice);
        let (left, top) = flow.button(399, 232);
        confirm.set_position(left, top);
        confirm.set_size(232, 34);
        confirm.set_color(tc.accent);
        confirm.set_enabled(state.install.is_none());
        view.add(&confirm);
        confirm.on_click(move |_| crate::install_linux(index, !ready));
        let cancel = ui::Button::new(t("Cancel"));
        let (left, top) = flow.button(399, 118);
        cancel.set_position(left, top);
        cancel.set_size(118, 34);
        view.add(&cancel);
        cancel.on_click(|_| {
            let s = crate::app();
            s.detail = None;
            s.render();
        });
    } else if pkg.mac.is_some() {
        mac_detail(state, view, index, flow, &line);
    } else {
        let status = apkg::get_status(pkg, &state.installed);
        if pkg.size != 0 {
            line(
                &format!("{}  ·  {}", pkg.pkg_type, format_size(pkg.size)),
                260,
                13,
                tc.text_secondary,
            );
        }
        if !pkg.depends.is_empty() {
            line(&pkg.depends.join(", "), 290, 13, tc.text_secondary);
        }
        if status != PkgStatus::Installed {
            let (x, y) = flow.button(312, 122);
            pill(
                view,
                x,
                y,
                122,
                if status == PkgStatus::Updatable {
                    t("Update")
                } else {
                    t("Install")
                },
                tc.accent,
                0xffffffff,
                move |_| crate::install_package(index, false),
            );
        } else if pkg.bundle.is_some() {
            let (x, y) = flow.button(312, 122);
            pill(
                view,
                x,
                y,
                122,
                t("Open"),
                tc.accent,
                0xffffffff,
                move |_| crate::action(index),
            );
        }
        if status == PkgStatus::Installed && pkg.bundle.is_none() {
            line(t("Installed"), 312, 15, tc.text).set_mark(ui::Mark::Success);
            line(
                t("No desktop launcher is available."),
                346,
                13,
                tc.text_secondary,
            );
        }
        if pkg.windows.is_none() && state.installed.iter().any(|p| p.name == pkg.name) {
            let (x, y) = flow.button(312, 130);
            remove_pill(view, x, y, move |_| crate::install_package(index, true));
        }
    }
}

fn mac_detail(
    state: &AppState,
    view: &ui::View,
    index: usize,
    flow: &Flow,
    line: &dyn Fn(&str, i32, u32, u32) -> ui::Label,
) {
    let pkg = &state.packages[index];
    let tc = ui::theme::colors();
    let offered = pkg.mac.as_ref().is_some_and(|mac| mac.offered.is_some());
    if offered {
        line(t("anyOS downloads this app from its maker and checks it before installation. The first start takes longer."), 262, 13, tc.text_secondary);
        line(
            &format!("{}: {}", t("Download"), format_size(pkg.size)),
            316,
            13,
            tc.text_secondary,
        );
    }
    let first = if pkg.present { "Open" } else { "Install" };
    let (x, y) = flow.button(398, 122);
    pill(
        view,
        x,
        y,
        122,
        t(first),
        tc.accent,
        0xffffffff,
        move |_| {
            let pkg = &crate::app().packages[index];
            match &pkg.bundle {
                Some(path) if pkg.present => crate::open_bundle(&path.clone()),
                _ => crate::install_package(index, false),
            }
        },
    );
    if pkg.present {
        let (x, y) = flow.button(398, 130);
        remove_pill(view, x, y, move |_| crate::install_package(index, true));
        if offered && pkg.outdated {
            let (x, y) = flow.button(398, 130);
            pill(
                view,
                x,
                y,
                130,
                t("Update"),
                tc.control_hover,
                link(),
                move |_| crate::install_package(index, false),
            );
        }
    }
}
