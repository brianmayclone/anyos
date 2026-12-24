#include "main_window.h"

#include <string>

struct _MainWindow {
	GtkApplicationWindow parent;

	/* Widgets of main_window.ui, by their names. Each is bound below. */
	GtkLabel *greeting;
	GtkEntry *name_entry;
};

G_DEFINE_TYPE(MainWindow, main_window, GTK_TYPE_APPLICATION_WINDOW)

static void main_window_class_init(MainWindowClass *type)
{
	gtk_widget_class_set_template_from_resource(GTK_WIDGET_CLASS(type), "/app/main_window.ui");
	gtk_widget_class_bind_template_child(GTK_WIDGET_CLASS(type), MainWindow, greeting);
	gtk_widget_class_bind_template_child(GTK_WIDGET_CLASS(type), MainWindow, name_entry);
}

static void main_window_init(MainWindow *window)
{
	gtk_widget_init_template(GTK_WIDGET(window));
}

MainWindow *main_window_new(GtkApplication *app)
{
	return MAIN_WINDOW(g_object_new(MAIN_TYPE_WINDOW, "application", app, nullptr));
}

extern "C" G_MODULE_EXPORT void on_greet_button_clicked(GtkButton *, MainWindow *window)
{
	const std::string name = gtk_editable_get_text(GTK_EDITABLE(window->name_entry));
	const std::string text = "Hello, " + (name.empty() ? "you" : name) + "!";

	gtk_label_set_text(window->greeting, text.c_str());
}
