//! Actions for the selected edition on the Store detail page. Installation,
//! launch and removal still go through the same workers as the package list.
use super::*;

fn waiting(state: &AppState, pkg: &apkg::PackageInfo) -> bool {
    pkg.android.is_some() && state.catalog_job.is_some()
}

fn can_open(pkg: &apkg::PackageInfo, ready: bool) -> bool {
    pkg.present
        && (pkg.linux.is_none() || ready)
        && pkg
            .android
            .as_ref()
            .map_or(pkg.bundle.is_some(), |app| app.runnable)
}

pub(super) fn primary(
    state: &AppState,
    view: &ui::View,
    index: usize,
    x: i32,
    y: i32,
    ready: bool,
) {
    let pkg = &state.packages[index];
    let tc = ui::theme::colors();
    if pkg.product.is_some() && pkg.level() == Some(0) && !pkg.present {
        view.add(&text(
            t("Not supported yet"),
            x,
            y + 5,
            130,
            12,
            tc.text_secondary,
            true,
        ));
        return;
    }
    let active = state.active.as_ref().is_some_and(|key| *key == pkg.key());
    let loading = waiting(state, pkg);
    let status = apkg::get_status(pkg, &state.installed);
    let linux = pkg.linux.is_some();
    let open = status == PkgStatus::Installed && can_open(pkg, ready);
    let installed = status == PkgStatus::Installed && (!linux || ready);
    let unsupported = pkg.android.as_ref().is_some_and(|a| !a.runnable)
        || (pkg.windows.is_some() && pkg.product.is_none() && !pkg.present);
    let enabled =
        !active && !loading && (open || (!installed && !unsupported && state.install.is_none()));
    let shape = art::rounded(
        130,
        34,
        17,
        if enabled || active {
            tc.accent
        } else {
            tc.control_hover
        },
    );
    shape.set_position(x, y);
    view.add(&shape);
    if active {
        activity(view, state, index, x + 8, y + 5, 0xffffffff);
        let label = t(if state.removing {
            "Removing"
        } else {
            "Installing"
        });
        let caption = text(label, x + 34, y, 92, 12, 0xffffffff, true);
        caption.set_size(92, 34);
        caption.set_text_align(ui::TEXT_ALIGN_CENTER);
        view.add(&caption);
        return;
    }
    if loading {
        let spinner = ui::Spinner::new();
        spinner.set_size(24, 24);
        spinner.set_position(x + 53, y + 5);
        spinner.set_spinner_color(tc.accent);
        view.add(&spinner);
        return;
    }
    let label = if open {
        "Open"
    } else if installed {
        "Installed"
    } else if pkg.linux.as_ref().is_some_and(|entry| {
        matches!(
            entry.id.as_str(),
            "google-chrome-stable" | "minecraft-launcher" | "mosaic"
        )
    }) {
        "Choose file"
    } else if status == PkgStatus::Updatable {
        "Update"
    } else {
        "Get"
    };
    let color = if enabled {
        0xffffffff
    } else {
        tc.text_secondary
    };
    let button = text(t(label), x, y, 130, 13, color, true);
    button.set_size(130, 34);
    button.set_text_align(ui::TEXT_ALIGN_CENTER);
    if enabled {
        button.on_click(move |_| {
            if open {
                crate::action(index);
            } else if linux {
                crate::install_linux(index, !ready);
            } else {
                let product = crate::app().packages[index].product.clone();
                if let Some(p) = product {
                    crate::ui::terms::confirm(index, &p);
                } else {
                    crate::install_package(index, false);
                }
            }
        });
    }
    view.add(&button);
}

pub(super) fn secondary(
    state: &AppState,
    view: &ui::View,
    index: usize,
    x: i32,
    mut y: i32,
    ready: bool,
) -> i32 {
    let pkg = &state.packages[index];
    if state.active.as_ref().is_some_and(|key| *key == pkg.key()) || waiting(state, pkg) {
        return y;
    }
    let status = apkg::get_status(pkg, &state.installed);
    let launch = can_open(pkg, ready);
    let note = if pkg.android.as_ref().is_some_and(|app| !app.runnable)
        || (pkg.windows.is_some() && pkg.product.is_none() && !pkg.present)
    {
        Some("Not supported yet")
    } else if status != PkgStatus::Available && !launch && (pkg.linux.is_none() || ready) {
        Some("No desktop launcher is available.")
    } else {
        None
    };
    let tc = ui::theme::colors();
    if let Some(note) = note {
        for line in crate::layout::wrap(t(note), 245, |s| ui::measure_text(s, 0, 13).0) {
            view.add(&text(&line, x, y, 245, 13, tc.text_secondary, false));
            y += 21;
        }
        y += 8;
    }
    let open = status == PkgStatus::Updatable && launch;
    let remove = state.install.is_none()
        && if let Some(entry) = &pkg.linux {
            ready && pkg.present && lxe::removable(&liblxecore::config::LxeConfig::load(), entry)
        } else if let Some(product) = &pkg.product {
            pkg.present && state.inventory.can_remove(product)
        } else if pkg.android.is_some() || pkg.mac.is_some() {
            pkg.present
        } else {
            pkg.managed(&state.installed).is_some()
        };
    if open {
        pill(
            view,
            x,
            y,
            102,
            t("Open"),
            tc.control_hover,
            link(),
            move |_| crate::action(index),
        );
    }
    if remove {
        let linux = pkg.linux.is_some();
        let left = if open { x + 115 } else { x };
        remove_pill(view, left, y, move |_| {
            if linux {
                crate::remove_linux(index);
            } else {
                crate::install_package(index, true);
            }
        });
    }
    if open || remove {
        y + 41
    } else {
        y
    }
}
