//! Shown instead of the terminal while no Linux is installed. The LXE Manager
//! does the installation, so there is only one place that knows how.
use anyos_std::{i18n::t, process};
use libanyui_client as ui;
use liblxecore::readiness::LxeShellAvailability;
use ui::Widget;

const MANAGER: &str = "/Applications/Management/LXE Manager.app";
const WIDTH: u32 = 420;
const HEIGHT: u32 = 240;

/// Explain what is missing and offer the installation. False: Linux is ready.
pub fn offer(win: &ui::Window, availability: &LxeShellAvailability) -> bool {
    let (title, body, hint, action) = match availability {
        LxeShellAvailability::Ready { .. } => return false,
        LxeShellAvailability::MissingRootfs { .. } => (
            "Run Linux apps on anyOS?",
            "LXE adds a Debian environment for Linux programs.",
            "Installation downloads packages from the internet.",
            "Install LXE",
        ),
        LxeShellAvailability::MissingBash { .. } => (
            "Finish installing LXE",
            "The installation is not complete.",
            "Resume to download and install missing packages.",
            "Resume",
        ),
    };
    let tc = ui::theme::colors();
    let page = ui::View::new();
    page.set_dock(ui::DOCK_FILL);
    page.set_color(tc.window_bg);
    win.add(&page);
    let panel = ui::View::new();
    panel.set_size(WIDTH, HEIGHT);
    panel.set_color(tc.window_bg);
    page.add(&panel);

    let icon = ui::ImageView::new(48, 48);
    icon.set_position((WIDTH as i32 - 48) / 2, 0);
    if let Some(symbol) = ui::Icon::system("terminal-2", ui::IconType::Outline, tc.accent, 48) {
        icon.set_pixels(&symbol.pixels, 48, 48);
    }
    panel.add(&icon);
    let line = |text: &str, y, size, color| {
        let label = ui::Label::new(text);
        label.set_position(0, y);
        label.set_size(WIDTH, size + 10);
        label.set_font_size(size);
        label.set_text_color(color);
        label.set_text_align(ui::TEXT_ALIGN_CENTER);
        panel.add(&label);
        label
    };
    let heading = line(t(title), 62, 21, tc.text);
    heading.set_font(1);
    line(t(body), 102, 14, tc.text);
    let status = line(t(hint), 126, 13, tc.text_secondary);

    let install = ui::Button::new(t(action));
    install.set_position((WIDTH as i32 - 180) / 2, 176);
    install.set_size(180, 34);
    ui::form::primary(&install);
    panel.add(&install);
    install.on_click(move |_| {
        if process::launch_app(MANAGER, "lxemanager --install") == u32::MAX {
            status.set_text(t("Couldn’t open LXE Manager."));
        } else {
            ui::quit();
        }
    });

    let place = move |win: &ui::Window| {
        let (w, h) = win.get_size();
        panel.set_position(
            (w as i32 - WIDTH as i32).max(0) / 2,
            (h as i32 - HEIGHT as i32).max(0) / 2,
        );
    };
    place(win);
    let window = *win;
    win.on_resize(move |_| place(&window));
    win.on_close(|_| ui::quit());
    install.focus();
    true
}
