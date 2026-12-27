// The processes of one app.
#pragma once
#include <string>

// Start this program again as another process of the app. Returns its number.
// It reaches the desktop over the stream `screen`, or not at all with -1.
int axe_spawn(const char *name, bool isolated, int screen, int width, int height);
// Whether the app starts again with a window of this size when it ends.
// It then begins with this request, or with its main window if that is empty.
void axe_restart(bool wanted, int width, int height, std::string request);
// The window is gone: an app that ends now stays closed.
void axe_stay_closed();
// A further process ends the app to start it again. What it asks for next comes
// just before or after that. axe_end_now ends the app when the process is gone.
void axe_end_soon(int width, int height);
void axe_end_now();
// Keeps a request of a further process. True if the app is about to end.
bool axe_order(std::string request);
// The request that led to this start, once. Empty for a normal start.
std::string axe_ordered();
