// SPDX-License-Identifier: MIT
// Runs after lxe-user has established the desktop user, inside dbus-run-session
// if D-Bus is installed. Keep the application as the direct child and preserve its exit code.
#define _GNU_SOURCE
#include <fcntl.h>
#include <poll.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/types.h>
#include <unistd.h>

#define SOUND "/usr/local/bin/lxe-sound"

// The helper writes or closes its output when it is ready.
static int start_helper(const char *path, const char *name, const char *argument, const char *program) {
    int fds[2];
    if (pipe2(fds, O_CLOEXEC) != 0) return -1;
    pid_t child = fork();
    if (child == 0) {
        if (dup2(fds[1], STDOUT_FILENO) < 0) _exit(1);
        execl(path, name, argument, program, (char *)0);
        _exit(1);
    }
    close(fds[1]);
    if (child > 0) return fds[0];
    close(fds[0]);
    return -1;
}

// A second start of the program that brings an address finds the first one on
// this bus, see libs/liblxecore/src/desktop/addresses.rs. The folder is private.
static void note_bus(const char *runtime) {
    const char *display = getenv("DISPLAY"), *bus = getenv("DBUS_SESSION_BUS_ADDRESS");
    const char *number = display ? strrchr(display, ':') : NULL;
    char path[112];
    if (!runtime || !number || !bus || !number[1] || number[1 + strspn(number + 1, "0123456789")] ||
        snprintf(path, sizeof path, "%s/bus-%s", runtime, number + 1) >= (int)sizeof path) return;
    int file = open(path, O_WRONLY | O_CREAT | O_TRUNC | O_CLOEXEC | O_NOFOLLOW, 0600);
    if (file < 0) return;
    size_t len = strlen(bus);
    if (write(file, bus, len) != (ssize_t)len) unlink(path);
    close(file);
}

void choose_graphics(char **args);

int main(int argc, char **argv) {
    if (argc < 2 || argv[1][0] != '/') return 126;
    choose_graphics(argv + 1);
    if (getenv("LXE_GL_ONLY")) {
        unsetenv("LXE_GL_ONLY");
        execv(argv[1], argv + 1);
        return 127;
    }
    struct pollfd ready[2] = {{-1, POLLIN, 0}, {-1, POLLIN, 0}};
    // Symbols in the menu bar come over the bus.
    if (getenv("DBUS_SESSION_BUS_ADDRESS")) ready[0].fd = start_helper("/usr/local/bin/lxe-tray", "lxe-tray", NULL, NULL);

    // Each start of a program has its own sound server, see bin/lxe/linux/sound.
    // It may lack the permission to execute it, see user.c.
    const char *runtime = getenv("XDG_RUNTIME_DIR");
    char folder[96], server[112];
    note_bus(runtime);
    if (runtime && !getenv("PULSE_SERVER") && access(SOUND, F_OK) == 0 &&
        snprintf(folder, sizeof folder, "%s/pulse.%d", runtime, (int)getpid()) < (int)sizeof folder) {
        const char *slash = strrchr(argv[1], '/');
        ready[1].fd = start_helper(SOUND, "lxe-sound", folder, slash + 1);
        snprintf(server, sizeof server, "unix:%s/native", folder);
        if (ready[1].fd >= 0) setenv("PULSE_SERVER", server, 1);
    }
    // Do not block a desktop launch if an optional helper fails.
    for (int i = 0; i < 2; ++i) {
        if (ready[i].fd < 0) continue;
        poll(&ready[i], 1, 500);
        close(ready[i].fd);
    }
    execv(argv[1], argv + 1);
    return 127;
}
