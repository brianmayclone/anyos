// SPDX-License-Identifier: MIT
// Runs inside dbus-run-session after lxe-user has established the desktop
// user. Keep the application as the direct child and preserve its exit code.
#include <poll.h>
#include <sys/types.h>
#include <unistd.h>

int main(int argc, char **argv) {
    if (argc < 2 || argv[1][0] != '/') return 126;
    int fds[2];
    if (pipe(fds) == 0) {
        pid_t watcher = fork();
        if (watcher == 0) {
            close(fds[0]);
            if (dup2(fds[1], STDOUT_FILENO) < 0) _exit(1);
            if (fds[1] != STDOUT_FILENO) close(fds[1]);
            execl("/usr/local/bin/lxe-tray", "lxe-tray", (char *)0);
            _exit(1);
        }
        close(fds[1]);
        if (watcher > 0) {
            // Do not block a desktop launch if the optional helper fails.
            struct pollfd ready = {fds[0], POLLIN, 0};
            poll(&ready, 1, 500);
        }
        close(fds[0]);
    }
    execv(argv[1], argv + 1);
    return 127;
}
