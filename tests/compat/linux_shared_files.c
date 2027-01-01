// SPDX-License-Identifier: MIT
// Processes that map a file shared see each other's stores at once, also
// after the file was renamed or removed. dconf and SQLite rely on it.
// Build with cc -static, run in the guest with lxe run FILE [DIRECTORY].
#define _GNU_SOURCE
#include <fcntl.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/wait.h>
#include <unistd.h>

static int bad;
static char f[300], g[300];
#define T(name, ok) do { if (!(ok)) { printf("BAD %s\n", name); bad++; } } while (0)

static char *map(int fd, size_t len, int prot, off_t at) {
    char *p = mmap(NULL, len, prot, MAP_SHARED, fd, at);
    if (p == MAP_FAILED) { perror("mmap"); exit(1); }
    return p;
}

// Run f in a process of its own, with nothing inherited but the path.
static void other(const char *name, int (*run)(void)) {
    int status;
    pid_t pid = fork();
    if (!pid) _exit(run());
    waitpid(pid, &status, 0);
    if (status) { printf("BAD %s: status %x\n", name, status); bad++; }
}

static int store(void) {
    int fd = open(f, O_RDWR);
    char *p = map(fd, 8192, PROT_READ | PROT_WRITE, 0);
    if (p[5000] != 'a') return 1;
    p[5000] = 'b';
    return 0;
}
static int store_and_remove(void) {
    int fd = open(f, O_RDWR);
    char *p = map(fd, 8192, PROT_READ | PROT_WRITE, 0);
    p[1] = 'r';
    return unlink(f);
}
static int put(void) { int fd = open(f, O_RDWR); return pwrite(fd, "xyz", 3, 4095) != 3; }
static int append(void) { int fd = open(f, O_WRONLY | O_APPEND); return write(fd, "end", 3) != 3; }
static int look(void) { char c = 0; int fd = open(f, O_RDONLY); return pread(fd, &c, 1, 6000) != 1 || c != 'm'; }
static int shorten(void) { return truncate(f, 100) || truncate(f, 8192); }
static int recreate(void) { int fd = open(f, O_RDWR | O_CREAT, 0600); return write(fd, "new", 3) != 3; }

static char *fresh(int *fd) {
    char page[8192];
    memset(page, 'a', sizeof page);
    unlink(f);
    *fd = open(f, O_RDWR | O_CREAT | O_TRUNC, 0600);
    if (write(*fd, page, sizeof page) != sizeof page) { perror(f); exit(1); }
    return map(*fd, 12288, PROT_READ | PROT_WRITE, 0);
}

// Two full storage batches and a short final page, starting one page in.
// Exercise both a read-only descriptor and the file position across mmap.
static void large_read(void) {
    enum { page = 4096, length = 1024 * 1024 + 37 };
    static unsigned char data[page + length];
    for (size_t i = 0; i < sizeof data; ++i)
        data[i] = (unsigned char)(i * 13 + (i >> 12) + (i >> 19));
    int fd = open(f, O_CREAT | O_EXCL | O_WRONLY, 0600);
    if (fd < 0) { perror(f); exit(1); }
    T("write large file", write(fd, data, sizeof data) == sizeof data);
    T("close large file", close(fd) == 0);
    fd = open(f, O_RDONLY);
    T("position before mmap", fd >= 0 && lseek(fd, 17, SEEK_SET) == 17);
    char *p = map(fd, length, PROT_READ, page);
    T("position after mmap", lseek(fd, 0, SEEK_CUR) == 17);
    T("close mapped file", close(fd) == 0);
    T("large mapping contents", !memcmp(p, data + page, length));
    static const char zero[page - 37];
    T("large mapping tail", !memcmp(p + length, zero, sizeof zero));
    T("unmap large file", munmap(p, length) == 0);
    T("remove large file", unlink(f) == 0);
}

int main(int argc, char **argv) {
    const char *dir = argc > 1 ? argv[1] : "/var/tmp";
    snprintf(f, sizeof f, "%s/lxe-shared-file", dir);
    snprintf(g, sizeof g, "%s/lxe-shared-moved", dir);
    unlink(f);
    large_read();
    int fd;
    volatile char *p = fresh(&fd);
    int ro = open(f, O_RDONLY);
    volatile char *q = map(ro, 4096, PROT_READ, 4096);
    other("store", store);
    T("store seen", p[5000] == 'b' && q[5000 - 4096] == 'b');
    other("pwrite", put);
    T("pwrite seen", p[4095] == 'x' && p[4096] == 'y' && q[1] == 'z');
    p[6000] = 'm';
    other("read sees a store", look);
    other("append", append);
    T("append seen", p[8192] == 'e' && p[8194] == 'd');
    other("truncate", shorten);
    T("truncated part is zero", p[99] == 'a' && p[100] == 0 && p[6000] == 0 && q[0] == 0);

    volatile char *m = mremap((void *)p, 12288, 16384, MREMAP_MAYMOVE);
    T("mremap", m != MAP_FAILED);
    m[5000] = 'a';
    other("store after mremap", store);
    T("still shared after mremap", m[5000] == 'b' && q[5000 - 4096] == 'b');

    T("rename", rename(f, g) == 0);
    m[7] = 'n';
    T("msync", msync((void *)m, 8192, MS_SYNC) == 0);
    char c = 0;
    int moved = open(g, O_RDONLY);
    T("written to the new name", pread(moved, &c, 1, 7) == 1 && c == 'n' && access(f, F_OK));
    munmap((void *)m, 16384);
    munmap((void *)q, 4096);
    close(fd), close(ro), close(moved), unlink(g);

    p = fresh(&fd);
    close(fd);
    other("store and remove", store_and_remove);
    T("store before the removal seen", p[1] == 'r');
    p[2] = 'q';
    other("same name again", recreate);
    munmap((void *)p, 12288);
    char text[8] = "";
    fd = open(f, O_RDONLY);
    T("new file untouched", read(fd, text, sizeof text) == 3 && !strcmp(text, "new"));
    unlink(f);
    // A mapping that ends inside a page. Later ones and read() need all of it.
    char rest[4096];
    munmap((void *)fresh(&fd), 12288);
    q = map(fd, 100, PROT_READ, 0);
    p = map(fd, 8192, PROT_READ | PROT_WRITE, 0);
    T("page behind a short mapping", q[99] == 'a' && p[100] == 'a' && p[4095] == 'a');
    T("read behind a short mapping", pread(fd, rest, 4096, 0) == 4096 && rest[100] == 'a' && rest[4095] == 'a');
    munmap((void *)p, 8192), munmap((void *)q, 100);
    p = map(fd, 100, PROT_READ | PROT_WRITE, 0);
    p[1] = 's';
    T("msync of a short mapping", msync((void *)p, 100, MS_SYNC) == 0);
    munmap((void *)p, 100);
    T("file behind a short mapping", pread(fd, rest, 4096, 0) == 4096 && rest[1] == 's' && rest[100] == 'a' && rest[4095] == 'a');
    T("shorten", ftruncate(fd, 5000) == 0);
    p = map(fd, 904, PROT_READ, 4096);
    T("zero behind the end of the file", p[903] == 'a' && p[904] == 0 && p[4095] == 0);
    munmap((void *)p, 904);
    close(fd), unlink(f);
    puts(bad ? "linux-shared-files: FAIL" : "linux-shared-files: PASS");
    return bad;
}
