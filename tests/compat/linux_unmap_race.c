// SPDX-License-Identifier: MIT
// Memory that one thread unmaps while others touch it is gone afterwards: no
// page may stay behind, and a new mapping there starts with zeros.
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <pthread.h>
#include <setjmp.h>
#include <signal.h>
#include <stdio.h>
#include <string.h>
#include <sys/mman.h>
#include <unistd.h>

#define CHECK(x) do { if (!(x)) { printf("linux_unmap_race: FAIL line %d round %d kind %d: %s (%s)\n", __LINE__, round, kind, #x, strerror(errno)); return 1; } } while (0)
#define PAGE 4096
#define SIZE (4 << 20)
#define THREADS 3
#define ROUNDS 150

static __thread sigjmp_buf back;
static char *volatile area;

static void fault(int sig) { (void)sig; siglongjmp(back, 1); }

// Touch every page again and again until the memory is gone.
static void *touch(void *kind) {
    if (sigsetjmp(back, 1)) return 0;
    for (unsigned i = 0;; i += 37) {
        volatile char *p = area + (size_t)(i % (SIZE / PAGE)) * PAGE;
        if (*(int *)kind == 2) (void)*p; else *p = 7;
    }
}

// The same through the kernel, which may refuse but not end the program.
static void *transfer(void *arg) {
    int *files = arg;
    for (unsigned i = 0;; i += 37) {
        char *p = area + (size_t)(i % (SIZE / PAGE - 16)) * PAGE;
        ssize_t n = i & 1 ? pread(files[0], p, 16 * PAGE, 0) : pwrite(files[1], p, 16 * PAGE, 0);
        if (n < 0) return (void *)(long)errno;
    }
}

// The kernel refuses to read what is not there, without a signal.
static int left_behind(char *p, int out, int in) {
    int found = 0;
    for (int i = 0; i < SIZE / PAGE; i++) {
        char c;
        if (write(out, p + (size_t)i * PAGE, 1) == 1) found += read(in, &c, 1) == 1;
    }
    return found;
}

int main(int argc, char **argv) {
    struct sigaction action = { .sa_handler = fault, .sa_flags = SA_NODEFER };
    int round = 0, kind = 0;
    sigaction(SIGSEGV, &action, 0);
    sigaction(SIGBUS, &action, 0);
    int file = open(argc > 1 ? argv[1] : argv[0], O_RDONLY);
    CHECK(file >= 0);
    int ends[2];
    CHECK(!pipe(ends));
    // 0: anonymous memory, 1: filled before, 2: pages of a private file
    for (kind = 0; kind < 3; kind++) {
        for (round = 0; round < ROUNDS; round++) {
            char *p = kind == 2 ? mmap(0, SIZE, PROT_READ, MAP_PRIVATE, file, 0)
                                : mmap(0, SIZE, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
            CHECK(p != MAP_FAILED);
            if (kind == 1) memset(p, 1, SIZE);
            area = p;
            pthread_t t[THREADS];
            for (int i = 0; i < THREADS; i++) CHECK(!pthread_create(&t[i], 0, touch, &kind));
            usleep(100 + round % 7 * 300);
            CHECK(!munmap(p, SIZE));
            int found = left_behind(p, ends[1], ends[0]);
            CHECK(found == 0);
            for (int i = 0; i < THREADS; i++) pthread_join(t[i], 0);
            char *q = mmap(p, SIZE, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS | MAP_FIXED, -1, 0);
            CHECK(q == p);
            for (int i = 0; i < SIZE; i += PAGE) CHECK(q[i] == 0);
            CHECK(!munmap(q, SIZE));
        }
    }
    // Large copies of the kernel while the memory goes away
    int files[2] = { file, open("/tmp/linux_unmap_race.out", O_RDWR | O_CREAT | O_TRUNC, 0600) };
    CHECK(files[1] >= 0);
    signal(SIGSEGV, SIG_DFL);
    for (round = 0; round < ROUNDS; round++) {
        char *p = mmap(0, SIZE, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
        CHECK(p != MAP_FAILED);
        area = p;
        pthread_t t[THREADS];
        for (int i = 0; i < THREADS; i++) CHECK(!pthread_create(&t[i], 0, transfer, files));
        usleep(100 + round % 7 * 300);
        CHECK(!munmap(p, SIZE));
        for (int i = 0; i < THREADS; i++) {
            void *error;
            pthread_join(t[i], &error);
            errno = (int)(long)error;
            CHECK(errno == EFAULT);
        }
    }
    unlink("/tmp/linux_unmap_race.out");
    puts("linux_unmap_race: PASS");
    return 0;
}
