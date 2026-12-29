/* Names that differ only in letter case, on a volume that folds case.
 *   lxe run /opt/linux_case_names PARENT --mutations  (before the DIR test)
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

static void content(const char *name, char expected, off_t size) {
    unsigned char bytes[512];
    int fd = open(name, O_RDONLY);
    if (fd < 0) {
        ++failures;
        printf("linux_case_names: FAILED open %s errno=%d\n", name, errno);
        return;
    }
    struct stat st;
    int stat_error = fstat(fd, &st) ? errno : 0;
    off_t total = 0, first = -1;
    int value = -1, read_error = 0;
    while (total <= size) {
        ssize_t n = read(fd, bytes, sizeof bytes);
        if (n < 0) read_error = errno;
        if (n <= 0) break;
        for (ssize_t i = 0; first < 0 && i < n; ++i) {
            if (bytes[i] != expected) {
                first = total + i;
                value = bytes[i];
            }
        }
        total += n;
    }
    int close_error = close(fd) ? errno : 0;
    if (stat_error || st.st_size != size || read_error || total != size || first >= 0 || close_error) {
        ++failures;
        printf("linux_case_names: FAILED %s expected %c size %ld staterr=%d size=%ld "
               "readerr=%d read=%ld firstdiff=%ld byte=%d closeerr=%d\n",
               name, expected, (long)size, stat_error, stat_error ? -1L : (long)st.st_size,
               read_error, (long)total, (long)first, value, close_error);
    }
}

static void exclusive_existing(const char *name) {
    int fd = open(name, O_CREAT | O_EXCL | O_WRONLY, 0600);
    int error = errno;
    if (fd >= 0) close(fd);
    if (fd != -1 || error != EEXIST) {
        ++failures;
        printf("linux_case_names: FAILED exclusive %s fd=%d errno=%d\n",
               name, fd, fd < 0 ? error : 0);
    }
}

static int exclusive_creation(const char *phase) {
    struct stat st;
    int before = failures;
    printf("linux_case_names: exclusive creation %s\n", phase);
    exclusive_existing("include/Xpaint.h");
    exclusive_existing("include/xpaint.h");
    int fd = open("include/XPAINT.h", O_CREAT | O_EXCL | O_WRONLY, 0600);
    int exists = fd < 0 && errno == EEXIST;
    check(fd >= 0, "exclusive new spelling");
    if (fd >= 0) {
        check(write(fd, "C", 1) == 1, "write new spelling");
        check(!close(fd), "close new spelling");
        content("include/XPAINT.h", 'C', 1);
        content("include/Xpaint.h", 'A', 623);
        content("include/xpaint.h", 'B', 4490);
        exclusive_existing("include/XPAINT.h");
        if (unlink("include/XPAINT.h")) {
            check(0, "remove new spelling");
            return 0;
        }
        check(lstat("include/XPAINT.h", &st) == -1 && errno == ENOENT, "new spelling gone");
    }
    content("include/Xpaint.h", 'A', 623);
    content("include/xpaint.h", 'B', 4490);
    if (before == failures) puts("linux_case_names: exclusive creation OK");
    // A folded match can reject the third spelling without changing either file.
    return failures == before + exists;
}

/* In a fresh package fixture, check a moved directory independently of
 * creating a third spelling. Restore the package paths for the next step. */
static int mutations(void) {
    struct stat st;
    content("include/Xpaint.h", 'A', 623);
    content("include/xpaint.h", 'B', 4490);
    if (failures) return 1;
    check(lstat("moved", &st) == -1 && errno == ENOENT, "destination absent");
    if (failures) return 1;
    if (!exclusive_creation("before rename")) return 1;
    int before_move = failures;
    if (rename("include", "moved")) {
        check(0, "move include");
        return 1;
    }
    check(lstat("include", &st) == -1 && errno == ENOENT, "old directory gone");
    content("moved/Xpaint.h", 'A', 623);
    content("moved/xpaint.h", 'B', 4490);
    if (rename("moved", "include")) { perror("restore include"); return 1; }
    int moved_failures = failures;
    content("include/Xpaint.h", 'A', 623);
    content("include/xpaint.h", 'B', 4490);
    check(lstat("moved", &st) == -1 && errno == ENOENT, "destination gone after restore");
    if (failures != moved_failures) return 1;
    if (before_move == failures) puts("linux_case_names: moved directory OK");
    exclusive_creation("after restore");
    if (!failures) puts("linux_case_names: PASS mutations");
    return failures != 0;
}

int main(int argc, char **argv) {
    if (argc < 2 || chdir(argv[1])) { perror("linux_case_names: FAILED directory"); return 1; }
    if (argc == 3 && !strcmp(argv[2], "--mutations")) return mutations();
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
