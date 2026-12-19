/* Standard user and package-owned files on the same persistent LXE volume. */
#include <errno.h>
#include <fcntl.h>
#include <stdio.h>
#include <sys/stat.h>
#include <unistd.h>

#define CHECK(expr) do { if (!(expr)) { perror(#expr); return 1; } } while (0)
#define DENIED(expr) do { errno = 0; CHECK((expr) == -1 && (errno == EACCES || errno == EPERM)); } while (0)

static int verify(const char *dir) {
    struct stat st;
    CHECK(chdir(dir) == 0);
    CHECK(stat(".", &st) == 0 && (st.st_mode & 01777) == 01777);
    CHECK(stat("package-file", &st) == 0 && st.st_size == 5);
    int fd = open("owned", O_CREAT | O_EXCL | O_WRONLY, 0600);
    CHECK(fd >= 0);
    CHECK(close(fd) == 0);
    DENIED(unlink("package-file"));
    DENIED(rename("package-file", "other"));
    DENIED(rename("owned", "package-file"));
    CHECK(stat("package-file", &st) == 0 && st.st_size == 5);
    CHECK(rename("owned", "other") == 0);
    CHECK(unlink("other") == 0);
    CHECK(mkdir("owned-dir", 0700) == 0);
    CHECK(rmdir("owned-dir") == 0);
    return 0;
}

int main(void) {
    CHECK(getuid() == 1000);
    if (verify("/tmp") || verify("/var/tmp")) return 1;
    puts("LXE_STICKY_OK");
    return 0;
}
