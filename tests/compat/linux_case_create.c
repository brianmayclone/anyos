/* Files that a program makes itself and whose names differ only in letter case.
 *   lxe run /opt/linux_case_create DIR        (makes the files in DIR/new)
 *   lxe run /opt/linux_case_create DIR again  (finds them, also after a restart)
 */
#include <dirent.h>
#include <errno.h>
#include <fcntl.h>
#include <stdio.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>

static int failures;
static void check(int ok, const char *what) {
    if (!ok) { failures++; printf("linux_case_create: FAILED %s (%s)\n", what, strerror(errno)); }
    errno = 0;
}

static int make(const char *name, const char *text) {
    int fd = open(name, O_WRONLY | O_CREAT | O_EXCL, 0644);
    if (fd < 0) return 0;
    int ok = write(fd, text, strlen(text)) == (ssize_t)strlen(text);
    return !close(fd) && ok;
}

static int holds(const char *name, const char *text) {
    char found[64] = {0};
    int fd = open(name, O_RDONLY);
    if (fd < 0) return 0;
    ssize_t n = read(fd, found, sizeof found - 1);
    close(fd);
    return n >= 0 && !strcmp(found, text);
}

static int leads(const char *name, const char *target) {
    char found[64] = {0};
    return readlink(name, found, sizeof found - 1) > 0 && !strcmp(found, target);
}

static int count(const char *name) {
    int n = 0;
    DIR *d = opendir(".");
    for (struct dirent *e; d && (e = readdir(d));) n += !strcasecmp(e->d_name, name);
    if (d) closedir(d);
    return n;
}

static void look(void) {
    check(holds("window", "small") && leads("WINDOW", "large"), "link beside a file");
    check(holds("read", "1") && holds("READ", "22") && holds("Read", "333"), "three files");
    check(holds("first", "1") && holds("FIRST", "22"), "hard link beside a file");
    check(holds("pair", "one") && holds("PAIR", "two"), "both files of a package");
    check(count("window") == 2 && count("read") == 3 && count("first") == 2 && count("pair") == 2, "listing");
}

int main(int argc, char **argv) {
    if (argc < 2 || chdir(argv[1])) { perror("linux_case_create: FAILED directory"); return 1; }
    if (argc > 2) {
        check(!chdir("done"), "folder");
        look();
        check(!unlink("window") && leads("WINDOW", "large") && count("window") == 1, "the other one stays");
        check(!unlink("WINDOW") && !count("window"), "unlink");
    } else {
        check(!mkdir("new", 0755) && !chdir("new"), "new folder");
        check(make("window", "small") && !symlink("large", "WINDOW"), "make a link");
        check(symlink("large", "WINDOW") && errno == EEXIST, "a second link of that name");
        check(make("read", "1") && make("READ", "22") && make("Read", "333"), "make files");
        check(!make("READ", "") && errno == EEXIST, "a second file of that name");
        check(make("first", "1") && !link("READ", "FIRST"), "make a hard link");
        check(link("read", "FIRST") && errno == EEXIST, "a second hard link of that name");
        /* dpkg: both beside their names, then one after the other. */
        check(make("pair.new", "one") && make("PAIR.new", "two"), "unpack");
        check(!rename("pair.new", "pair") && !rename("PAIR.new", "PAIR"), "put in place");
        check(!chdir("..") && !rename("new", "done") && !chdir("done"), "rename the folder");
        look();
    }
    if (!failures) puts("linux_case_create: PASS");
    return failures != 0;
}
