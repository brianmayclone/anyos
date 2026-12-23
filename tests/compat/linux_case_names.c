/* Names that differ only in letter case, on a volume that folds case.
 *   lxe run /opt/linux_case_names DIR   (DIR holds Xpaint.h and xpaint.h)
 */
#include <dirent.h>
#include <errno.h>
#include <fcntl.h>
#include <limits.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>

static int failures;
static void check(int ok, const char *what) {
    if (!ok) { failures++; printf("linux_case_names: FAILED %s (%s)\n", what, strerror(errno)); }
}

int main(int argc, char **argv) {
    if (argc < 2 || chdir(argv[1])) { perror("linux_case_names: FAILED directory"); return 1; }
    struct stat a = {0}, b = {0};
    check(!stat("Xpaint.h", &a) && a.st_size == 623, "Xpaint.h");
    check(!stat("xpaint.h", &b) && b.st_size == 4490, "xpaint.h");
    check(a.st_ino != b.st_ino, "two files");
    char c = 0, link[PATH_MAX] = {0}, name[64];
    int fd = open("xpaint.h", O_RDONLY);
    check(fd >= 0 && read(fd, &c, 1) == 1 && c == 'B', "content of xpaint.h");
    snprintf(name, sizeof name, "/proc/self/fd/%d", fd);
    check(readlink(name, link, sizeof link - 1) > 9 && !strcmp(link + strlen(link) - 9, "/xpaint.h"), "path of a descriptor");
    check(stat(link, &b) == 0 && b.st_size == 4490, "path leads back");

    int upper = 0, lower = 0, other = 0;
    DIR *d = opendir(".");
    for (struct dirent *e; d && (e = readdir(d));) {
        if (!strcmp(e->d_name, "Xpaint.h")) upper += e->d_ino == a.st_ino;
        else if (!strcmp(e->d_name, "xpaint.h")) lower += e->d_ino == b.st_ino;
        else if (strcmp(e->d_name, ".") && strcmp(e->d_name, "..")) { other++; puts(e->d_name); }
    }
    check(d && upper == 1 && lower == 1 && !other, "directory listing");

    /* The stored name follows the file, not the other way round. */
    check(!rename("xpaint.h", "/tmp/case-moved") && !stat("/tmp/case-moved", &b) && b.st_size == 4490, "rename away");
    check(!stat("Xpaint.h", &b) && b.st_size == 623, "the other one stays");
    check(!rename("/tmp/case-moved", "third.h") && !stat("third.h", &b) && b.st_size == 4490, "rename back");
    check(!unlink("third.h"), "unlink");
    if (!failures) puts("linux_case_names: PASS");
    return failures != 0;
}
