#include "main_window.h"

static void activate(GtkApplication *app, gpointer)
{
	gtk_window_present(GTK_WINDOW(main_window_new(app)));
}

int main(int argc, char **argv)
{
	GtkApplication *app = gtk_application_new("@ID@", G_APPLICATION_NON_UNIQUE);

	g_signal_connect(app, "activate", G_CALLBACK(activate), nullptr);
	const int status = g_application_run(G_APPLICATION(app), argc, argv);
	g_object_unref(app);
	return status;
}
