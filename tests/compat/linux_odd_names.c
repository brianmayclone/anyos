/* Names with characters that exFAT forbids look the same to Linux programs
 * after a new lookup, a listing, a rename and a hard link.
 * linux_odd_names FOLDER creates the folder and leaves one file for
 * fsck.exfat behind. A second run finds that file again.
 */
#include <dirent.h>
#include <errno.h>
#include <fcntl.h>
#include <stdio.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>

#define CHECK(ok) do { if (!(ok)) { perror("linux_odd_names: " #ok); return 1; } } while (0)

static const char *names[] = {"File::Find.3pm", "a\\x2db.slice", "what?", "\"quoted\"", "<x>|y*", "tab\there"};
#define COUNT (int)(sizeof(names) / sizeof(*names))

/* How often the folder lists this name. */
static int listed(const char *name) {
    int count = 0;
    DIR *dir = opendir(".");
    if (!dir) return -1;
    for (struct dirent *e; (e = readdir(dir));) count += !strcmp(e->d_name, name);
    closedir(dir);
    return count;
}

int main(int argc, char **argv) {
    struct stat a, b;
    char data[8];
    CHECK(argc == 2);
    if (mkdir(argv[1], 0755)) {
        CHECK(errno == EEXIST && !chdir(argv[1]) && listed(names[0]) == 1 && !unlink(names[0]));
    } else {
        CHECK(!chdir(argv[1]));
    }
    for (int i = 0; i < COUNT; i++) {
        int fd = open(names[i], O_CREAT | O_EXCL | O_RDWR, 0644);
        CHECK(fd >= 0 && write(fd, &i, 1) == 1 && !close(fd));
        CHECK(open(names[i], O_CREAT | O_EXCL, 0644) < 0);
        CHECK(listed(names[i]) == 1);
        CHECK((fd = open(names[i], O_RDONLY)) >= 0 && read(fd, data, 8) == 1 && data[0] == i && !close(fd));
    }
    CHECK(!mkdir("d:1", 0755) && !rename("what?", "d:1/why?") && !access("d:1/why?", F_OK));
    CHECK(listed("what?") == 0);
    CHECK(!link("<x>|y*", "d:1/x|y") && !stat("<x>|y*", &a) && !stat("d:1/x|y", &b));
    CHECK(a.st_ino == b.st_ino && a.st_nlink == 2);
    CHECK(!symlink("File::Find.3pm", "to:it") && !stat("to:it", &a) && a.st_size == 1);
    CHECK(!unlink("d:1/why?") && !unlink("d:1/x|y") && !rmdir("d:1"));
    for (int i = 1; i < COUNT; i++) CHECK(i == 2 || !unlink(names[i]));
    CHECK(!unlink("to:it") && listed(names[0]) == 1);
    puts("linux_odd_names: PASS");
    return 0;
}
