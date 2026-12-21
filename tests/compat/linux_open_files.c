// SPDX-License-Identifier: MIT
// Simultaneous reads by an IDE and its build worker must not consume
// every global VFS slot before either reaches the local descriptor limit.
#include <fcntl.h>
#include <stdio.h>
#include <stdlib.h>
#include <sys/wait.h>
#include <unistd.h>

enum { count = 600 };

static int fill(const char *path, int *fds) {
    for (int i = 0; i < count; i++) {
        fds[i] = open(path, O_RDONLY);
        if (fds[i] < 0) return 1;
    }
    return 0;
}

static int drain(int *fds) {
    for (int i = count - 1; i >= 0; i--) {
        char c;
        if (read(fds[i], &c, 1) != 1 || c != 'F' || close(fds[i])) return 1;
    }
    return 0;
}

int main(void) {
    char name[] = "/tmp/open-files-XXXXXX";
    int seed = mkstemp(name);
    if (seed < 0 || write(seed, "F", 1) != 1 || close(seed)) return 1;
    int fds[count], status;
    if (fill(name, fds)) return 2;
    pid_t pid = fork();
    if (pid == 0) {
        // The parent still holds its own copies of the inherited files.
        for (int i = 0; i < count; i++) if (close(fds[i])) _exit(3);
        if (fill(name, fds) || drain(fds)) _exit(4);
        _exit(0);
    }
    if (pid < 0 || waitpid(pid, &status, 0) != pid || status) return 5;
    if (drain(fds) || unlink(name)) return 6;
    puts("LXE_OPEN_FILES_OK");
    return 0;
}
