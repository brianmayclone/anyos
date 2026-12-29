/* Files that a Linux program makes itself, with names that differ only in
 * letter case. None may take the place or the content of another.
 *   lxe run /opt/linux_case_new          makes and checks them
 *   lxe run /opt/linux_case_new again    checks what the first run left
 *   lxe run --user /opt/linux_case_new user
 *   lxe run /opt/linux_case_new found DIR    where another program of anyOS
 *                                            has put a file "foo.~0~" with "L"
 */
#define _GNU_SOURCE
#include <dirent.h>
#include <errno.h>
#include <fcntl.h>
#include <pthread.h>
#include <stdio.h>
#include <string.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/syscall.h>
#include <sys/un.h>
#include <unistd.h>

#define PLACE "/var/lib/case-new"
static int failures;
static void check(int ok, const char *what) {
    if (!ok) { failures++; printf("linux_case_new: FAILED %s (%s)\n", what, strerror(errno)); }
}
static int put(const char *name, const char *text, int flags) {
    int fd = open(name, O_WRONLY | O_CREAT | flags, 0644);
    if (fd < 0) return 0;
    int ok = write(fd, text, strlen(text)) == (ssize_t)strlen(text);
    return close(fd) == 0 && ok;
}
static int holds(const char *name, const char *text) {
    char data[64] = {0};
    int fd = open(name, O_RDONLY);
    if (fd < 0) return 0;
    ssize_t n = read(fd, data, sizeof data - 1);
    close(fd);
    return n == (ssize_t)strlen(text) && !strcmp(data, text);
}
static int gone(const char *name) {
    struct stat st;
    return lstat(name, &st) && errno == ENOENT;
}
/* The names in a folder, each once. */
static int list(const char *dir, const char *const *names, int count) {
    DIR *d = opendir(dir);
    int seen = 0, other = 0;
    for (struct dirent *e; d && (e = readdir(d));) {
        int i = 0;
        while (i < count && strcmp(e->d_name, names[i])) i++;
        if (i < count) seen += 1 << (4 * i);
        else if (strcmp(e->d_name, ".") && strcmp(e->d_name, "..")) { other++; printf("  unexpected: %s\n", e->d_name); }
    }
    if (d) closedir(d);
    int all = 0;
    for (int i = 0; i < count; i++) all += 1 << (4 * i);
    return d && seen == all && !other;
}
#define LIST(dir, ...) list(dir, (const char *const[]){__VA_ARGS__}, sizeof((const char *[]){__VA_ARGS__}) / sizeof(char *))

static pthread_barrier_t start;
static char race[2][32];
static void *racer(void *arg) {
    long i = (long)arg;
    pthread_barrier_wait(&start);
    return (void *)(long)put(race[i], i ? "lower" : "UPPER!", O_TRUNC);
}

static void kept(void) {
    check(holds(PLACE "/Index.new", "A") && holds(PLACE "/index.new", "BB") && holds(PLACE "/INDEX.new", "CCC"), "three files");
    check(LIST(PLACE, "Index.new", "index.new", "INDEX.new", "Moved"), "their names");
    check(holds(PLACE "/Moved/Dir/Readme", "1") && holds(PLACE "/Moved/dir/readme", "2")
          && holds(PLACE "/Moved/dir/Readme", "3"), "files in a moved folder");
}

/* An ordinary user makes such names in a folder of their own. */
static int user(void) {
    check(getuid() != 0, "not root");
    check(!mkdir("/tmp/case-user", 0700) && !chdir("/tmp/case-user"), "own folder");
    check(put("Mine", "M", 0) && put("mine", "mm", 0) && holds("Mine", "M") && !unlink("Mine")
          && holds("mine", "mm") && gone("Mine") && LIST(".", "mine"), "files of a user");
    if (!failures) puts("linux_case_new: PASS user");
    return failures != 0;
}

/* The second name is stored as "foo.~0~". A file can have that name itself. */
static void lookalikes(void) {
    check(!mkdir("first", 0755) && put("first/foo.~0~", "L", 0) && holds("first/foo.~0~", "L") && gone("first/foo"), "a name like a stored one");
    check(put("first/Foo", "U", 0) && gone("first/foo") && put("first/foo", "low", O_TRUNC), "the other two after it");
    check(holds("first/foo.~0~", "L") && holds("first/Foo", "U") && holds("first/foo", "low")
          && LIST("first", "foo.~0~", "Foo", "foo"), "all three, that one first");
    check(!mkdir("last", 0755) && put("last/Foo", "U", 0) && put("last/foo", "low", 0) && gone("last/foo.~0~")
          && put("last/foo.~0~", "L", O_TRUNC), "that one after the other two");
    check(holds("last/foo.~0~", "L") && holds("last/Foo", "U") && holds("last/foo", "low")
          && LIST("last", "foo.~0~", "Foo", "foo"), "all three, that one last");
    check(!rename("last/foo.~0~", "last/fOO.~6~") && holds("last/fOO.~6~", "L") && holds("last/foo", "low")
          && gone("last/foo.~0~") && gone("last/fOO"), "rename to another one");
    check(!rename("last/fOO.~6~", "last/plain") && !rename("last/plain", "last/foo.~0~") && holds("last/foo.~0~", "L")
          && holds("last/foo", "low"), "there and back");
    check(!rename("last", "Last") && holds("Last/foo.~0~", "L") && holds("Last/foo", "low")
          && LIST("Last", "foo.~0~", "Foo", "foo"), "in a renamed folder");
    check(!rename("Last/foo", "Last/foo.~0~") && holds("Last/foo.~0~", "low") && gone("Last/foo") && holds("Last/Foo", "U"),
          "one replaces the other when asked to");
    check(!mkdir("first/dir.~0~", 0755) && !mkdir("first/Dir", 0755) && !mkdir("first/dir", 0755) && put("first/dir/a", "1", 0)
          && put("first/dir.~0~/a", "22", 0) && holds("first/dir/a", "1") && holds("first/dir.~0~/a", "22") && gone("first/Dir/a"), "folders");
    check(!unlink("first/dir/a") && !unlink("first/dir.~0~/a") && !rmdir("first/dir") && !rmdir("first/dir.~0~") && !rmdir("first/Dir"), "remove the folders");
    check(!unlink("first/foo") && holds("first/foo.~0~", "L") && !unlink("first/foo.~0~") && holds("first/Foo", "U")
          && !unlink("first/Foo") && !rmdir("first"), "remove the first folder");
    /* The volume would find each of these for the other, too. */
    check(put("Last/bAR.~0~", "b", 0) && put("Last/Bar", "B", 0) && put("Last/bar", "bar", O_TRUNC) && put("Last/BAR.~A~", "hex", 0)
          && holds("Last/bAR.~0~", "b") && holds("Last/Bar", "B") && holds("Last/bar", "bar") && holds("Last/BAR.~A~", "hex")
          && gone("Last/bar.~0~") && gone("Last/BAR.~a~"), "other digits and letters");
    check(!unlink("Last/bAR.~0~") && !unlink("Last/Bar") && !unlink("Last/bar") && !unlink("Last/BAR.~A~"), "remove those too");
    int at = open("Last", O_RDONLY | O_DIRECTORY);
    check(at >= 0 && !mkdirat(at, "sub.~0~", 0755) && !mkdirat(at, "Sub", 0755) && !mkdirat(at, "sub", 0755), "by a descriptor");
    int in = openat(at, "sub.~0~", O_RDONLY | O_DIRECTORY);
    int f = openat(in, "x", O_WRONLY | O_CREAT, 0644);
    check(f >= 0 && !close(f) && !access("Last/sub.~0~/x", F_OK) && access("Last/sub/x", F_OK) && access("Last/Sub/x", F_OK), "in such a folder");
    char where[128] = "";
    check(!fchdir(in) && getcwd(where, sizeof where) && !strcmp(where, PLACE "/Last/sub.~0~") && !unlink("x") && !chdir(PLACE), "its name");
    check(!symlink("sub.~0~", "Last/way") && put("Last/way/y", "y", 0) && holds("Last/sub.~0~/y", "y") && !unlink("Last/way/y")
          && !unlink("Last/way"), "through a link");
    check(!mkfifo("Last/sub/p.~0~", 0600) && LIST("Last/sub", "p.~0~") && !unlink("Last/sub/p.~0~"), "a pipe");
    close(in), close(at);
    check(!rmdir("Last/sub.~0~") && !rmdir("Last/sub") && !rmdir("Last/Sub"), "remove the folders again");
    check(!unlink("Last/foo.~0~") && !unlink("Last/Foo") && !rmdir("Last"), "remove the last one");
}

/* A file that Linux programs did not make. None may write over it. */
static int found(const char *dir) {
    if (chdir(dir)) { perror("linux_case_new: FAILED folder"); return 1; }
    check(holds("foo.~0~", "L") && gone("foo") && LIST(".", "foo.~0~"), "the file that was there");
    check(put("Foo", "U", 0) && gone("foo"), "one name is no problem");
    check(!put("foo", "low", O_TRUNC) && errno == EEXIST, "the second is refused");
    check(!put("tmp", "t", 0) || (rename("tmp", "foo") && errno == EEXIST && holds("tmp", "t")), "also by renaming");
    check(mkdir("foo", 0755) && symlink("Foo", "foo") && link("Foo", "foo"), "and in every other way");
    check(holds("foo.~0~", "L") && holds("Foo", "U") && gone("foo") && LIST(".", "foo.~0~", "Foo", "tmp"), "nothing is lost");
    check(!rename("foo.~0~", "kept") && put("foo", "low", 0) && holds("Foo", "U") && holds("foo", "low") && holds("kept", "L"),
          "with another name for it there is room");
    if (!failures) puts("linux_case_new: PASS found");
    return failures != 0;
}

int main(int argc, char **argv) {
    if (argc > 2 && !strcmp(argv[1], "found")) return found(argv[2]);
    if (argc > 1 && !strcmp(argv[1], "user")) return user();
    if (argc > 1) {
        kept();
        if (!failures) puts("linux_case_new: PASS again");
        return failures != 0;
    }
    if (mkdir(PLACE, 0755) || chdir(PLACE)) { perror("linux_case_new: FAILED folder"); return 1; }
    check(put("Index.new", "A", O_TRUNC), "first");
    check(gone("index.new") && access("INDEX.NEW", F_OK), "another case is not there");
    check(open("index.new", O_RDONLY) < 0 && errno == ENOENT, "nor can it be opened");
    check(put("index.new", "BB", O_TRUNC | O_EXCL), "second, exclusive");
    check(put("INDEX.new", "CCC", 0), "third");
    check(open("index.new", O_CREAT | O_EXCL | O_WRONLY, 0644) < 0 && errno == EEXIST, "exclusive on one that is there");
    struct stat a, b;
    check(!stat("Index.new", &a) && !stat("index.new", &b) && a.st_ino != b.st_ino, "two inodes");

    /* What dpkg does with a package that has such a pair. */
    check(put("Page.html.new", "P", 0) && put("page.html.new", "pp", 0), "unpack");
    check(!rename("Page.html.new", "Page.html") && !rename("page.html.new", "page.html"), "rename both");
    check(holds("Page.html", "P") && holds("page.html", "pp") && gone("page.html.new"), "both arrived");
    check(!unlink("Page.html") && holds("page.html", "pp") && gone("Page.html"), "one goes, the other stays");
    check(put("Page.html", "new", 0) && holds("page.html", "pp"), "and comes back");
    check(!unlink("page.html") && !unlink("Page.html"), "remove both");

    /* Every other way to make a name. */
    check(put("Other", "x", 0) && !symlink("Other", "other") && holds("other", "x"), "symbolic link");
    check(!link("Other", "OTHER") && holds("OTHER", "x") && !stat("OTHER", &a) && !stat("Other", &b) && a.st_ino == b.st_ino, "hard link");
    check(gone("oTHER"), "another case of a hard link");
    check(!mkfifo("OtHer", 0600) && !stat("OtHer", &a) && S_ISFIFO(a.st_mode), "pipe");
    struct sockaddr_un at = {.sun_family = AF_UNIX, .sun_path = "oTher"};
    int s = socket(AF_UNIX, SOCK_STREAM, 0);
    check(s >= 0 && !bind(s, (void *)&at, sizeof at) && !stat("oTher", &a) && S_ISSOCK(a.st_mode), "socket");
    check(holds("Other", "x") && holds("OTHER", "x"), "files beside them");
    check(!unlink("other") && !unlink("OTHER") && !unlink("OtHer") && !unlink("oTher") && !unlink("Other"), "remove them");
    close(s);

    /* Folders, and one that moves with such names in it. */
    check(!mkdir("Work", 0755) && !mkdir("Work/Dir", 0755) && !mkdir("Work/dir", 0755), "two folders");
    check(mkdir("Work/dir", 0755) && errno == EEXIST, "a folder that is there");
    check(put("Work/Dir/Readme", "1", 0) && put("Work/dir/readme", "2", 0) && put("Work/dir/Readme", "3", 0), "files in them");
    check(!rename("Work", "Moved") && LIST("Moved", "Dir", "dir") && LIST("Moved/dir", "readme", "Readme"), "after a move");
    char cwd[128] = "";
    check(!chdir("Moved/dir") && getcwd(cwd, sizeof cwd) && !strcmp(cwd, PLACE "/Moved/dir"), "current folder");
    check(!chdir(PLACE), "back");

    /* The step of GNU tar from a folder into one below it. The kernel may refuse
     * it with ENOSYS, and tar goes on with openat. */
    struct { unsigned long long flags, mode, resolve; } how = {O_PATH | O_DIRECTORY | O_NOFOLLOW, 0, 8 /* BENEATH */};
    int top = open(PLACE, O_RDONLY | O_DIRECTORY);
    check(top >= 0 && !mkdir("Step", 0755) && !stat("Step", &a), "folder for a step");
    int step = syscall(437 /* openat2 */, top, "step", &how, sizeof how);
    check(step < 0 && (errno == ENOENT || errno == ENOSYS), "a step into another case");
    step = syscall(437, top, "Step", &how, sizeof how);
    check(step < 0 ? errno == ENOSYS : !fstat(step, &b) && a.st_ino == b.st_ino && !close(step), "a step into the folder");
    check(!mkdir("step", 0755) && !stat("step", &a), "both");
    step = syscall(437, top, "step", &how, sizeof how);
    check(step < 0 ? errno == ENOSYS : !fstat(step, &b) && a.st_ino == b.st_ino && !close(step), "a step into the second");
    check(!close(top) && !rmdir("Step") && !rmdir("step"), "remove both folders");

    /* A line break in the name of a folder, and names in the root itself. */
    check(!mkdir("line\nbreak", 0755) && put("line\nbreak/Key", "K", 0) && put("line\nbreak/key", "kk", 0)
          && !unlink("line\nbreak/Key") && holds("line\nbreak/key", "kk") && gone("line\nbreak/Key")
          && LIST("line\nbreak", "key"), "a folder with a line break");
    check(!unlink("line\nbreak/key") && !rmdir("line\nbreak"), "remove it");
    check(put("/Case-Root", "R", 0) && !put("/case-root", "rr", 0) && errno == EEXIST
          && holds("/Case-Root", "R") && gone("/case-root") && !unlink("/Case-Root"), "refused directly in the root");

    /* Letters beyond A to Z do not fold. */
    check(put("Äpfel", "1", 0) && put("äpfel", "22", 0) && put("CAFÉ", "3", 0) && put("café", "44", 0) && put("cafÉ", "555", 0),
          "umlauts and accents");
    check(holds("Äpfel", "1") && holds("äpfel", "22") && holds("CAFÉ", "3") && holds("café", "44") && holds("cafÉ", "555"),
          "their content");
    check(!unlink("Äpfel") && !unlink("äpfel") && !unlink("CAFÉ") && !unlink("café") && !unlink("cafÉ"), "remove those");

    /* The longest name has no room for the suffix. It must not hit the other. */
    char big[256], small[256];
    memset(big, 'L', 255), memset(small, 'l', 255), big[255] = small[255] = 0;
    check(put(big, "big", 0) && !put(small, "small", O_TRUNC) && holds(big, "big") && !unlink(big), "longest name");

    /* Two that differ only near the end. */
    memset(big, 'L', 200), big[200] = 0;
    strcpy(small, big), small[199] = 'l';
    check(put(big, "big", 0) && gone(small) && put(small, "small", O_TRUNC) && holds(big, "big") && holds(small, "small")
          && !unlink(big) && holds(small, "small") && gone(big) && !unlink(small), "long names");

    lookalikes();

    /* Where others may make files, they could make the stored name. So there is
     * no second file, but none is written over either. */
    check(!mkdir("open", 0755) && !chmod("open", 0777) && put("open/One", "1", 0), "a folder for all");
    check(!put("open/one", "22", O_TRUNC) && errno == EEXIST && mkdir("open/one", 0755) && errno == EEXIST
          && holds("open/One", "1") && gone("open/one"), "refuses the second name");
    check(put("open/one.~1~", "backup", 0) && holds("open/one.~1~", "backup") && LIST("open", "One", "one.~1~")
          && !unlink("open/one.~1~"), "but not a numbered backup");
    check(!chmod("open", 0755) && put("open/one", "22", 0) && holds("open/One", "1") && holds("open/one", "22"), "until it is closed");
    check(!unlink("open/one") && !unlink("open/One") && !rmdir("open"), "remove it");

    /* A new spelling of the same file needs no second one. */
    check(put("Ab", "s", 0) && !rename("Ab", "ab") && holds("ab", "s") && gone("Ab"), "new spelling");
    check(!rename("ab", "Ab") && holds("Ab", "s") && gone("ab") && !unlink("Ab"), "and back");

    /* Two at the same moment. */
    int mixed = 0;
    for (int i = 0; i < 200; i++) {
        pthread_t t[2];
        void *ok[2];
        snprintf(race[0], sizeof race[0], "RACE%d", i);
        snprintf(race[1], sizeof race[1], "race%d", i);
        pthread_barrier_init(&start, 0, 2);
        for (long k = 0; k < 2; k++) pthread_create(&t[k], 0, racer, (void *)k);
        for (int k = 0; k < 2; k++) pthread_join(t[k], &ok[k]);
        mixed += !ok[0] || !ok[1] || !holds(race[0], "UPPER!") || !holds(race[1], "lower");
        unlink(race[0]);
        unlink(race[1]);
    }
    if (mixed) printf("  %d of 200 pairs\n", mixed);
    check(!mixed, "two programs at the same moment");
    kept();
    if (!failures) puts("linux_case_new: PASS");
    return failures != 0;
}
