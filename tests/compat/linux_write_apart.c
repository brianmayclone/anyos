/* Several threads fill one file, each its own part through its own descriptor,
 * as programs do that download a file in parts. What one has written must not
 * become zeros when another writes behind the end of the file. */
#define _GNU_SOURCE
#include <fcntl.h>
#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

enum { WRITERS = 4, PARTS = 48, PART = 256 << 10, PIECE = 8 << 10, ROUNDS = 12 };
static const char *name;
static int next, failed;

static unsigned char value(size_t at) { return (at / 512 * 7 + at / PIECE) % 251 + 1; }

static void *writer(void *arg) {
    unsigned char piece[PIECE];
    for (int part; (part = __atomic_fetch_add(&next, 1, __ATOMIC_SEQ_CST)) < PARTS;) {
        int fd = open(name, O_RDWR);
        if (fd < 0) return failed = 1, perror("open"), arg;
        for (size_t at = (size_t)part * PART; at < (size_t)(part + 1) * PART; at += PIECE) {
            for (size_t i = 0; i < PIECE; i++) piece[i] = value(at + i);
            if (lseek(fd, at, SEEK_SET) < 0 || write(fd, piece, PIECE) != PIECE) return failed = 1, perror("write"), arg;
        }
        close(fd);
    }
    return arg;
}

int main(int argc, char **argv) {
    name = argc > 1 ? argv[1] : "/var/tmp/write-apart";
    unsigned char *all = malloc(PARTS * PART);
    int zeros = 0, wrong = 0;
    for (int round = 0; round < ROUNDS; round++) {
        pthread_t threads[WRITERS];
        unlink(name);
        int fd = open(name, O_RDWR | O_CREAT, 0600);
        if (fd < 0) return perror("create"), 1;
        next = 0;
        for (int i = 0; i < WRITERS; i++) pthread_create(&threads[i], 0, writer, 0);
        for (int i = 0; i < WRITERS; i++) pthread_join(threads[i], 0);
        size_t have = 0;
        for (ssize_t n; have < PARTS * PART && (n = pread(fd, all + have, PARTS * PART - have, have)) > 0;) have += n;
        if (have != PARTS * PART) printf("round %d: %zu bytes instead of %d\n", round, have, PARTS * PART), failed = 1;
        for (size_t at = 0; at < have; at += 512) {
            if (all[at] == value(at)) continue;
            if (!all[at]) zeros++; else wrong++;
        }
        close(fd);
    }
    unlink(name);
    failed |= zeros || wrong;
    printf("%s: %d sectors of zeros, %d wrong\n", failed ? "WRITE_APART_FAILED" : "WRITE_APART_OK", zeros, wrong);
    return failed;
}
