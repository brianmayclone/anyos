/* Private file mappings whose pages load on first access: contents, the
 * kernel as the first reader, protection, partial unmaps, moves, fork and
 * threads. */
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <pthread.h>
#include <signal.h>
#include <setjmp.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/wait.h>
#include <unistd.h>

enum { PAGE = 4096, PAGES = 700, SIZE = PAGES * PAGE - 1000 };

#define CHECK(c) do { errno = 0; if (!(c)) { \
    printf("linux_lazy_map: FAIL line %d: %s (%s)\n", __LINE__, #c, strerror(errno)); fflush(stdout); _exit(1); } } while (0)

static sigjmp_buf back;
static void caught(int s) { siglongjmp(back, s); }
static uint32_t word(size_t i) { return i * 2654435761u ^ 0x5a5a; }
static uint32_t *data;

static int right(const char *map, size_t from, size_t to) {
    for (size_t at = from; at < to; at += 4)
        if (*(const uint32_t *)(map + at - from) != word(at / 4)) return printf("byte %zu\n", at), 0;
    return 1;
}
static int faults(const char *p, int write) {
    int s = sigsetjmp(back, 1);
    if (s) return s;
    if (write) *(volatile char *)p = 1; else (void)*(volatile char *)p;
    return 0;
}
static char *map(int fd, size_t len, int prot, off_t at) {
    char *m = mmap(NULL, len, prot, MAP_PRIVATE, fd, at);
    CHECK(m != MAP_FAILED);
    return m;
}
static char *shared;
static void *reader(void *arg) {
    for (int round = 0; round < PAGES; round++) {
        size_t page = (round * 37 + (size_t)arg * 5) % (PAGES - 1);
        if (!right(shared + page * PAGE, page * PAGE, page * PAGE + PAGE)) return (void *)1;
    }
    return NULL;
}

int main(void) {
    char dir[] = "/var/tmp/lazy-XXXXXX", got[64];
    CHECK(mkdtemp(dir) && !chdir(dir));
    data = malloc(PAGES * PAGE);
    for (size_t i = 0; i < PAGES * PAGE / 4; i++) data[i] = word(i);
    int fd = open("file", O_CREAT | O_RDWR, 0644);
    CHECK(fd >= 0 && write(fd, data, SIZE) == SIZE && !fsync(fd) && !close(fd));
    CHECK((fd = open("file", O_RDONLY)) >= 0);
    signal(SIGSEGV, caught);
    signal(SIGBUS, caught);

    /* Contents, backwards, and zeros after the end. */
    char *m = map(fd, SIZE, PROT_READ, 0);
    for (int p = PAGES - 2; p >= 0; p -= 3) CHECK(right(m + p * PAGE, p * PAGE, (p + 1) * PAGE));
    CHECK(right(m, 0, SIZE & ~3));
    for (int i = SIZE; i < PAGES * PAGE; i++) CHECK(!m[i]);
    CHECK(faults(m, 1) == SIGSEGV);
    CHECK(!munmap(m, SIZE) && faults(m, 0) == SIGSEGV);

    /* An offset, and the kernel as the first to read or write a page. */
    m = map(fd, 40 * PAGE, PROT_READ | PROT_WRITE, 100 * PAGE);
    int p[2];
    CHECK(!pipe(p) && write(p[1], m + 20 * PAGE - 8, 16) == 16 && read(p[0], got, 64) == 16);
    CHECK(!memcmp(got, (char *)data + 120 * PAGE - 8, 16));
    CHECK(pread(fd, m + 30 * PAGE + 5, 3, 0) == 3 && !memcmp(m + 30 * PAGE + 5, data, 3));
    CHECK(right(m + 30 * PAGE + 8, 130 * PAGE + 8, 131 * PAGE));
    int out = open("out", O_CREAT | O_RDWR, 0644);
    CHECK(out >= 0 && write(out, m + 2 * PAGE, 8 * PAGE) == 8 * PAGE && !fsync(out));
    char *copy = malloc(8 * PAGE);
    CHECK(pread(out, copy, 8 * PAGE, 0) == 8 * PAGE && !memcmp(copy, (char *)data + 102 * PAGE, 8 * PAGE));
    /* A path that lies in such a page. */
    int names = open("names", O_CREAT | O_RDWR, 0644);
    CHECK(names >= 0 && write(names, "file", 5) == 5 && !close(names) && (names = open("names", O_RDONLY)) >= 0);
    char *name = map(names, PAGE, PROT_READ, 0);
    CHECK(!access(name, R_OK));

    /* Writes stay private, also between parent and child. */
    m[0] = 'x';
    CHECK(pread(fd, got, 1, 100 * PAGE) == 1 && got[0] == *((char *)data + 100 * PAGE));
    pid_t child = fork();
    CHECK(child >= 0);
    if (!child) {
        CHECK(m[0] == 'x' && right(m + 35 * PAGE, 135 * PAGE, 136 * PAGE));
        m[36 * PAGE] = 'y';
        _exit(0);
    }
    int status;
    CHECK(waitpid(child, &status, 0) == child && !status);
    CHECK(right(m + 36 * PAGE, 136 * PAGE, 137 * PAGE));
    CHECK(!munmap(m, 40 * PAGE));

    /* Protection of pages that nobody has touched, and holes. */
    m = map(fd, 200 * PAGE, PROT_READ, 0);
    CHECK(!mprotect(m + 50 * PAGE, 50 * PAGE, PROT_NONE) && faults(m + 60 * PAGE, 0) == SIGSEGV);
    CHECK(!mprotect(m + 50 * PAGE, 50 * PAGE, PROT_READ | PROT_WRITE) && !faults(m + 60 * PAGE, 1));
    CHECK(m[60 * PAGE] == 1 && right(m + 60 * PAGE + 4, 60 * PAGE + 4, 100 * PAGE));
    CHECK(faults(m + 101 * PAGE, 1) == SIGSEGV);
    CHECK(!munmap(m + 120 * PAGE, 10 * PAGE) && faults(m + 125 * PAGE, 0) == SIGSEGV);
    CHECK(right(m + 119 * PAGE, 119 * PAGE, 120 * PAGE) && right(m + 130 * PAGE, 130 * PAGE, 200 * PAGE));
    char *blank = mmap(m + 10 * PAGE, 3 * PAGE, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS | MAP_FIXED, -1, 0);
    CHECK(blank == m + 10 * PAGE && !blank[0] && !blank[3 * PAGE - 1] && right(m + 13 * PAGE, 13 * PAGE, 20 * PAGE));
    CHECK(!munmap(m, 200 * PAGE));

    /* Moves, locks and the resident set. */
    m = map(fd, 64 * PAGE, PROT_READ | PROT_WRITE, 0);
    unsigned char in[64];
    CHECK(!mincore(m, 64 * PAGE, in));
    CHECK(!mlock(m, 4 * PAGE) && !mincore(m, 4 * PAGE, in) && (in[0] & in[3] & 1) && !munlock(m, 4 * PAGE));
    m = mremap(m, 64 * PAGE, 80 * PAGE, MREMAP_MAYMOVE);
    CHECK(m != MAP_FAILED && right(m, 0, 64 * PAGE));
    CHECK(!munmap(m, 80 * PAGE));

    m = map(fd, SIZE, PROT_READ, 0);

    /* Several threads, the file closed and removed. */
    shared = m;
    CHECK(!close(fd) && !unlink("file"));
    pthread_t t[6];
    for (size_t i = 0; i < 6; i++) CHECK(!pthread_create(&t[i], NULL, reader, (void *)i));
    for (size_t i = 0; i < 6; i++) { void *bad; CHECK(!pthread_join(t[i], &bad) && !bad); }
    CHECK(!munmap(m, SIZE));

    /* A file that was cut off after mapping. */
    CHECK((fd = open("cut", O_CREAT | O_RDWR, 0644)) >= 0 && write(fd, data, 64 * PAGE) == 64 * PAGE && !fsync(fd) && !close(fd));
    CHECK((fd = open("cut", O_RDONLY)) >= 0);
    m = map(fd, 64 * PAGE, PROT_READ, 0);
    CHECK(!truncate("cut", PAGE) && right(m, 0, PAGE));
    int s = faults(m + 40 * PAGE, 0);
    printf("linux_lazy_map: access after the new end: signal %d\n", s);
    CHECK(s == SIGBUS);
    CHECK(write(p[1], m + 41 * PAGE, 8) == (s ? -1 : 8));
    CHECK(!unlink("cut") && !unlink("out") && !unlink("names") && !chdir("/") && !rmdir(dir));
    puts("linux_lazy_map: PASS");
    return 0;
}
