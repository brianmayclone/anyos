mod main_window;

use gtk::prelude::*;
use gtk::{gio, glib};

fn main() -> glib::ExitCode {
    let app = gtk::Application::new(Some("@ID@"), gio::ApplicationFlags::NON_UNIQUE);
    app.connect_activate(|app| main_window::MainWindow::new(app).present());
    app.run()
}
