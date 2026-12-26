// Connects apps with the services that run once for all apps of a user.
#pragma once
#include <sys/types.h>

// The package of the services inside of TREE. False without them.
int partner_exists(const char* tree);
// This start is for the services: the socket where apps arrive, which the
// kernel closes with them. Ends the process if they already run.
int partner_listen(const char* user);
// Serve the requests of an app until it ends. `argv` is the app's own start.
void partner_serve(int app, const char* user, const char* apk, char** argv);
// Give the services this window. Returns when they no longer need it.
int partner_show(int window, const char* user, char** argv);
