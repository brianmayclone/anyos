use gtk::prelude::*;
use gtk::subclass::prelude::*;
use gtk::{gio, glib};

mod imp {
    use super::*;

    /// The widgets of main_window.ui that the program uses, by their names.
    #[derive(Default, gtk::CompositeTemplate)]
    #[template(file = "main_window.ui")]
    pub struct MainWindow {
        #[template_child]
        greeting: TemplateChild<gtk::Label>,
        #[template_child]
        name_entry: TemplateChild<gtk::Entry>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for MainWindow {
        const NAME: &'static str = "MainWindow";
        type Type = super::MainWindow;
        type ParentType = gtk::ApplicationWindow;

        fn class_init(class: &mut Self::Class) {
            class.bind_template();
            class.bind_template_callbacks();
        }

        fn instance_init(object: &glib::subclass::InitializingObject<Self>) {
            object.init_template();
        }
    }

    impl ObjectImpl for MainWindow {}
    impl WidgetImpl for MainWindow {}
    impl WindowImpl for MainWindow {}
    impl ApplicationWindowImpl for MainWindow {}

    #[gtk::template_callbacks]
    impl MainWindow {
        #[template_callback]
        fn on_greet_button_clicked(&self, _button: &gtk::Button) {
            let name = self.name_entry.text();
            let name = if name.is_empty() { "you" } else { name.as_str() };
            self.greeting.set_text(&format!("Hello, {name}!"));
        }
    }
}

glib::wrapper! {
    pub struct MainWindow(ObjectSubclass<imp::MainWindow>)
        @extends gtk::ApplicationWindow, gtk::Window, gtk::Widget,
        @implements gio::ActionGroup, gio::ActionMap, gtk::Accessible, gtk::Buildable,
            gtk::ConstraintTarget, gtk::Native, gtk::Root, gtk::ShortcutManager;
}

impl MainWindow {
    pub fn new(app: &gtk::Application) -> Self {
        glib::Object::builder().property("application", app).build()
    }
}
