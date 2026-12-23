/* SPDX-License-Identifier: MIT
 * A file that rename replaces stays readable for those who have it open, also
 * after its blocks could have been used again. dpkg replaces libraries so.
 * Build: cc -static -O2 linux_replace_open.c -o linux_replace_open
 */
#include <errno.h>
#include <fcntl.h>
#include <stdio.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/stat.h>
#include <unistd.h>

static int failed;
static char buf[1 << 20];

static void check(int ok, const char *what) {
    if (!ok) { printf("linux_replace_open: FAIL %s (errno %d)\n", what, errno); failed = 1; }
}

static void make(const char *name, char c, long size) {
    int fd = open(name, O_CREAT | O_TRUNC | O_WRONLY, 0644);
    memset(buf, c, sizeof buf);
    for (long n; size > 0; size -= n) {
        n = write(fd, buf, size < (long)sizeof buf ? size : (long)sizeof buf);
        if (n <= 0) { check(0, "write"); break; }
    }
    check(fd >= 0 && !fsync(fd) && !close(fd), "make a file");
}

static int only(int fd, char c, long size) {
    long done = 0, n;
    lseek(fd, 0, SEEK_SET);
    while ((n = read(fd, buf, sizeof buf)) > 0) {
        for (long i = 0; i < n; i++) if (buf[i] != c) return 0;
        done += n;
    }
    return n == 0 && done == size;
}

static void replace(long size) {
    char other[32];
    struct stat st;
    make("target", 'o', size);
    make("fresh", 'n', size);
    int fd = open("target", O_RDONLY), rw = open("target", O_RDWR);
    char *map = mmap(0, 4096, PROT_READ, MAP_PRIVATE, fd, 0);
    int source = open("fresh", O_RDONLY);
    check(fd >= 0 && rw >= 0 && map != MAP_FAILED && source >= 0, "open");
    check(!rename("fresh", "target"), "rename");
    for (int i = 0; i < 6; i++) { sprintf(other, "other%d", i); make(other, 'x', size); }
    check(only(fd, 'o', size), "contents of the replaced file");
    check(map[0] == 'o' && map[4095] == 'o', "mapping of the replaced file");
    check(pwrite(rw, "o", 1, 0) == 1 && only(fd, 'o', size), "write to the replaced file");
    check(!fstat(fd, &st) && st.st_size == size, "size of the replaced file");
    check(only(source, 'n', size), "contents of the moved file");
    int now = open("target", O_RDONLY);
    check(only(now, 'n', size), "contents of the new file");
    close(now); close(source); close(fd); close(rw);
    check(map[1] == 'o', "mapping after closing the file");
    munmap(map, 4096);
    now = open("target", O_RDONLY);
    check(only(now, 'n', size), "contents of the new file after closing the old one");
    close(now);
    for (int i = 0; i < 6; i++) { sprintf(other, "other%d", i); unlink(other); }
    unlink("target");
}

int main(void) {
    mkdir("/var/tmp/replace_open", 0755);
    check(!chdir("/var/tmp/replace_open"), "folder");
    replace(5000);
    replace(300 << 10);
    replace(3 << 20);
    replace(40 << 20);
    check(rename("missing", "target") == -1 && errno == ENOENT, "missing source");
    check(!chdir("/") && !rmdir("/var/tmp/replace_open"), "remove the folder");
    puts(failed ? "linux_replace_open: FAIL" : "linux_replace_open: PASS");
    return failed;
}
