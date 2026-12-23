/* Hard links share content, metadata, locks and one inode on disk. The last
 * name releases the space. "keep DIR" leaves files behind and "check DIR"
 * verifies them after a restart. "churn DIR" works until the machine stops,
 * and "check DIR" then accepts only complete results. */
#define _GNU_SOURCE
#include <dirent.h>
#include <errno.h>
#include <fcntl.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/file.h>
#include <sys/mman.h>
#include <sys/stat.h>
#include <sys/statvfs.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>

#define FAIL(...) do { printf("linux_hard_link: FAIL line %d: ", __LINE__); \
    printf(__VA_ARGS__); printf(" (%s)\n", strerror(errno)); exit(1); } while (0)
#define CHECK(c) do { errno = 0; if (!(c)) FAIL("%s", #c); } while (0)

static void put(const char *name, const char *text, int flags) {
    int fd = open(name, O_WRONLY | flags, 0640);
    CHECK(fd >= 0);
    CHECK(write(fd, text, strlen(text)) == (ssize_t)strlen(text));
    CHECK(close(fd) == 0);
}

static int has(const char *name, const char *text) {
    char buf[256] = {0};
    int fd = open(name, O_RDONLY);
    if (fd < 0) return 0;
    ssize_t n = read(fd, buf, sizeof buf - 1);
    close(fd);
    return n == (ssize_t)strlen(text) && !strcmp(buf, text);
}

static struct stat st(const char *name) {
    struct stat s;
    if (lstat(name, &s)) FAIL("stat %s", name);
    return s;
}

static void same(const char *a, const char *b, unsigned links) {
    struct stat x = st(a), y = st(b);
    CHECK(x.st_ino == y.st_ino && x.st_dev == y.st_dev);
    if (x.st_nlink != links || y.st_nlink != links)
        FAIL("%s %s: %u %u names, expected %u", a, b, (unsigned)x.st_nlink, (unsigned)y.st_nlink, links);
    CHECK(x.st_size == y.st_size && x.st_mode == y.st_mode && x.st_mtime == y.st_mtime);
    struct statx sx;
    CHECK(statx(AT_FDCWD, a, AT_SYMLINK_NOFOLLOW, STATX_BASIC_STATS, &sx) == 0);
    CHECK(sx.stx_nlink == links && sx.stx_ino == x.st_ino);
}

static void basics(void) {
    put("a", "one", O_CREAT | O_EXCL);
    CHECK(st("a").st_nlink == 1);
    CHECK(link("a", "b") == 0);
    same("a", "b", 2);
    CHECK(st("a").st_dev == st(".").st_dev);
    CHECK(has("a", "one") && has("b", "one"));
    CHECK(link("a", "b") == -1 && errno == EEXIST);
    CHECK(link("missing", "c") == -1 && errno == ENOENT);
    CHECK(mkdir("d", 0755) == 0);
    CHECK(link("d", "e") == -1 && errno == EPERM);
    CHECK(link("b", "d/c") == 0);
    same("a", "d/c", 3);
    put("d/c", "+two", O_APPEND);
    CHECK(has("a", "one+two") && has("b", "one+two"));
    put("b", "new", O_TRUNC);
    CHECK(has("a", "new") && has("d/c", "new"));
    CHECK(chmod("a", 0755) == 0 && (st("d/c").st_mode & 07777) == 0755);
    struct timespec old[2] = {{1000000000, 0}, {1000000000, 0}};
    CHECK(utimensat(AT_FDCWD, "b", old, 0) == 0 && st("a").st_mtime == 1000000000);
    CHECK(truncate("a", 1) == 0 && has("b", "n"));
    /* A name is a file, never a directory. */
    CHECK(open("a/x", O_RDWR | O_CREAT, 0600) == -1 && errno == ENOTDIR);
    CHECK(mkdir("a/x", 0700) == -1 && errno == ENOTDIR);
    CHECK(opendir("a") == NULL && errno == ENOTDIR);
    char target[8];
    CHECK(readlink("a", target, sizeof target) == -1 && errno == EINVAL);
    /* Directory entries show the same inode. */
    DIR *dir = opendir(".");
    struct dirent *e;
    int seen = 0;
    CHECK(dir != NULL);
    while ((e = readdir(dir)))
        if (!strcmp(e->d_name, "a") || !strcmp(e->d_name, "b")) {
            CHECK(e->d_ino == st("a").st_ino && e->d_type == DT_REG);
            seen++;
        }
    closedir(dir);
    CHECK(seen == 2);
    CHECK(unlink("a") == 0);
    same("b", "d/c", 2);
    CHECK(has("b", "n") && unlink("b") == 0);
    CHECK(st("d/c").st_nlink == 1 && has("d/c", "n"));
    CHECK(rmdir("d") == -1 && errno == ENOTEMPTY);
    CHECK(unlink("d/c") == 0 && rmdir("d") == 0);
}

static void renames(void) {
    put("a", "A", O_CREAT);
    CHECK(link("a", "b") == 0);
    int fd = open("b", O_RDWR);
    CHECK(fd >= 0 && rename("a", "b") == 0); /* Two names of one file: nothing happens. */
    same("a", "b", 2);
    char link_name[64], opened[256] = {0};
    snprintf(link_name, sizeof link_name, "/proc/self/fd/%d", fd);
    CHECK(readlink(link_name, opened, sizeof opened - 1) > 2);
    CHECK(!strcmp(opened + strlen(opened) - 2, "/b"));
    CHECK(fchmod(fd, 0600) == 0 && (st("a").st_mode & 0777) == 0600 && close(fd) == 0);
    CHECK(mkdir("d", 0755) == 0 && rename("a", "d/a") == 0);
    CHECK(access("a", F_OK) == -1);
    same("d/a", "b", 2);
    CHECK(rename("d", "e") == 0);
    same("e/a", "b", 2);
    put("x", "X", O_CREAT);
    CHECK(rename("x", "b") == 0); /* Replaces one name only. */
    CHECK(has("b", "X") && has("e/a", "A"));
    CHECK(st("e/a").st_nlink == 1 && st("b").st_nlink == 1);
    CHECK(rename("e/a", "b") == 0 && has("b", "A"));
    CHECK(unlink("b") == 0 && rmdir("e") == 0);
}

static void open_files(void) {
    char buf[16] = {0};
    put("a", "start", O_CREAT);
    int first = open("a", O_RDWR);
    CHECK(first >= 0);
    CHECK(pwrite(first, "S", 1, 0) == 1); /* Not yet written back. */
    CHECK(link("a", "b") == 0);
    struct stat s;
    CHECK(fstat(first, &s) == 0 && s.st_nlink == 2 && s.st_ino == st("b").st_ino);
    int second = open("b", O_RDWR);
    CHECK(second >= 0);
    CHECK(lseek(first, 0, SEEK_END) == 5 && write(first, "-end", 4) == 4);
    CHECK(pread(second, buf, 9, 0) == 9 && !memcmp(buf, "Start-end", 9));
    CHECK(flock(first, LOCK_EX | LOCK_NB) == 0);
    CHECK(flock(second, LOCK_EX | LOCK_NB) == -1 && errno == EWOULDBLOCK);
    CHECK(flock(first, LOCK_UN) == 0);
    char *map = mmap(NULL, 4096, PROT_READ | PROT_WRITE, MAP_SHARED, second, 0);
    CHECK(map != MAP_FAILED);
    map[1] = 'T';
    CHECK(msync(map, 4096, MS_SYNC) == 0 && munmap(map, 4096) == 0);
    CHECK(has("a", "STart-end"));
    CHECK(fchmod(second, 0600) == 0 && (st("a").st_mode & 0777) == 0600);
    CHECK(unlink("a") == 0);
    CHECK(ftruncate(first, 5) == 0 && fstat(first, &s) == 0 && s.st_size == 5 && s.st_nlink == 1);
    CHECK(has("b", "STart"));
    /* No name is left, but the descriptors still are. */
    CHECK(unlink("b") == 0);
    put("b", "other", O_CREAT | O_EXCL);
    sleep(3);
    CHECK(pwrite(second, "!", 1, 0) == 1);
    CHECK(pread(first, buf, 5, 0) == 5 && !memcmp(buf, "!Tart", 5));
    CHECK(fstat(first, &s) == 0 && s.st_nlink == 0);
    CHECK(has("b", "other"));
    CHECK(close(first) == 0 && close(second) == 0 && unlink("b") == 0);
}

static void space(void) {
    enum { SIZE = 32 << 20 };
    struct statvfs before, during, after;
    char *data = malloc(SIZE);
    memset(data, 7, SIZE);
    sleep(2);
    CHECK(statvfs(".", &before) == 0);
    int fd = open("big", O_WRONLY | O_CREAT, 0600);
    CHECK(fd >= 0 && write(fd, data, SIZE) == SIZE && close(fd) == 0);
    char name[16];
    for (int i = 0; i < 20; i++) {
        snprintf(name, sizeof name, "big%d", i);
        CHECK(link("big", name) == 0);
    }
    CHECK(st("big").st_nlink == 21);
    CHECK(statvfs(".", &during) == 0);
    long long used = (long long)(before.f_bfree - during.f_bfree) * before.f_frsize;
    if (used > SIZE + (8 << 20)) FAIL("21 names use %lld bytes", used);
    CHECK(unlink("big") == 0);
    for (int i = 0; i < 20; i++) {
        snprintf(name, sizeof name, "big%d", i);
        CHECK(unlink(name) == 0);
    }
    for (int i = 0; i < 10; i++) {
        sleep(1);
        CHECK(statvfs(".", &after) == 0);
        used = (long long)(before.f_bfree - after.f_bfree) * before.f_frsize;
        if (used < (8 << 20)) return;
    }
    FAIL("%lld bytes not released", used);
}

static void processes(void) {
    put("n", "0", O_CREAT);
    for (int i = 0; i < 6; i++)
        if (!fork()) {
            char name[32];
            for (int k = 0; k < 40; k++) {
                snprintf(name, sizeof name, "p%d-%d", i, k);
                if (link("n", name) || !has(name, "0") || (k % 2 && unlink(name))) _exit(1);
            }
            _exit(0);
        }
    int status, failed = 0;
    while (wait(&status) > 0) failed |= status;
    CHECK(!failed);
    CHECK(st("n").st_nlink == 1 + 6 * 20);
    char name[32];
    for (int i = 0; i < 6; i++)
        for (int k = 0; k < 40; k += 2) {
            snprintf(name, sizeof name, "p%d-%d", i, k);
            CHECK(unlink(name) == 0);
        }
    CHECK(st("n").st_nlink == 1 && unlink("n") == 0);
}

/* Round i ends with a known set of names. The fsync of round i + 1 makes it durable. */
static void content(char *buf, size_t n, int i) {
    for (size_t k = 0; k < n; k++) buf[k] = (char)(i * 31 + k * 7 + (k >> 9));
}

#define SIZE_OF(i) (1 + ((i) * 7919) % 90000)

static void churn(void) {
    static char buf[1 << 17];
    char a[32], b[32], c[32];
    for (int i = 0; i < 100000; i++) {
        snprintf(a, sizeof a, "r%d.a", i);
        snprintf(b, sizeof b, "r%d.b", i);
        snprintf(c, sizeof c, "r%d.c", i);
        size_t n = SIZE_OF(i);
        content(buf, n, i);
        int fd = open(a, O_WRONLY | O_CREAT | O_EXCL, 0600);
        CHECK(fd >= 0 && write(fd, buf, n) == (ssize_t)n && fsync(fd) == 0 && close(fd) == 0);
        CHECK(link(a, b) == 0);
        if (i % 4 == 1) CHECK(unlink(a) == 0);
        if (i % 4 == 2) CHECK(rename(b, c) == 0);
        if (i % 4 == 3) CHECK(unlink(a) == 0 && unlink(b) == 0);
        if (i % 50 == 0) { printf("linux_hard_link: round %d\n", i); fflush(stdout); }
    }
}

static int correct(const char *name, int i) {
    static char buf[1 << 17], want[1 << 17];
    size_t n = SIZE_OF(i);
    int fd = open(name, O_RDONLY);
    if (fd < 0) return 0;
    ssize_t got = read(fd, buf, sizeof buf);
    close(fd);
    content(want, n, i);
    return got == (ssize_t)n && !memcmp(buf, want, n);
}

static void check_churn(void) {
    static const char *expect[4] = {"ab", "b", "ac", ""};
    char name[32];
    int last = -1;
    DIR *dir = opendir(".");
    struct dirent *e;
    CHECK(dir != NULL);
    while ((e = readdir(dir))) {
        int i;
        if (sscanf(e->d_name, "r%d.", &i) == 1 && i > last) last = i;
    }
    closedir(dir);
    for (int i = 0; i < last; i++) {
        unsigned names = 0;
        for (const char *k = "abc"; *k; k++) {
            int wanted = strchr(expect[i % 4], *k) != NULL;
            snprintf(name, sizeof name, "r%d.%c", i, *k);
            int there = access(name, F_OK) == 0;
            /* The round before the last fsync may still be in progress. */
            if (i < last - 1 && there != wanted) FAIL("%s exists: %d", name, there);
            if (there && !correct(name, i)) FAIL("content of %s", name);
            names += there;
        }
        if (i % 4 != 3 && !names) FAIL("round %d has no name", i);
        for (const char *k = "abc"; *k; k++) {
            snprintf(name, sizeof name, "r%d.%c", i, *k);
            if (!access(name, F_OK) && st(name).st_nlink != names)
                FAIL("%s: %u names, found %u", name, (unsigned)st(name).st_nlink, names);
        }
    }
    printf("linux_hard_link: checked %d rounds\n", last + 1);
}

int main(int argc, char **argv) {
    const char *mode = argc > 1 ? argv[1] : "run";
    const char *base = argc > 2 ? argv[2] : "/var/tmp";
    char work[256];
    umask(022);
    snprintf(work, sizeof work, "%s/hard-link-%s", base, strcmp(mode, "check") ? mode : argv[3]);
    if (strcmp(mode, "check")) {
        CHECK(mkdir(work, 0755) == 0);
    }
    CHECK(chdir(work) == 0);
    if (!strcmp(mode, "run")) {
        basics(); renames(); open_files(); processes(); space();
        CHECK(chdir("/") == 0 && rmdir(work) == 0);
    } else if (!strcmp(mode, "keep")) {
        put("a", "kept", O_CREAT);
        CHECK(link("a", "b") == 0 && link("a", "c") == 0 && unlink("a") == 0);
        put("c", "+more", O_APPEND);
    } else if (!strcmp(mode, "churn")) {
        churn();
    } else if (!strcmp(argv[3], "keep")) {
        same("b", "c", 2);
        CHECK(has("b", "kept+more") && access("a", F_OK) == -1);
        CHECK(unlink("b") == 0 && unlink("c") == 0);
    } else {
        check_churn();
    }
    puts("linux_hard_link: PASS");
    return 0;
}
