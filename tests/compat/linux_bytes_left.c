// SPDX-License-Identifier: MIT
// FIONREAD on a file is what is left from the position to the end. Java sizes
// the buffer for a whole file with it, so a wrong 0 reads as an empty file.
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <stdio.h>
#include <sys/ioctl.h>
#include <sys/mman.h>
#include <unistd.h>

static int bad;

static void left(int fd, const char *what, int wanted) {
    int n = 12345, r = ioctl(fd, FIONREAD, &n);
    if (r || n != wanted) {
        printf("%s: %d bytes instead of %d (result %d, errno %d)\n", what, n, wanted, r, errno);
        bad = 1;
    }
}

static void file(int fd, const char *name) {
    char data[959] = "x", some[100];
    left(fd, name, 0);
    if (write(fd, data, sizeof data) != sizeof data) bad = 1;
    left(fd, "after writing", 0);
    lseek(fd, 0, SEEK_SET);
    left(fd, "at the start", 959);
    if (read(fd, some, sizeof some) != sizeof some) bad = 1;
    left(fd, "after reading", 859);
    if (pread(fd, some, sizeof some, 0) != sizeof some) bad = 1;
    left(fd, "after pread", 859);
    lseek(fd, 1000, SEEK_SET);
    left(fd, "behind the end", -41);
    lseek(fd, 0, SEEK_SET);
    if (ioctl(fd, FIONREAD, (void *)8) != -1 || errno != EFAULT) {
        printf("a wrong address: errno %d\n", errno);
        bad = 1;
    }
    close(fd);
}

int main(void) {
    const char *paths[] = {"/var/tmp/bytes-left", "/tmp/bytes-left"};
    for (int i = 0; i < 2; i++) {
        file(open(paths[i], O_RDWR | O_CREAT | O_TRUNC, 0600), paths[i]);
        int fd = open(paths[i], O_RDONLY);
        left(fd, "opened again", 959);
        close(fd);
        unlink(paths[i]);
    }
    file(memfd_create("bytes-left", 0), "memfd");
    int n, dir = open("/", O_RDONLY | O_DIRECTORY);
    if (ioctl(dir, FIONREAD, &n) != -1 || errno != ENOTTY) {
        printf("a folder: errno %d\n", errno);
        bad = 1;
    }
    puts(bad ? "linux_bytes_left: FAIL" : "linux_bytes_left: PASS");
    return bad;
}
