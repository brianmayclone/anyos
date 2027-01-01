/* Reserving space must neither take long nor stop other programs, and the
 * reserved part reads as zeros (#2283). Usage: linux_large_reserve [MiB], and
 * after a restart: linux_large_reserve kept */
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/stat.h>
#include <time.h>
#include <unistd.h>

static double now(void) {
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return t.tv_sec + t.tv_nsec / 1e9;
}

static volatile int stop;
static pthread_mutex_t lock = PTHREAD_MUTEX_INITIALIZER;
static double longest;
static long rounds;

/* What another program would notice: the longest wait for a small file in the
 * same folder. */
static void *neighbour(void *unused) {
    (void)unused;
    while (!stop) {
        double start = now();
        int fd = open("/var/tmp/reserve-neighbour", O_RDWR | O_CREAT, 0600);
        if (fd < 0 || write(fd, "x", 1) != 1) { perror("neighbour"); exit(1); }
        close(fd);
        unlink("/var/tmp/reserve-neighbour");
        double took = now() - start;
        pthread_mutex_lock(&lock);
        if (took > longest) longest = took;
        rounds++;
        pthread_mutex_unlock(&lock);
        usleep(2000);
    }
    return NULL;
}

static long rounds_now(void) {
    pthread_mutex_lock(&lock);
    long done = rounds;
    pthread_mutex_unlock(&lock);
    return done;
}

#define CHECK(x) do { if (!(x)) { printf("linux_large_reserve: FAIL line %d: %s (errno %d)\n", __LINE__, #x, errno); return 1; } } while (0)

static int zeros(int fd, off_t at) {
    static char buf[65536];
    memset(buf, 0x5a, sizeof buf);
    if (pread(fd, buf, sizeof buf, at) != sizeof buf) return 0;
    for (size_t i = 0; i < sizeof buf; i++) if (buf[i]) return 0;
    return 1;
}

/* The round of the neighbour that runs at the end counts, too. */
static void lap(const char *what) {
    static double last;
    static long before;
    double took = now() - last;
    long during = rounds_now() - before, end = rounds_now() + 1;
    while (rounds_now() < end) usleep(500);
    pthread_mutex_lock(&lock);
    if (what) printf("reserve %s %.2fs, neighbour waited up to %.2fs, %ld rounds\n", what, took, longest, during);
    fflush(stdout);
    longest = 0;
    before = rounds;
    pthread_mutex_unlock(&lock);
    last = now();
}

/* Several programs fill the reserved space at once, in whole pages and from
 * the end to the beginning, as a download does. */
enum { WRITERS = 4, PARTS = 512, PART = 16384 };
static int shared;

static void *writer(void *number) {
    long me = (long)number;
    char *part = malloc(PART);
    for (long i = PARTS - 1; i >= 0; i--) {
        if (i % WRITERS != me) continue;
        memset(part, 1 + i % 250, PART);
        /* Every eighth part stays a gap. */
        if (i % 8 != 5 && pwrite(shared, part, PART, i * PART) != PART) return "write";
    }
    free(part);
    return NULL;
}

static const char *fill_together(void) {
    static char part[PART];
    pthread_t threads[WRITERS];
    const char *wrong = NULL;
    void *result;
    shared = open("/var/tmp/reserve-shared.bin", O_RDWR | O_CREAT | O_TRUNC, 0600);
    if (shared < 0 || ftruncate(shared, (off_t)PARTS * PART)) return "reserve";
    for (long i = 0; i < WRITERS; i++) pthread_create(&threads[i], NULL, writer, (void *)i);
    for (int i = 0; i < WRITERS; i++) {
        pthread_join(threads[i], &result);
        if (result) wrong = result;
    }
    for (int again = 0; again < 2 && !wrong; again++) {
        for (long i = 0; i < PARTS && !wrong; i++) {
            const char want = i % 8 == 5 ? 0 : (char)(1 + i % 250);
            if (pread(shared, part, PART, i * PART) != PART) wrong = "read";
            for (int j = 0; j < PART && !wrong; j++) if (part[j] != want) wrong = "content";
        }
        if (fsync(shared) || close(shared)) return "close";
        shared = open("/var/tmp/reserve-shared.bin", O_RDWR);
        if (shared < 0) return "open again";
    }
    close(shared);
    unlink("/var/tmp/reserve-shared.bin");
    return wrong;
}

#define KEPT "/var/tmp/reserve-kept.bin"
enum { KEPT_SIZE = 64 << 20, KEPT_AT = 1 << 20 };

/* Nothing but zeros around the four written bytes, whatever the disk had there. */
static int kept(void) {
    static char buf[1 << 20];
    struct stat st;
    int fd = open(KEPT, O_RDONLY);
    CHECK(fd >= 0 && fstat(fd, &st) == 0 && st.st_size == KEPT_SIZE);
    for (off_t at = 0; at < KEPT_SIZE; at += sizeof buf) {
        CHECK(pread(fd, buf, sizeof buf, at) == sizeof buf);
        if (at == KEPT_AT) {
            CHECK(!memcmp(buf, "kept", 4));
            memset(buf, 0, 4);
        }
        for (size_t i = 0; i < sizeof buf; i++) CHECK(buf[i] == 0);
    }
    puts("linux_large_reserve: KEPT");
    return 0;
}

int main(int argc, char **argv) {
    if (argc > 1 && !strcmp(argv[1], "kept")) return kept();
    off_t size = (off_t)(argc > 1 ? atoi(argv[1]) : 1024) << 20;
    const char *path = "/var/tmp/reserve.bin";
    struct stat st;
    char text[8];
    pthread_t thread;
    /* A fresh Linux folder has no /var/tmp yet. */
    CHECK(mkdir("/var/tmp", 01777) == 0 || errno == EEXIST);
    /* Leave old content in clusters that the file gets next. */
    int fd = open(path, O_RDWR | O_CREAT | O_TRUNC, 0600);
    CHECK(fd >= 0);
    char *junk = malloc(1 << 20);
    memset(junk, 0xa5, 1 << 20);
    for (int i = 0; i < 64; i++) CHECK(write(fd, junk, 1 << 20) == 1 << 20);
    CHECK(fsync(fd) == 0 && ftruncate(fd, 0) == 0);
    pthread_create(&thread, NULL, neighbour, NULL);
    lap(NULL);
    CHECK(posix_fallocate(fd, 0, size) == 0);
    lap("fallocate");
    CHECK(fstat(fd, &st) == 0 && st.st_size == size);
    CHECK(zeros(fd, 0) && zeros(fd, 40 << 20) && zeros(fd, size / 2 + 5) && zeros(fd, size - 65536));
    CHECK(pwrite(fd, "begin", 5, 0) == 5);
    CHECK(pwrite(fd, "middle", 6, (300 << 20) + 5) == 6);
    lap("write at 300 MiB");
    CHECK(pread(fd, text, 6, (300 << 20) + 5) == 6 && !memcmp(text, "middle", 6));
    CHECK(zeros(fd, 1 << 20) && zeros(fd, (300 << 20) + 11) && zeros(fd, 299 << 20));
    char *map = mmap(NULL, 1 << 20, PROT_READ | PROT_WRITE, MAP_SHARED, fd, 400 << 20);
    CHECK(map != MAP_FAILED && map[0] == 0 && map[70000] == 0);
    map[70000] = 'm';
    CHECK(msync(map, 1 << 20, MS_SYNC) == 0 && munmap(map, 1 << 20) == 0);
    lap("map at 400 MiB");
    CHECK(pread(fd, text, 1, (400 << 20) + 70000) == 1 && text[0] == 'm');
    CHECK(fsync(fd) == 0 && close(fd) == 0);
    fd = open(path, O_RDWR);
    CHECK(fd >= 0 && pread(fd, text, 5, 0) == 5 && !memcmp(text, "begin", 5));
    CHECK(ftruncate(fd, 100 << 20) == 0 && ftruncate(fd, size) == 0);
    lap("ftruncate");
    CHECK(zeros(fd, (300 << 20) - 100) && zeros(fd, 400 << 20) && zeros(fd, 50 << 20));
    CHECK(unlink(path) == 0 && zeros(fd, 200 << 20) && close(fd) == 0);
    lap("unlink");
    fd = open(KEPT, O_RDWR | O_CREAT | O_TRUNC, 0600);
    CHECK(fd >= 0 && posix_fallocate(fd, 0, KEPT_SIZE) == 0 && pwrite(fd, "kept", 4, KEPT_AT) == 4);
    CHECK(fsync(fd) == 0 && close(fd) == 0);
    const char *wrong = fill_together();
    if (wrong) { printf("linux_large_reserve: FAIL together: %s\n", wrong); return 1; }
    lap("four writers");
    stop = 1;
    pthread_join(thread, NULL);
    puts("linux_large_reserve: PASS");
    return 0;
}
