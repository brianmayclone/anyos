// SPDX-License-Identifier: MIT
// Memory that a program with several threads gives back is free at once,
// reads as zeros and stays intact in a child of fork.
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <pthread.h>
#include <stdio.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/wait.h>
#include <unistd.h>

#define CHECK(x) do { if (!(x)) { printf("linux_dontneed: FAIL line %d: %s (%s)\n", __LINE__, #x, strerror(errno)); return 1; } } while (0)
#define PAGE 4096
#define THREADS 4
#define PAGES 600
#ifndef MADV_FREE
#define MADV_FREE 8
#endif

static volatile int stop;
static char *area;

static int resident(char *p, int pages) {
    unsigned char v[4096];
    int n = 0;
    if (mincore(p, (size_t)pages * PAGE, v)) return -1;
    for (int i = 0; i < pages; i++) n += v[i] & 1;
    return n;
}

static void *wait_there(void *unused) {
    while (!stop) usleep(1000);
    return unused;
}

// Every thread fills, checks and gives back its own pages, also through reads
// of the kernel. A frame that somebody still reaches shows up as a wrong byte.
static void *churn(void *number) {
    long me = (long)number;
    char *mine = area + me * PAGES * PAGE, block[PAGE];
    int pipes[2];
    if (pipe(pipes)) return "pipe";
    for (int round = 0; round < 60; round++) {
        char mark = (char)(1 + me * 60 + round);
        for (int i = 0; i < PAGES; i++) memset(mine + i * PAGE, mark, PAGE);
        memset(block, mark ^ 0x55, sizeof block);
        for (int i = 0; i < PAGES; i += 37) {
            if (write(pipes[1], block, PAGE) != PAGE || read(pipes[0], mine + i * PAGE, PAGE) != PAGE) return "copy";
        }
        for (int i = 0; i < PAGES * PAGE; i += 61) {
            if (mine[i] != (i / PAGE % 37 ? mark : (char)(mark ^ 0x55))) return "content";
        }
        if (madvise(mine, PAGES * PAGE, round & 1 ? MADV_FREE : MADV_DONTNEED)) return "madvise";
        // After MADV_FREE a page may still have its contents.
        for (int i = 0; i < PAGES; i += 5) {
            char now = mine[i * PAGE + round], old = i % 37 ? mark : (char)(mark ^ 0x55);
            if (now && !(round & 1 && now == old)) return "zero";
        }
    }
    close(pipes[0]);
    close(pipes[1]);
    return NULL;
}

// Pages that some threads fill, by themselves and through the kernel, while
// another one gives them back. Each byte is the mark of a writer or zero. A
// write that lands in a frame after its release would hit the pages that the
// `churn` threads check at the same time.
#define SHARED 256
static char *shared;
static volatile int enough;

static void *fill(void *number) {
    char mark = (char)(0xe0 + (long)number), block[PAGE];
    int zero = -1, pipes[2];
    memset(block, mark, sizeof block);
    if (pipe(pipes) || (zero = open("/dev/zero", O_RDONLY)) < 0) return "open";
    for (unsigned n = (unsigned)mark; !enough; n = n * 1103515245 + 12345) {
        char *page = shared + (n >> 16) % SHARED * PAGE;
        memset(page, mark, PAGE);
        if (write(pipes[1], block, PAGE) != PAGE || read(pipes[0], page, PAGE) != PAGE) return "copy";
        if (read(zero, page + 64, 512) != 512) return "zero device";
        // The kernel reads pages that vanish.
        if (write(pipes[1], page, PAGE) != PAGE || read(pipes[0], block, PAGE) != PAGE) return "copy back";
        for (int i = 0; i < PAGE; i++) if (block[i] && (unsigned char)block[i] < 0xe0) return "foreign byte";
        memset(block, mark, sizeof block);
    }
    close(zero); close(pipes[0]); close(pipes[1]);
    return NULL;
}
static void *give_back(void *unused) {
    (void)unused;
    for (unsigned n = 1; !enough; n = n * 1103515245 + 12345) {
        unsigned first = (n >> 16) % SHARED, count = 1 + (n >> 8) % 32;
        if (first + count > SHARED) count = SHARED - first;
        if (madvise(shared + first * PAGE, count * PAGE, n & 64 ? MADV_FREE : MADV_DONTNEED)) return "madvise";
    }
    return NULL;
}

int main(void) {
    pthread_t other, t[THREADS];
    CHECK(pthread_create(&other, NULL, wait_there, NULL) == 0);
    char *p = mmap(NULL, 1024 * PAGE, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
    CHECK(p != MAP_FAILED);
    for (int again = 0; again < 2; again++) {
        memset(p, 7, 1024 * PAGE);
        CHECK(resident(p, 1024) == 1024);
        CHECK(madvise(p + PAGE, 1022 * PAGE, MADV_DONTNEED) == 0);
        CHECK(resident(p, 1024) == 2);
        CHECK(p[0] == 7 && p[1023 * PAGE] == 7 && p[PAGE] == 0 && p[500 * PAGE + 9] == 0);
    }
    // The child keeps what the parent gives back, and the other way round.
    memset(p, 9, 64 * PAGE);
    int go[2], done[2];
    CHECK(pipe(go) == 0 && pipe(done) == 0);
    pid_t child = fork();
    CHECK(child >= 0);
    char c = 0;
    if (!child) {
        if (read(go[0], &c, 1) != 1) _exit(1);
        for (int i = 0; i < 64 * PAGE; i += 97) if (p[i] != 9) _exit(2);
        if (madvise(p, 32 * PAGE, MADV_DONTNEED) || p[5]) _exit(3);
        _exit(0);
    }
    CHECK(madvise(p, 16 * PAGE, MADV_DONTNEED) == 0 && p[3] == 0);
    memset(p, 4, 8 * PAGE);
    CHECK(write(go[1], &c, 1) == 1);
    int status;
    CHECK(waitpid(child, &status, 0) == child && status == 0);
    CHECK(p[3] == 4 && p[8 * PAGE] == 0 && p[20 * PAGE] == 9);
    // Pages without access as well, and nothing outside of a mapping.
    CHECK(mprotect(p, 16 * PAGE, PROT_NONE) == 0 && madvise(p, 16 * PAGE, MADV_DONTNEED) == 0);
    CHECK(mprotect(p, 16 * PAGE, PROT_READ | PROT_WRITE) == 0 && p[3] == 0);
    CHECK(munmap(p + 32 * PAGE, 8 * PAGE) == 0);
    CHECK(madvise(p + 30 * PAGE, 8 * PAGE, MADV_DONTNEED) == -1 && errno == ENOMEM);
    CHECK(madvise(p + 1, PAGE, MADV_DONTNEED) == -1 && errno == EINVAL);

    area = mmap(NULL, (size_t)THREADS * PAGES * PAGE, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
    CHECK(area != MAP_FAILED);
    shared = mmap(NULL, SHARED * PAGE, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
    CHECK(shared != MAP_FAILED);
    pthread_t race[4];
    for (long i = 0; i < 4; i++) CHECK(pthread_create(&race[i], NULL, i < 2 ? fill : give_back, (void *)i) == 0);
    for (long i = 0; i < THREADS; i++) CHECK(pthread_create(&t[i], NULL, churn, (void *)i) == 0);
    for (int i = 0; i < THREADS; i++) {
        void *problem;
        CHECK(pthread_join(t[i], &problem) == 0);
        if (problem) { printf("linux_dontneed: FAIL thread %d: %s\n", i, (char *)problem); return 1; }
    }
    enough = 1;
    for (int i = 0; i < 4; i++) {
        void *problem;
        CHECK(pthread_join(race[i], &problem) == 0);
        if (problem) { printf("linux_dontneed: FAIL race %d: %s\n", i, (char *)problem); return 1; }
    }
    stop = 1;
    CHECK(pthread_join(other, NULL) == 0);
    puts("linux_dontneed: PASS");
    return 0;
}
