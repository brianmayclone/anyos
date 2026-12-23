// SPDX-License-Identifier: MIT
// The lock file of a database: room from fallocate or ftruncate, filled
// through one shared mapping and looked at through the next. The second time
// the file lies behind a mount that only this process has.
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <sched.h>
#include <stdio.h>
#include <string.h>
#include <sys/file.h>
#include <sys/mman.h>
#include <sys/mount.h>
#include <sys/stat.h>
#include <sys/syscall.h>
#include <unistd.h>
#define CHECK(e) do { if (!(e)) { printf("LOCK_MAP FAIL line=%d errno=%d round=%d\n", __LINE__, errno, round); return 1; } } while (0)
enum { SIZE = 1456 };

static int check(const char *path) {
    unlink(path);
    for (int round = 0; round < 6; round++) {
        struct stat st;
        char b[SIZE];
        int fd = open(path, O_RDWR | O_CREAT | O_CLOEXEC, 0600);
        CHECK(fd >= 0 && !flock(fd, LOCK_EX | LOCK_NB) && !ftruncate(fd, 0));
        CHECK(!fstat(fd, &st) && st.st_size == 0);
        // Realm uses fallocate, others only set the length.
        CHECK(!(round & 1 ? ftruncate(fd, SIZE) : fallocate(fd, 0, 0, SIZE)));
        CHECK(!fstat(fd, &st) && st.st_size == SIZE);
        char *m = mmap(0, SIZE, PROT_READ | PROT_WRITE, MAP_SHARED, fd, 0);
        CHECK(m != MAP_FAILED && !m[0] && !m[SIZE - 1]);
        memset(m, 'A' + round, SIZE);
        CHECK(!munmap(m, SIZE) && !flock(fd, LOCK_UN) && !flock(fd, LOCK_SH));
        CHECK(!fstat(fd, &st) && st.st_size == SIZE);
        m = mmap(0, SIZE, PROT_READ | PROT_WRITE, MAP_SHARED, fd, 0);
        CHECK(m != MAP_FAILED && m[0] == 'A' + round && m[SIZE - 1] == 'A' + round);
        char *n = mmap(0, SIZE, PROT_READ | PROT_WRITE, MAP_SHARED, fd, 0);
        CHECK(n != MAP_FAILED && n != m);
        n[7] = 'z';
        CHECK(m[7] == 'z' && pread(fd, b, SIZE, 0) == SIZE && b[0] == 'A' + round && b[7] == 'z');
        CHECK(!munmap(n, SIZE) && !munmap(m, SIZE) && !close(fd));
        fd = open(path, O_RDWR);
        CHECK(fd >= 0 && pread(fd, b, SIZE, 0) == SIZE && b[7] == 'z' && b[SIZE - 1] == 'A' + round && !close(fd));
    }
    unlink(path);
    return 0;
}

int main(int argc, char **argv) {
    enum { round = 0 };
    if (check(argc > 1 ? argv[1] : "/var/tmp/lock_map.test")) return 1;
    mkdir("/var/tmp/lock_map.dir", 0700);
    if (unshare(CLONE_NEWNS)) {
        CHECK(errno == EPERM);
        puts("LOCK_MAP_OK without the mount");
        return 0;
    }
    CHECK(!mount(0, "/", 0, MS_REC | MS_SLAVE, 0));
    CHECK(!mount("tmpfs", "/tmp", "tmpfs", MS_NOSUID | MS_NODEV, 0) && !chdir("/tmp"));
    CHECK(!mkdir("newroot", 0755) && !mkdir("oldroot", 0755));
    CHECK(!mount("newroot", "newroot", 0, MS_BIND | MS_REC, 0));
    CHECK(!syscall(SYS_pivot_root, "/tmp", "oldroot") && !chdir("/"));
    CHECK(!mkdir("/newroot/data", 0700));
    CHECK(!mount("/oldroot/var/tmp/lock_map.dir", "/newroot/data", 0, MS_BIND | MS_REC, 0));
    // The place on the disk is out of sight now, as for an app in its container.
    CHECK(!umount2("/oldroot", MNT_DETACH));
    if (check("/newroot/data/lock")) return 1;
    puts("LOCK_MAP_OK");
    return 0;
}
