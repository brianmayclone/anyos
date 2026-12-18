// Follow the loader's executable through procfs while preserving link metadata.
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <stdio.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>

#define CHECK(test) do { if (!(test)) { \
    dprintf(2, "PROC EXE FAIL line=%d errno=%d\n", __LINE__, errno); return 1; \
} } while (0)

int main(void) {
    const char *path = "/proc/self/exe";
    char name[4096] = {0}, magic[4] = {0};
    ssize_t n = readlink(path, name, sizeof(name) - 1);
    struct stat target, link, st;
    struct statx sx;
    CHECK(n > 0 && name[0] == '/');
    CHECK(!stat(name, &target) && S_ISREG(target.st_mode) && target.st_size > 4);
    CHECK(!lstat(path, &link) && S_ISLNK(link.st_mode));
    CHECK(!stat(path, &st) && S_ISREG(st.st_mode) && st.st_size == target.st_size);
    CHECK(st.st_dev == target.st_dev && st.st_ino == target.st_ino);
    CHECK(!statx(AT_FDCWD, path, 0, STATX_BASIC_STATS, &sx));
    CHECK(S_ISREG(sx.stx_mode) && sx.stx_size == (unsigned long long)target.st_size);
    CHECK(!statx(AT_FDCWD, path, AT_SYMLINK_NOFOLLOW, STATX_BASIC_STATS, &sx));
    CHECK(S_ISLNK(sx.stx_mode));
    int dir = open("/proc/self", O_DIRECTORY | O_RDONLY);
    CHECK(dir >= 0);
    CHECK(!fstatat(dir, "exe", &st, 0) && st.st_ino == target.st_ino);
    int fd = openat(dir, "exe", O_RDONLY | O_CLOEXEC);
    CHECK(fd >= 0 && (fcntl(fd, F_GETFD) & FD_CLOEXEC));
    CHECK(!fstat(fd, &st) && S_ISREG(st.st_mode) && st.st_size == target.st_size);
    CHECK(st.st_dev == target.st_dev && st.st_ino == target.st_ino);
    CHECK(read(fd, magic, 4) == 4 && !memcmp(magic, "\177ELF", 4));
    CHECK(pread(fd, magic, 3, 1) == 3 && !memcmp(magic, "ELF", 3));
    CHECK(lseek(fd, 0, SEEK_CUR) == 4);
    CHECK(!close(fd) && !close(dir));
    CHECK(open(path, O_RDONLY | O_NOFOLLOW) == -1 && errno == ELOOP);
    fd = open(path, O_PATH | O_NOFOLLOW);
    CHECK(fd >= 0 && !fstat(fd, &st) && S_ISLNK(st.st_mode));
    CHECK(read(fd, magic, 4) == -1 && errno == EBADF);
    CHECK(!close(fd));
    fd = open(path, O_RDONLY);
    CHECK(fd >= 0 && read(fd, magic, 4) == 4 && !memcmp(magic, "\177ELF", 4));
    CHECK(!close(fd));
    puts("LXE_PROC_EXE_OK");
    return 0;
}
