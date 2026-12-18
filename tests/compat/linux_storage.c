// SPDX-License-Identifier: MIT
// The clock loop is deliberately CPU-bound. A blocked disk request must
// make progress while both children are runnable, before either exits.
#define _GNU_SOURCE
#include <fcntl.h>
#include <stdio.h>
#include <sys/mman.h>
#include <sys/syscall.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>

static long now(void) {
    struct timespec t;
    if (syscall(SYS_clock_gettime, CLOCK_MONOTONIC, &t)) _exit(10);
    return t.tv_sec * 1000 + t.tv_nsec / 1000000;
}

int main(void) {
    int ready[2];
    if (pipe(ready)) return 11;
    for (int n = 0; n < 2; n++) {
        pid_t child = fork();
        if (child < 0) return 12;
        if (!child) {
            long end = now() + 4000;
            if (write(ready[1], "R", 1) != 1) _exit(13);
            while (now() < end) syscall(SYS_time, NULL);
            _exit(0);
        }
    }
    close(ready[1]);
    char ch;
    for (int i = 0; i < 2; i++)
        if (read(ready[0], &ch, 1) != 1) return 14;
    close(ready[0]);
    long peak = 0;
    for (int i = 0; i < 64; i++) {
        long start = now();
        int fd = open("/opt/cold.bin", O_RDONLY);
        if (fd < 0) return 15;
        int page = (i * 43) % 64;
        unsigned char *view = mmap(NULL, 16384, PROT_READ, MAP_PRIVATE, fd, page * 256 * 1024);
        if (view == MAP_FAILED || view[0] != page + 1) return 16;
        if (munmap(view, 16384) || close(fd)) return 17;
        long elapsed = now() - start;
        if (elapsed > peak) peak = elapsed;
    }
    printf("Peak cold mapping latency %ld ms\n", peak);
    for (int i = 0; i < 2; i++) {
        int status;
        if (wait(&status) < 0 || !WIFEXITED(status) || WEXITSTATUS(status)) return 18;
    }
    if (peak >= 2000) return 19;
    puts("COLD DISK PASS");
    return 0;
}
