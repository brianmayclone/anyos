// Opening /proc/self/fd/N gives a new description: its own position and its
// own access mode, also for a file without a name, and for one that the root
// of the caller does not contain or shows in another place.
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <sched.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mount.h>
#include <sys/stat.h>
#include <sys/syscall.h>
#include <sys/wait.h>
#include <unistd.h>

#define CHECK(x) do { if (!(x)) { printf("linux_reopen_fd: FAIL line %d: %s (%s)\n", __LINE__, #x, strerror(errno)); return 1; } } while (0)

static int again(int fd, int flags) {
    char path[64];
    snprintf(path, sizeof path, "/proc/self/fd/%d", fd);
    return open(path, flags | O_CLOEXEC);
}

static int check(int fd) {
    char b[8] = {0};
    struct stat s, t;
    int w = again(fd, O_RDWR);
    CHECK(w >= 0 && fstat(fd, &s) == 0 && fstat(w, &t) == 0 && s.st_ino == t.st_ino && s.st_dev == t.st_dev);
    CHECK(write(w, "hello world", 11) == 11);
    CHECK(lseek(fd, 0, SEEK_CUR) == 0);
    CHECK(fstat(fd, &s) == 0 && s.st_size == 11);
    int r = again(fd, O_RDONLY);
    CHECK(r >= 0 && read(r, b, 5) == 5 && !memcmp(b, "hello", 5));
    int one = again(r, O_WRONLY);
    if (one >= 0) close(one);
    CHECK(write(r, "x", 1) == -1 && errno == EBADF);
    CHECK(lseek(w, 0, SEEK_CUR) == 11 && lseek(fd, 0, SEEK_CUR) == 0);
    CHECK(ftruncate(w, 0) == 0 && lseek(w, 0, SEEK_SET) == 0 && write(w, "new", 3) == 3);
    CHECK(close(w) == 0);
    int q = again(fd, O_RDONLY);
    CHECK(q >= 0 && read(q, b, 8) == 3 && !memcmp(b, "new", 3));
    CHECK(close(q) == 0 && close(r) == 0);
    return 0;
}

static int look(int fd) {
    char b[4];
    int r = again(fd, O_RDONLY);
    CHECK(r >= 0 && read(r, b, 3) == 3 && !memcmp(b, "abc", 3));
    CHECK(lseek(fd, 0, SEEK_CUR) == 0 && close(r) == 0);
    CHECK(!geteuid() || again(fd, O_RDWR) == -1);  // mode 0444
    return 0;
}

// The steps by which a container gets its own root.
static int private_root(const char *name, int outside) {
    if (mount(NULL, "/", NULL, MS_SLAVE | MS_REC, NULL)) return errno == EACCES || errno == EPERM ? 2 : 1;
    CHECK(mount("tmpfs", "/tmp", "tmpfs", MS_NOSUID | MS_NODEV, NULL) == 0 && chdir("/tmp") == 0);
    CHECK(mkdir("new", 0755) == 0 && mkdir("old", 0755) == 0);
    CHECK(mount("new", "new", NULL, MS_BIND | MS_REC, NULL) == 0);
    CHECK(syscall(SYS_pivot_root, "/tmp", "old") == 0 && chdir("/") == 0);
    CHECK(mkdir("/new/proc", 0755) == 0 && mount("/old/proc", "/new/proc", NULL, MS_BIND | MS_REC, NULL) == 0);
    int file = open("/new/bound", O_CREAT | O_WRONLY, 0600);
    CHECK(file >= 0 && close(file) == 0);
    char from[64];
    snprintf(from, sizeof from, "/old%s", name);
    CHECK(mount(from, "/new/bound", NULL, MS_BIND, NULL) == 0);
    // Shown for reading only, while its own name leads to a writable place.
    CHECK((file = open("/new/shown", O_CREAT | O_WRONLY, 0600)) >= 0 && close(file) == 0);
    CHECK(mount(from, "/new/shown", NULL, MS_BIND, NULL) == 0);
    CHECK(mount(NULL, "/new/shown", NULL, MS_REMOUNT | MS_BIND | MS_RDONLY, NULL) == 0);
    CHECK(mkdir("/new/var", 0755) == 0 && mount("/old/var", "/new/var", NULL, MS_BIND | MS_REC, NULL) == 0);
    CHECK(umount2("/old", MNT_DETACH) == 0);
    int old = open("/", O_DIRECTORY | O_RDONLY | O_CLOEXEC);
    CHECK(old >= 0 && chdir("/new") == 0 && syscall(SYS_pivot_root, ".", ".") == 0);
    CHECK(fchdir(old) == 0 && umount2(".", MNT_DETACH) == 0 && chdir("/") == 0);
    int bound = open("/bound", O_RDONLY | O_CLOEXEC);
    CHECK(bound >= 0 && look(bound) == 0);
    int shown = open("/shown", O_RDONLY | O_CLOEXEC);
    CHECK(shown >= 0 && look(shown) == 0 && open("/shown", O_RDWR) == -1 && again(shown, O_RDWR) == -1);
    CHECK(umount2("/var", MNT_DETACH) == 0 && access(name, F_OK) == -1);
    CHECK(look(bound) == 0 && look(shown) == 0 && look(outside) == 0);
    return 0;
}

static int container(void) {
    char name[] = "/var/tmp/reopen-XXXXXX";
    int fd = mkstemp(name);
    CHECK(fd >= 0 && write(fd, "abc", 3) == 3 && close(fd) == 0 && chmod(name, 0444) == 0);
    fd = open(name, O_RDONLY | O_CLOEXEC);
    CHECK(fd >= 0);
    fflush(stdout);
    pid_t child = syscall(SYS_clone, (long)(CLONE_NEWNS | CLONE_NEWPID | SIGCHLD | (getuid() ? CLONE_NEWUSER : 0)), 0, 0, 0, 0);
    if (!child) {
        int bad = private_root(name, fd);
        fflush(stdout);
        _exit(bad);
    }
    int status = 0;
    if (child < 0 && errno == EPERM) return unlink(name) ? 1 : 2;
    CHECK(child > 0 && waitpid(child, &status, 0) == child);
    CHECK(unlink(name) == 0 && WIFEXITED(status));
    return WEXITSTATUS(status);
}

int main(void) {
    char name[] = "/var/tmp/reopen-XXXXXX";
    int fd = mkstemp(name);
    CHECK(fd >= 0 && check(fd) == 0);
    // Two openings by name see the data of each other at once.
    int two = open(name, O_RDWR | O_CLOEXEC), end = open(name, O_WRONLY | O_APPEND | O_CLOEXEC);
    char b[16] = {0};
    CHECK(two >= 0 && end >= 0 && ftruncate(fd, 0) == 0 && lseek(fd, 0, SEEK_SET) == 0);
    CHECK(write(fd, "one", 3) == 3 && lseek(two, 0, SEEK_END) == 3);
    CHECK(write(end, "two", 3) == 3 && write(fd, "ONE", 3) == 3 && write(end, "3", 1) == 1);
    CHECK(lseek(two, 0, SEEK_SET) == 0 && read(two, b, sizeof b) == 7 && !memcmp(b, "oneONE3", 7));
    CHECK(pwrite(two, "x", 1, 0) == 1 && pread(fd, b, 2, 0) == 2 && !memcmp(b, "xn", 2));
    CHECK(close(two) == 0 && close(end) == 0 && lseek(fd, 0, SEEK_SET) == 0);
    CHECK(ftruncate(fd, 0) == 0 && unlink(name) == 0);
    puts("linux_reopen_fd: named ok");
    CHECK(check(fd) == 0);
    int kept = container();
    CHECK(kept == 0 || kept == 2);
    puts(kept ? "linux_reopen_fd: container not allowed here" : "linux_reopen_fd: container ok");
    puts("linux_reopen_fd: PASS");
    return 0;
}
