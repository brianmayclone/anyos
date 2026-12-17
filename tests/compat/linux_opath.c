/* Exercise GNU tar's no-follow metadata path and descriptor lifetime. */
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>

#define CHECK(expr) do { if (!(expr)) { perror(#expr); return 1; } } while (0)

int main(void) {
    char dir[] = "/tmp/lxe-opath-XXXXXX";
    CHECK(mkdtemp(dir) != NULL);
    int base = open(dir, O_PATH | O_DIRECTORY | O_CLOEXEC);
    CHECK(base >= 0);
    CHECK(fcntl(base, F_GETFD) == FD_CLOEXEC);
    CHECK(symlinkat("missing", base, "link") == 0);
    CHECK(openat(base, "link", O_RDONLY | O_NOFOLLOW) == -1 && errno == ELOOP);
    CHECK(openat(base, "link", O_PATH | O_DIRECTORY | O_NOFOLLOW) == -1 && errno == ENOTDIR);
    int link = openat(base, "link", O_PATH | O_NOFOLLOW | O_TRUNC | O_WRONLY);
    CHECK(link >= 0);
    CHECK(fcntl(link, F_GETFL) == (O_PATH | O_NOFOLLOW));
    struct stat st;
    CHECK(fstatat(link, "", &st, AT_EMPTY_PATH) == 0 && S_ISLNK(st.st_mode));
    struct statx sx;
    CHECK(statx(link, "", AT_EMPTY_PATH, STATX_TYPE, &sx) == 0 && S_ISLNK(sx.stx_mode));
    char buf[10];
    CHECK(read(link, buf, 1) == -1 && errno == EBADF);
    CHECK(write(link, "a", 1) == -1 && errno == EBADF);
    CHECK(openat(link, "child", O_PATH) == -1 && errno == ENOTDIR);
    int copy = dup(link);
    CHECK(copy >= 0 && close(link) == 0);
    CHECK(unlinkat(base, "link", 0) == 0);
    CHECK(fstat(copy, &st) == 0 && S_ISLNK(st.st_mode));
    CHECK(readlinkat(copy, "", buf, sizeof(buf)) == 7 && !memcmp(buf, "missing", 7));
    CHECK(close(copy) == 0);
    int target = openat(base, "target", O_CREAT | O_WRONLY, 0600);
    CHECK(target >= 0 && close(target) == 0);
    CHECK(symlinkat("target", base, "link") == 0);
    CHECK(fstatat(base, "target", &st, 0) == 0);
    mode_t before = st.st_mode;
    link = openat(base, "link", O_PATH | O_NOFOLLOW);
    CHECK(link >= 0);
    CHECK(fchmod(link, 0111) == -1 && errno == EBADF);
    CHECK(close(link) == 0);
    CHECK(fstatat(base, "target", &st, 0) == 0 && st.st_mode == before);
    CHECK(unlinkat(base, "link", 0) == 0 && unlinkat(base, "target", 0) == 0);
    CHECK(close(base) == 0 && rmdir(dir) == 0);
    puts("LXE_OPATH_OK");
    return 0;
}
