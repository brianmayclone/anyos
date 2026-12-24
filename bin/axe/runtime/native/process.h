// The processes of one app.
#pragma once

// Start this program again as another process of the app. Returns its number.
// It reaches the desktop over the stream `screen`, or not at all with -1.
int axe_spawn(const char *name, bool isolated, int screen, int width, int height);
// Whether the app starts again with a window of this size when it ends.
void axe_restart(bool wanted, int width, int height);
