// Run in a disposable LXE rootfs with /mnt and /opt.
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <sched.h>
#include <stdio.h>
#include <string.h>
#include <sys/mount.h>
#include <sys/stat.h>
#include <sys/statfs.h>
#include <sys/wait.h>
#include <unistd.h>

#define CHECK(test) do { if (!(test)) { \
    dprintf(1, "FDINFO_FAIL line=%d errno=%d\n", __LINE__, errno); return 1; \
} } while (0)

static int metadata(int fd, const char *target, long long position) {
    char name[64], data[256] = {0};
    snprintf(name, sizeof(name), "/proc/self/fdinfo/%d", fd);
    int f = open(name, O_RDONLY);
    CHECK(f >= 0);
    CHECK(read(f, data, sizeof(data) - 1) > 0 && !close(f));
    long long pos;
    unsigned flags, mount_id;
    CHECK(sscanf(data, "pos: %lld flags: %o mnt_id: %u", &pos, &flags, &mount_id) == 3);
    CHECK(pos == position && mount_id > 0);
    CHECK(!!(flags & O_CLOEXEC) == !!(fcntl(fd, F_GETFD) & FD_CLOEXEC));
    FILE *table = fopen("/proc/self/mountinfo", "r");
    CHECK(table);
    char line[512], path[256];
    int match = 0;
    while (fgets(line, sizeof(line), table)) {
        unsigned id;
        if (sscanf(line, "%u %*s %*s %*s %255s", &id, path) == 2 && id == mount_id)
            match += !strcmp(path, target);
    }
    CHECK(!fclose(table) && match == 1);
    return 0;
}

int main(void) {
    CHECK(!unshare(CLONE_NEWNS));
    int fd = open("/opt", O_PATH | O_DIRECTORY | O_CLOEXEC);
    CHECK(fd >= 0 && !metadata(fd, "/", 0));
    int proc = open("/proc", O_PATH | O_DIRECTORY | O_CLOEXEC);
    CHECK(proc >= 0 && !metadata(proc, "/proc", 0));
    const unsigned long flags = MS_NOSUID | MS_NODEV | MS_STRICTATIME;
    CHECK(mount("tmpfs", "/mnt", "tmpfs", flags, "size=101%") < 0);
    CHECK(mount("tmpfs", "/mnt", "tmpfs", flags, "size=0%") < 0);
    CHECK(mount("tmpfs", "/mnt", "tmpfs", flags, "nr_inodes=18446744073709551615k") < 0);
    CHECK(!mount("tmpfs", "/mnt", "tmpfs", flags, "mode=755,size=20%,nr_inodes=800k"));
    struct statfs fs;
    CHECK(!statfs("/mnt", &fs) && fs.f_blocks > 0 && fs.f_blocks <= 16384);
    CHECK(fs.f_files == 2048);
    int dir = open("/mnt", O_PATH | O_DIRECTORY | O_CLOEXEC);
    CHECK(dir >= 0 && !metadata(dir, "/mnt", 0));
    int child = fork();
    CHECK(child >= 0);
    if (!child) {
        char name[80];
        snprintf(name, sizeof(name), "/proc/%d/fdinfo/%d", getppid(), fd);
        _exit(open(name, O_RDONLY) >= 0);
    }
    int status;
    CHECK(waitpid(child, &status, 0) == child && !status);
    CHECK(!close(fd) && !close(proc) && !close(dir));
    int file = open("/mnt/file", O_RDWR | O_CREAT, 0600);
    CHECK(file >= 0 && write(file, "abc", 3) == 3 && !metadata(file, "/mnt", 3));
    const struct timespec old[2] = {{100, 0}, {200, 0}};
    struct stat st;
    char byte;
    CHECK(!utimensat(AT_FDCWD, "/mnt/file", old, 0) && !fstat(file, &st) && st.st_atime == 100);
    CHECK(pread(file, &byte, 1, 0) == 1 && byte == 'a');
    CHECK(!fstat(file, &st) && st.st_atime > 100 && st.st_mtime == 200);
    CHECK(!futimens(file, old) && !fstat(file, &st) && st.st_atime == 100);
    CHECK(!unlink("/mnt/file"));
    int replacement = open("/mnt/file", O_CREAT | O_EXCL | O_RDWR, 0600);
    CHECK(replacement >= 0);
    const struct timespec later[2] = {{300, 0}, {400, 0}};
    CHECK(!futimens(file, later) && !fstat(file, &st) && st.st_mtime == 400);
    CHECK(!fstat(replacement, &st) && st.st_mtime != 400);
    CHECK(!close(replacement));
    CHECK(!close(file) && !umount("/mnt"));
    dprintf(1, "FDINFO_OK\n");
    return 0;
}
