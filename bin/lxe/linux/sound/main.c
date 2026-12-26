// SPDX-License-Identifier: MIT
// lxe-sound DIRECTORY NAME: offers DIRECTORY/native to the program NAME, which
// is the parent process, then reports with one byte.
#define _DEFAULT_SOURCE
#include "server.h"
#include <dirent.h>
#include <errno.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/un.h>
#include <unistd.h>
#include <xcb/xcb.h>

// A program ends together with its helpers, so nobody else removes these.
static void remove_left_over(const char *own) {
    char parent[sizeof ((struct sockaddr_un *)0)->sun_path];
    snprintf(parent, sizeof parent, "%s", own);
    char *slash = strrchr(parent, '/');
    if (!slash) return;
    *slash = 0;
    DIR *all = opendir(parent);
    if (!all) return;
    for (struct dirent *entry; (entry = readdir(all));) {
        char *end, path[sizeof parent + sizeof entry->d_name + 8];
        if (strncmp(entry->d_name, "pulse.", 6) || strlen(entry->d_name) > 16) continue;
        long pid = strtol(entry->d_name + 6, &end, 10);
        if (pid <= 0 || *end || kill((pid_t)pid, 0) == 0 || errno != ESRCH) continue;
        snprintf(path, sizeof path, "%s/%s/native", parent, entry->d_name);
        unlink(path);
        *strrchr(path, '/') = 0;
        rmdir(path);
    }
    closedir(all);
}

int main(int argc, char **argv) {
    struct sockaddr_un address = {.sun_family = AF_UNIX};
    if (argc != 3 || snprintf(address.sun_path, sizeof address.sun_path, "%s/native", argv[1]) >=
                         (int)sizeof address.sun_path)
        return 2;
    signal(SIGPIPE, SIG_IGN);
    remember_program(argv[2]);
    // Only the user may enter it. A directory of an earlier program with the
    // same number can be left over.
    umask(077);
    remove_left_over(argv[1]);
    if (mkdir(argv[1], 0700)) unlink(address.sun_path);
    int listener = socket(AF_UNIX, SOCK_STREAM | SOCK_CLOEXEC | SOCK_NONBLOCK, 0);
    if (listener < 0 || bind(listener, (struct sockaddr *)&address, sizeof address) || listen(listener, 8)) {
        perror("lxe-sound");
        return 1;
    }
    int display = -1;
    xcb_connection_t *connection = NULL;
    if (getenv("DISPLAY")) {
        connection = xcb_connect(NULL, NULL);
        if (xcb_connection_has_error(connection)) return 1;
        display = xcb_get_file_descriptor(connection);
    }
    if (write(STDOUT_FILENO, "r", 1) != 1) return 1;
    close(STDOUT_FILENO);
    serve(listener, display);
    unlink(address.sun_path);
    rmdir(argv[1]);
    return 0;
}
