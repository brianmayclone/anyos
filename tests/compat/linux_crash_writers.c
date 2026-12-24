/* A program that crashes while its other threads write files must not leave
 * the file system locked. Every round forks such a program, waits for it and
 * then uses the same directory itself. */
#define _GNU_SOURCE
#include <fcntl.h>
#include <pthread.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <sys/wait.h>
#include <unistd.h>

enum { WRITERS = 6, SIZE = 1 << 20 };
static const char *dir;

static void *writer(void *arg) {
    static char data[SIZE];
    char path[200];
    snprintf(path, sizeof path, "%s/w%ld", dir, (long)arg);
    for (;;) {
        int fd = open(path, O_CREAT | O_TRUNC | O_RDWR, 0644);
        if (fd < 0) _exit(3);
        for (int i = 0; i < 4; i++)
            if (write(fd, data, SIZE) != SIZE) _exit(4);
        fsync(fd);
        lseek(fd, 0, SEEK_SET);
        if (read(fd, data, SIZE) != SIZE) _exit(5);
        close(fd);
        unlink(path);
    }
    return 0;
}

/* A general protection fault: movaps to an address that is not aligned */
static void *crash(void *arg) {
    static char place[64] __attribute__((aligned(16)));
    usleep((long)arg);
    __asm__ volatile("movaps %%xmm0, (%0)" :: "r"(place + 1) : "memory");
    return 0;
}

int main(int argc, char **argv) {
    int rounds = argc > 1 ? atoi(argv[1]) : 40;
    dir = argc > 2 ? argv[2] : "crash-writers";
    mkdir(dir, 0755);
    for (int round = 0; round < rounds; round++) {
        int pid = fork(), status = 0;
        if (!pid) {
            pthread_t t;
            for (long i = 0; i < WRITERS; i++) pthread_create(&t, 0, writer, (void *)i);
            long delay = 20000 + round * 7919 % 90000;
            if (round & 1) crash((void *)delay);
            pthread_create(&t, 0, crash, (void *)delay);
            for (;;) pause();
        }
        alarm(20); /* the end of this test if a lock stays taken */
        if (waitpid(pid, &status, 0) != pid || !WIFSIGNALED(status) || WTERMSIG(status) != SIGSEGV) {
            printf("linux_crash_writers: FAIL round %d status %#x\n", round, status);
            return 1;
        }
        char path[200];
        snprintf(path, sizeof path, "%s/after", dir);
        int fd = open(path, O_CREAT | O_RDWR, 0644);
        if (fd < 0 || write(fd, "x", 1) != 1 || fsync(fd) || close(fd) || unlink(path)) {
            printf("linux_crash_writers: FAIL round %d, file\n", round);
            return 1;
        }
        alarm(0);
    }
    printf("linux_crash_writers: PASS %d rounds\n", rounds);
    return 0;
}
