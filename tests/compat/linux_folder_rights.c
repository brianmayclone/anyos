/* A folder without write permission keeps its files: no new, deleted or renamed
 * names. Run it as an ordinary user: linux_folder_rights FOLDER
 */
#include <errno.h>
#include <fcntl.h>
#include <stdio.h>
#include <sys/stat.h>
#include <unistd.h>

static int bad;

static void expect(const char *what, int result, int error) {
    int seen = result < 0 ? errno : 0;
    if (seen != error) {
        bad++;
        printf("linux_folder_rights: FAILED %s: errno %d, expected %d\n", what, seen, error);
    }
}

static int touch(const char *path) {
    int fd = open(path, O_CREAT | O_WRONLY, 0644);
    return fd < 0 ? fd : close(fd);
}

int main(int argc, char **argv) {
    struct stat st;
    setvbuf(stdout, 0, _IONBF, 0);
    if (argc > 1 && chdir(argv[1])) return perror("chdir"), 2;
    if (geteuid() == 0) return puts("needs an ordinary user"), 2;
    if (mkdir("rights", 0755) || touch("rights/a") || mkdir("rights/d", 0755) || touch("free")
        || chmod("rights", 0555)) return perror("set up"), 2;
    expect("create", touch("rights/b"), EACCES);
    expect("open", touch("rights/a"), 0);
    expect("mkdir", mkdir("rights/e", 0755), EACCES);
    expect("rename", rename("rights/a", "rights/c"), EACCES);
    expect("rename out", rename("rights/a", "moved"), EACCES);
    expect("rename in", rename("free", "rights/f"), EACCES);
    expect("replace", rename("free", "rights/a"), EACCES);
    expect("link", link("rights/a", "rights/l"), EACCES);
    expect("link in", link("free", "rights/l"), EACCES);
    expect("symlink", symlink("a", "rights/s"), EACCES);
    expect("rmdir", rmdir("rights/d"), EACCES);
    expect("unlink", unlink("rights/a"), EACCES);
    /* What is there or missing counts before the rights, as mkdir -p expects. */
    expect("mkdir of an existing folder", mkdir("rights/d", 0755), EEXIST);
    expect("symlink over a file", symlink("a", "rights/a"), EEXIST);
    expect("unlink of a missing file", unlink("rights/x"), ENOENT);
    expect("rename of a missing file", rename("rights/x", "rights/y"), ENOENT);
    expect("mkdir in a writable subfolder", mkdir("rights/d/sub", 0755), 0);
    expect("file stays", stat("rights/a", &st), 0);
    chmod("rights", 0755);
    expect("create again", touch("rights/b"), 0);
    static const char *const files[] = {"rights/a", "rights/b", "rights/c", "rights/f", "rights/l",
                                        "rights/s", "free", "moved"};
    for (unsigned i = 0; i < sizeof files / sizeof *files; i++) unlink(files[i]);
    rmdir("rights/d/sub"); rmdir("rights/d"); rmdir("rights/e");
    expect("clean up", rmdir("rights"), 0);
    if (!bad) puts("linux_folder_rights: PASS");
    return bad != 0;
}
