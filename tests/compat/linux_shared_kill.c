// SPDX-License-Identifier: MIT
// Stores into a shared file mapping outlive a process that a signal ended.
// Databases and browsers rely on it.
// Build with cc -static, run in the guest with lxe run FILE [DIRECTORY].
#define _GNU_SOURCE
#include <fcntl.h>
#include <signal.h>
#include <stdio.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/wait.h>
#include <unistd.h>

enum { SIZE = 5 * 4096 + 100 };
static char f[300];
static int bad;
#define T(name, ok) do { if (!(ok)) { printf("BAD %s\n", name); bad++; } } while (0)

// The first and last byte and one in the middle, stored by a process that
// then ends by the signal.
static void store(int signal, char value) {
    int ready[2], status = 0;
    char c;
    if (pipe(ready)) return;
    pid_t pid = fork();
    if (!pid) {
        int fd = open(f, O_RDWR);
        char *p = mmap(NULL, SIZE, PROT_READ | PROT_WRITE, MAP_SHARED, fd, 0);
        if (fd < 0 || p == MAP_FAILED) _exit(1);
        close(fd);
        p[0] = p[9000] = p[SIZE - 1] = value;
        if (signal == SIGSEGV) mprotect(p, SIZE, PROT_NONE), p[0] = 1;
        if (write(ready[1], "", 1) != 1) _exit(1);
        for (;;) pause();
    }
    close(ready[1]);
    if (signal != SIGSEGV) {
        T("child", read(ready[0], &c, 1) == 1);
        kill(pid, signal);
    }
    close(ready[0]);
    waitpid(pid, &status, 0);
    T("ended by the signal", WIFSIGNALED(status) && WTERMSIG(status) == signal);
}

static int has(char value) {
    char data[SIZE + 1];
    int fd = open(f, O_RDONLY);
    int n = read(fd, data, sizeof data);
    close(fd);
    return n == SIZE && data[0] == value && data[9000] == value && data[SIZE - 1] == value
        && data[1] == 'a' && data[SIZE - 2] == 'a';
}

int main(int argc, char **argv) {
    char data[SIZE];
    snprintf(f, sizeof f, "%s/lxe-shared-kill", argc > 1 ? argv[1] : "/var/tmp");
    if (argc > 2) {
        // After a restart
        T("on the disk", has('k'));
        unlink(f);
        puts(bad ? "linux-shared-kill: FAIL" : "linux-shared-kill: PASS");
        return bad;
    }
    memset(data, 'a', SIZE);
    int fd = open(f, O_RDWR | O_CREAT | O_TRUNC, 0600);
    T("write", write(fd, data, SIZE) == SIZE);
    volatile char *p = mmap(NULL, SIZE, PROT_READ, MAP_SHARED, fd, 0);
    store(SIGSEGV, 's');
    T("crash: read", has('s'));
    T("crash: other mapping", p[0] == 's' && p[9000] == 's' && p[SIZE - 1] == 's');
    munmap((void *)p, SIZE);
    store(SIGTERM, 't');
    T("SIGTERM: read", has('t'));
    store(SIGKILL, 'k');
    T("SIGKILL: read", has('k'));
    // Nobody maps the file now. The kernel writes the pages and drops them.
    sleep(5);
    T("SIGKILL: later", has('k'));
    T("write afterwards", pwrite(fd, "x", 1, 0) == 1);
    store(SIGKILL, 'k');
    sleep(5);
    T("SIGKILL after a write", has('k'));
    // Shorter meanwhile: the removed part must not come back.
    store(SIGKILL, 'z');
    T("shorten", !ftruncate(fd, 5000) && !ftruncate(fd, SIZE));
    sleep(5);
    T("shortened", pread(fd, data, SIZE, 0) == SIZE && data[0] == 'z' && !data[9000] && !data[SIZE - 1]);
    memset(data, 'a', SIZE);
    T("again", pwrite(fd, data, SIZE, 0) == SIZE);
    close(fd);
    store(SIGKILL, 'k');
    puts(bad ? "linux-shared-kill: FAIL" : "linux-shared-kill: PASS");
    return bad;
}
