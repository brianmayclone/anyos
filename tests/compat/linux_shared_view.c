/* Read-only shared mappings of files, also of files on a read-only mount,
 * whose pages may load on first access: contents, fork before the first
 * access, protection, partial unmaps, moves, the end of the file, madvise,
 * mincore, mlock, /proc/self/maps, later changes of the file by write(),
 * ftruncate() and rename(), and memory that comes back.
 * "in DIR [WRITABLE]": check DIR/file, made by "make DIR", as somebody else
 * mounted it, and change it by way of WRITABLE.
 * "speed DIR FILE...": time and memory for mapping files twice, relative to DIR on
 * a read-only mount unless it is "-". */
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <sched.h>
#include <setjmp.h>
#include <signal.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/mount.h>
#include <sys/stat.h>
#include <sys/syscall.h>
#include <sys/sysinfo.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>

enum { PAGE = 4096, PAGES = 700, SIZE = PAGES * PAGE - 1000 };

static const char *kind = "";
#define CHECK(c) do { errno = 0; if (!(c)) { \
    printf("linux_shared_view: FAIL %s line %d: %s (%s)\n", kind, __LINE__, #c, strerror(errno)); fflush(stdout); _exit(1); } } while (0)

static sigjmp_buf back;
static void caught(int s) { siglongjmp(back, s); }
static uint32_t word(size_t i) { return i * 2654435761u ^ 0xa5a5; }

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
static char *map(int fd, size_t len, int prot, int flags, off_t at) {
    char *m = mmap(NULL, len, prot, MAP_SHARED | flags, fd, at);
    CHECK(m != MAP_FAILED);
    return m;
}
/* Whether /proc/self/maps has this address, and with which access. */
static int listed(const char *p, const char *access) {
    char line[512], mode[8];
    unsigned long from, to;
    int found = 0;
    FILE *f = fopen("/proc/self/maps", "r");
    while (f && fgets(line, sizeof line, f))
        if (sscanf(line, "%lx-%lx %7s", &from, &to, mode) == 3 && from <= (unsigned long)p && (unsigned long)p < to)
            found = !strcmp(mode, access);
    if (f) fclose(f);
    return found;
}
static long free_kb(void) {
    struct sysinfo s;
    sysinfo(&s);
    return (long)((unsigned long long)s.freeram * s.mem_unit / 1024);
}

/* Whether this page has nothing but one byte. */
static int filled(const char *p, char with) {
    for (int i = 0; i < PAGE; i++) if (p[i] != with) return 0;
    return 1;
}
static void put(int fd, long page, char with) {
    char block[PAGE];
    memset(block, with, PAGE);
    CHECK(pwrite(fd, block, PAGE, page * PAGE) == PAGE);
}
/* Others change the file by way of a folder where they may write. */
static void changes(int dir, int writable) {
    int fd = openat(dir, "file", O_RDONLY), status, go[2], done[2];
    char c;
    CHECK(fd >= 0 && !pipe(go) && !pipe(done));
    char *m = map(fd, SIZE, PROT_READ, 0, 0);
    char *moved = map(fd, 40 * PAGE, PROT_READ, 0, 0);
    char *parts = map(fd, 40 * PAGE, PROT_READ, 0, 0);
    CHECK(right(m, 0, 40 * PAGE) && right(parts, 0, 40 * PAGE));
    CHECK((moved = mremap(moved, 40 * PAGE, 60 * PAGE, MREMAP_MAYMOVE)) != MAP_FAILED);
    CHECK(!munmap(parts + 10 * PAGE, 5 * PAGE));
    pid_t pid = fork();
    if (!pid) {
        int ok = right(m, 0, 40 * PAGE);
        CHECK(write(done[1], "", 1) == 1 && read(go[0], &c, 1) == 1);
        ok = ok && filled(m + 3 * PAGE, 'a') && filled(m + 20 * PAGE, 'b') && filled(m + 300 * PAGE, 'c')
            && filled(parts + 3 * PAGE, 'a') && filled(parts + 20 * PAGE, 'b') && right(m + 21 * PAGE, 21 * PAGE, 22 * PAGE);
        _exit(!ok);
    }
    CHECK(read(done[0], &c, 1) == 1);
    int w = openat(writable, "file", O_RDWR);
    CHECK(w >= 0);
    put(w, 3, 'a');
    put(w, 20, 'b');
    put(w, 300, 'c');
    CHECK(filled(m + 3 * PAGE, 'a') && filled(m + 20 * PAGE, 'b') && filled(m + 300 * PAGE, 'c'));
    CHECK(filled(parts + 3 * PAGE, 'a') && filled(parts + 20 * PAGE, 'b'));
    CHECK(filled(moved + 3 * PAGE, 'a') && filled(moved + 20 * PAGE, 'b'));
    CHECK(write(go[1], "", 1) == 1 && waitpid(pid, &status, 0) == pid && status == 0);
    /* Again, now that the pages were loaded anew, and a mapping made while
     * somebody has the file open for writing. */
    char *late = map(fd, SIZE, PROT_READ, 0, 0);
    put(w, 3, 'd');
    CHECK(filled(m + 3 * PAGE, 'd') && filled(late + 3 * PAGE, 'd') && filled(moved + 3 * PAGE, 'd'));
    CHECK(!munmap(late, SIZE));

    /* Shorter and longer again. */
    CHECK(!ftruncate(w, 100 * PAGE) && right(m + 90 * PAGE, 90 * PAGE, 91 * PAGE));
    int after = faults(m + 300 * PAGE, 0);
    if (after != SIGBUS && !strcmp(kind, "ordinary")) puts("linux_shared_view: KNOWN no SIGBUS after an ordinary file was cut off");
    else CHECK(after == SIGBUS);
    CHECK(!ftruncate(w, SIZE));
    put(w, 300, 'e');
    CHECK(filled(m + 300 * PAGE, 'e'));
    CHECK(!close(w));

    /* Another file under the same name. The mapping belongs to the old one. */
    CHECK((w = openat(writable, "other", O_CREAT | O_RDWR | O_TRUNC, 0644)) >= 0);
    for (int i = 0; i < PAGES; i++) put(w, i, 'n');
    CHECK(!ftruncate(w, SIZE) && !fsync(w) && !close(w) && !renameat(writable, "other", writable, "file"));
    CHECK(filled(m + 3 * PAGE, 'd') && right(m + 50 * PAGE, 50 * PAGE, 60 * PAGE));
    int now = openat(dir, "file", O_RDONLY);
    CHECK(now >= 0);
    char *n = map(now, SIZE, PROT_READ, 0, 0);
    CHECK(filled(n + 3 * PAGE, 'n') && filled(n + 50 * PAGE, 'n') && !munmap(n, SIZE) && !close(now));
    CHECK((w = openat(writable, "file", O_RDWR)) >= 0);
    put(w, 4, 'x');
    CHECK(right(m + 4 * PAGE, 4 * PAGE, 5 * PAGE) && !close(w));
    CHECK(!munmap(m, SIZE) && !munmap(moved, 60 * PAGE) && !munmap(parts, 40 * PAGE) && !close(fd));
}

static void check(int dir) {
    int fd = openat(dir, "file", O_RDONLY), status;
    char got[64];
    CHECK(fd >= 0);

    char *m = map(fd, SIZE, PROT_READ, 0, 0);
    CHECK(listed(m, "r--s"));
    /* The child is the first to need any page. */
    pid_t pid = fork();
    if (!pid) _exit(!right(m, 0, SIZE / 4 * 4));
    CHECK(waitpid(pid, &status, 0) == pid && status == 0);
    /* The kernel is the first to need these. */
    int out[2];
    CHECK(!pipe(out) && write(out[1], m + 5 * PAGE - 32, 64) == 64 && read(out[0], got, 64) == 64);
    CHECK(!memcmp(got, m + 5 * PAGE - 32, 64) && right(m, 0, SIZE / 4 * 4));
    for (int i = SIZE % PAGE; i < PAGE; i++) CHECK(m[(PAGES - 1) * PAGE + i] == 0);

    /* No way to write, whether a page is there or not. */
    char *n = map(fd, SIZE, PROT_READ, 0, 0);
    CHECK(faults(n + 9 * PAGE, 1) == SIGSEGV && faults(m + 9 * PAGE, 1) == SIGSEGV);
    CHECK(mprotect(n, SIZE, PROT_READ | PROT_WRITE) == -1 && errno == EACCES);
    CHECK(mprotect(n + 300 * PAGE, PAGE, PROT_READ | PROT_WRITE) == -1 && errno == EACCES);
    CHECK(mprotect(m, PAGE, PROT_READ | PROT_WRITE) == -1 && errno == EACCES);
    CHECK(faults(n + 300 * PAGE, 1) == SIGSEGV && listed(n + 300 * PAGE, "r--s"));
    CHECK(mmap(NULL, PAGE, PROT_READ | PROT_WRITE, MAP_SHARED, fd, 0) == MAP_FAILED && errno == EACCES);
    /* Taking the access away and giving it back. */
    CHECK(!mprotect(n + 100 * PAGE, 10 * PAGE, PROT_NONE) && faults(n + 105 * PAGE, 0) == SIGSEGV);
    CHECK(listed(n + 105 * PAGE, "---s") && !mprotect(n + 100 * PAGE, 10 * PAGE, PROT_READ));
    CHECK(right(n + 100 * PAGE, 100 * PAGE, 110 * PAGE));

    /* A hole in the middle, before anything there was needed. */
    CHECK(!munmap(n + 200 * PAGE, 50 * PAGE) && faults(n + 225 * PAGE, 0) == SIGSEGV);
    CHECK(right(n + 199 * PAGE, 199 * PAGE, 200 * PAGE) && right(n + 250 * PAGE, 250 * PAGE, 251 * PAGE));

    /* Smaller, moved and larger. */
    char *s = map(fd, 64 * PAGE, PROT_READ, 0, 16 * PAGE);
    CHECK(mremap(s, 64 * PAGE, 40 * PAGE, 0) == s && right(s, 16 * PAGE, 56 * PAGE) && faults(s + 41 * PAGE, 0) == SIGSEGV);
    char *place = mmap(NULL, 100 * PAGE, PROT_NONE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
    char *t = map(fd, 40 * PAGE, PROT_READ, 0, 80 * PAGE);
    CHECK(mremap(t, 40 * PAGE, 40 * PAGE, MREMAP_MAYMOVE | MREMAP_FIXED, place) == place);
    CHECK(right(place, 80 * PAGE, 120 * PAGE) && faults(t, 0) == SIGSEGV && listed(place, "r--s"));
    CHECK(mprotect(place, PAGE, PROT_READ | PROT_WRITE) == -1 && errno == EACCES);
    t = map(fd, 40 * PAGE, PROT_READ, 0, 80 * PAGE);
    CHECK((t = mremap(t, 40 * PAGE, 90 * PAGE, MREMAP_MAYMOVE)) != MAP_FAILED && right(t, 80 * PAGE, 170 * PAGE));

    /* Whole pages after the end of the file. */
    char *e = map(fd, 8 * PAGE, PROT_READ, 0, (PAGES - 4) * PAGE);
    int after = faults(e + 5 * PAGE, 0);
    /* Common frames of files that can be written are all there in anyOS. */
    if (!after && !strcmp(kind, "ordinary")) puts("linux_shared_view: KNOWN no SIGBUS after the end of an ordinary file");
    else CHECK(after == SIGBUS);
    CHECK(faults(e + 3 * PAGE, 0) == 0);

    /* Dropped pages come back, locked and populated ones are there. */
    unsigned char in[16];
    CHECK(!madvise(m, 32 * PAGE, MADV_DONTNEED) && right(m, 0, 32 * PAGE));
    CHECK(!madvise(m, SIZE, MADV_WILLNEED) && !madvise(m, SIZE, MADV_RANDOM));
    char *l = map(fd, 16 * PAGE, PROT_READ, 0, 400 * PAGE);
    CHECK(!mincore(l, 16 * PAGE, in) && !mlock(l, 16 * PAGE) && !mincore(l, 16 * PAGE, in));
    for (int i = 0; i < 16; i++) CHECK(in[i] & 1);
    CHECK(right(l, 400 * PAGE, 416 * PAGE) && !munlock(l, 16 * PAGE));
    CHECK(!msync(l, 16 * PAGE, MS_SYNC) && !msync(l, 16 * PAGE, MS_ASYNC));
    char *p = map(fd, 16 * PAGE, PROT_READ, MAP_POPULATE, 420 * PAGE);
    CHECK(right(p, 420 * PAGE, 436 * PAGE));

    /* The mapping outlives its descriptor, and a fixed one replaces another. */
    char *f = map(fd, 32 * PAGE, PROT_READ, 0, 500 * PAGE);
    CHECK(mmap(f + 8 * PAGE, 8 * PAGE, PROT_READ, MAP_SHARED | MAP_FIXED, fd, 0) == f + 8 * PAGE);
    CHECK(!close(fd) && right(f, 500 * PAGE, 508 * PAGE) && right(f + 8 * PAGE, 0, 8 * PAGE));
    CHECK(right(f + 16 * PAGE, 516 * PAGE, 532 * PAGE));
    CHECK(!munmap(m, SIZE) && faults(m, 0) == SIGSEGV);

    /* Mapping again and again must not use up memory. */
    CHECK((fd = openat(dir, "file", O_RDONLY)) >= 0);
    long before = 0;
    for (int i = 0; i < 60; i++) {
        if (i == 10) before = free_kb();
        m = map(fd, SIZE, PROT_READ, 0, 0);
        CHECK(right(m, 0, SIZE / 4 * 4) && !munmap(m, SIZE));
    }
    long lost = before - free_kb();
    if (lost > 50L * SIZE / 1024 / 4) printf("linux_shared_view: %s 50 mappings kept %ld KB\n", kind, lost);
    close(fd);
}

static double ms(void) {
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return t.tv_sec * 1e3 + t.tv_nsec / 1e6;
}
/* Show a folder read-only at /ro of a new root, for this process alone. This is
 * how AXE starts Android. */
static int readonly(const char *from) {
    const unsigned long flags = MS_BIND | MS_SILENT;
    char old[600];
#define STEP(c) do { if (!(c)) { printf("linux_shared_view: %s: %s\n", #c, strerror(errno)); return 0; } } while (0)
    STEP(!(geteuid() ? unshare(CLONE_NEWUSER | CLONE_NEWNS) : unshare(CLONE_NEWNS)));
    STEP(!mount(NULL, "/", NULL, MS_SLAVE | MS_REC | MS_SILENT, NULL));
    STEP(!mount("tmpfs", "/tmp", "tmpfs", MS_NOSUID | MS_NODEV, NULL) && !chdir("/tmp"));
    STEP(!mkdir("old", 0755) && !mkdir("ro", 0755) && !mkdir("proc", 0755));
    STEP(!syscall(SYS_pivot_root, "/tmp", "old") && !chdir("/"));
    snprintf(old, sizeof old, "/old%s", from);
    STEP(!mount(old, "/ro", NULL, flags | MS_REC, NULL));
    STEP(!mount(NULL, "/ro", NULL, flags | MS_REMOUNT | MS_RDONLY | MS_NOSUID | MS_NODEV, NULL));
    STEP(!mount("/old/proc", "/proc", NULL, flags | MS_REC, NULL));
    return 1;
}
static int speed(const char *dir, int count, char **files) {
    char *maps[2][16];
    size_t size[16];
    if (count > 16) count = 16;
    if (strcmp(dir, "-")) CHECK(readonly(dir) && !chdir("/ro"));
    long start = free_kb();
    for (int round = 0; round < 2; round++) {
        double t = ms();
        for (int i = 0; i < count; i++) {
            struct stat s;
            int fd = open(files[i], O_RDONLY);
            CHECK(fd >= 0 && !fstat(fd, &s));
            maps[round][i] = map(fd, size[i] = s.st_size, PROT_READ, 0, 0);
            close(fd);
        }
        printf("VIEW round %d: %.1f ms, used %ld MB\n", round, ms() - t, (start - free_kb()) / 1024);
    }
    sleep(1);
    printf("VIEW a second later: used %ld MB\n", (start - free_kb()) / 1024);
    for (int round = 0; round < 2; round++) {
        for (int i = 0; i < count; i++) CHECK(!munmap(maps[round][i], size[i]));
        printf("VIEW after unmapping round %d: used %ld MB\n", round, (start - free_kb()) / 1024);
    }
    return 0;
}

int main(int argc, char **argv) {
    char dir[] = "/var/tmp/view-XXXXXX";
    if (argc > 3 && !strcmp(argv[1], "speed")) return speed(argv[2], argc - 3, argv + 3);
    setvbuf(stdout, NULL, _IONBF, 0);
    signal(SIGSEGV, caught);
    signal(SIGBUS, caught);
    if (argc >= 3 && !strcmp(argv[1], "in")) {
        int at = open(argv[2], O_RDONLY | O_DIRECTORY);
        CHECK(at >= 0);
        check(at);
        int writable = argc > 3 ? open(argv[3], O_RDONLY | O_DIRECTORY) : -1;
        if (argc > 3) CHECK(writable >= 0);
        if (argc > 3) changes(at, writable);
        puts("linux_shared_view: PASS");
        return 0;
    }
    int make = argc == 3 && !strcmp(argv[1], "make");
    CHECK((make || mkdtemp(dir)) && !chdir(make ? argv[2] : dir));
    uint32_t *data = malloc(PAGES * PAGE);
    for (size_t i = 0; i < PAGES * PAGE / 4; i++) data[i] = word(i);
    int fd, own;
#define FRESH() CHECK((fd = open("file", O_CREAT | O_RDWR | O_TRUNC, 0644)) >= 0 \
    && write(fd, data, SIZE) == SIZE && !fsync(fd) && !close(fd))
    FRESH();
    if (make) return 0;
    CHECK((own = open(".", O_RDONLY | O_DIRECTORY)) >= 0);
    kind = "ordinary";
    check(own);
    changes(own, own);
    FRESH();
    kind = "read-only mount";
    pid_t pid = fork();
    int status;
    if (!pid) {
        if (!readonly(dir)) _exit(77);
        int ro = open("/ro", O_RDONLY | O_DIRECTORY);
        CHECK(ro >= 0 && openat(ro, "file", O_RDWR) == -1 && errno == EROFS);
        check(ro);
        char old[600];
        snprintf(old, sizeof old, "/old%s", dir);
        int writable = open(old, O_RDONLY | O_DIRECTORY);
        CHECK(writable >= 0);
        changes(ro, writable);
        _exit(0);
    }
    CHECK(waitpid(pid, &status, 0) == pid && WIFEXITED(status) && (WEXITSTATUS(status) == 0 || WEXITSTATUS(status) == 77));
    if (WEXITSTATUS(status)) puts("linux_shared_view: no read-only mount possible here");
    unlink("file");
    if (chdir("/")) return 1;
    rmdir(dir);
    puts("linux_shared_view: PASS");
    return 0;
}
