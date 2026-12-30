// SPDX-License-Identifier: MIT
// The six folders of the user in the home folder of Linux programs are those
// in /Users/NAME. Run it as `lxe run --user`.
// linux_user_folders NAME: check, NAME is the folder in /Users.
// linux_user_folders seen FILE: FILE is missing now, a native program makes it.
#define _GNU_SOURCE
#include <dirent.h>
#include <errno.h>
#include <fcntl.h>
#include <sched.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mount.h>
#include <sys/stat.h>
#include <sys/syscall.h>
#include <sys/wait.h>
#include <unistd.h>

static int failures;
#define CHECK(x) do { errno = 0; if (!(x)) { printf("failed line %d: %s (errno %d)\n", __LINE__, #x, errno); failures++; } } while (0)

static int put(const char *path, const char *text) {
    int fd = open(path, O_CREAT | O_TRUNC | O_WRONLY, 0644), ok;
    if (fd < 0) return 0;
    ok = write(fd, text, strlen(text)) == (ssize_t)strlen(text);
    return !close(fd) && ok;
}

static int has(const char *path, const char *text) {
    char data[256] = {0};
    int fd = open(path, O_RDONLY);
    if (fd < 0) return 0;
    ssize_t n = read(fd, data, sizeof data - 1);
    close(fd);
    return n >= 0 && !strcmp(data, text);
}

static int listed(const char *dir, const char *name) {
    int found = 0;
    DIR *d = opendir(dir);
    for (struct dirent *e; d && (e = readdir(d));) found |= !strcmp(e->d_name, name);
    if (d) closedir(d);
    return found;
}

static int gone(const char *path) {
    struct stat st;
    return lstat(path, &st) && errno == ENOENT;
}

static int runs(const char *path) {
    int status = -1;
    pid_t child = fork();
    if (!child) { execl(path, path, (char *)0); _exit(99); }
    waitpid(child, &status, 0);
    return WIFEXITED(status) ? WEXITSTATUS(status) : -1;
}

// A browser shuts its programs into a tree of their own.
static int in_a_sandbox(const char *home) {
    char path[300], name[300] = {0}, link[64], map[64];
    int user = getuid();
    if (unshare(CLONE_NEWUSER | CLONE_NEWNS)) { printf("no namespaces here (errno %d)\n", errno); return 0; }
    snprintf(map, sizeof map, "%d %d 1", user, user);
    int ids = open("/proc/self/uid_map", O_WRONLY);
    CHECK(ids >= 0 && write(ids, map, strlen(map)) > 0);
    close(ids);
    CHECK(!mount(0, "/", 0, MS_REC | MS_PRIVATE, 0));
    // In the order of bubblewrap
    CHECK(!mount("tmpfs", "/tmp", "tmpfs", MS_NOSUID | MS_NODEV, 0) && !chdir("/tmp"));
    CHECK(!mkdir("new", 0755) && !mount("new", "new", 0, MS_BIND | MS_REC, 0) && !mkdir("old", 0755));
    CHECK(!syscall(SYS_pivot_root, "/tmp", "old") && !chdir("/"));
    snprintf(path, sizeof path, "/old%s", home);
    CHECK(!mkdir("/new/home", 0755) && !mkdir("/new/proc", 0755));
    CHECK(!mount(path, "/new/home", 0, MS_BIND | MS_REC, 0));
    CHECK(!mount("/old/proc", "/new/proc", 0, MS_BIND | MS_REC, 0));
    CHECK(!mount("old", "old", 0, MS_REC | MS_PRIVATE | MS_SILENT, 0) || errno == EINVAL);
    CHECK(!umount2("old", MNT_DETACH));
    CHECK(!chdir("/new") && !syscall(SYS_pivot_root, ".", ".") && !umount2(".", MNT_DETACH) && !chdir("/"));
    CHECK(put("/home/Downloads/uf-box", "box"));
    CHECK(has("/home/Downloads/uf-one", "one"));
    CHECK(!rename("/home/Downloads/uf-box", "/home/Downloads/uf-box2") && has("/home/Downloads/uf-box2", "box"));
    int fd = open("/home/Downloads/uf-box2", O_RDONLY);
    snprintf(link, sizeof link, "/proc/self/fd/%d", fd);
    CHECK(fd >= 0 && readlink(link, name, sizeof name - 1) > 0 && !strcmp(name, "/home/Downloads/uf-box2"));
    if (*name && strcmp(name, "/home/Downloads/uf-box2")) printf("it is %s\n", name);
    CHECK(!unlink("/home/Downloads/uf-box2"));
    return failures;
}

static int opens(const char *path)
{
    int fd = open(path, O_RDONLY);
    return fd < 0 ? errno : close(fd);
}

// What one account puts into the folder of all must not lead another one to
// its own files, whoever comes first. Root cannot become the user of the
// administrator, so these are steps of programs that are started in turn:
// 1 and 3 by the administrator, 2 and 4 by root, for the first account.
static int accounts(int step)
{
    enum { ADMIN = 59999, USER = 1000 };
    static const char *links[] = { "/Users/Shared/uf-first", "/Users/Shared/uf-second", "/Users/Shared/uf-bad" };
    const char *open_file = "/var/tmp/uf-open", *late = "/var/tmp/uf-late", *secret = "/home/lxe-0/Documents/uf-secret";
    if (step % 2 == 0) {
        CHECK(opens("/Users") == ENOENT || step == 4);
        CHECK(!setresgid(USER, USER, USER) && !setresuid(USER, USER, USER));
    }
    CHECK(getuid() == (step % 2 ? ADMIN : USER));
    switch (step) {
    case 1:
        CHECK(put(open_file, "open") && !chmod(open_file, 0644));
        CHECK(put(secret, "secret") && !chmod(secret, 0600));
        CHECK(opens("/Users/root") == 0 && opens("/Users/brian") == ENOENT && opens(links[0]) == ENOENT);
        break;
    case 2:
        CHECK(opens("/Users/root") == ENOENT && opens("/Users/brian") == 0);
        CHECK(!symlink(open_file, links[0]) && !symlink(open_file, links[1]) && !symlink(secret, links[2]));
        CHECK(opens(links[0]) == 0 && opens(links[2]) == EACCES && opens(secret) == EACCES);
        // The link of the caller itself, to something that comes later
        CHECK(!symlink(late, "/Users/Shared/uf-late") && opens("/Users/Shared/uf-late") == ENOENT);
        CHECK(put(late, "late") && opens("/Users/Shared/uf-late") == 0);
        CHECK(!unlink(late) && !unlink("/Users/Shared/uf-late"));
        break;
    case 3:
        CHECK(opens("/Users/root") == 0 && opens("/Users/brian") == ENOENT);
        CHECK(opens(open_file) == 0 && opens(secret) == 0);
        for (int i = 0; i < 3; i++) CHECK(opens(links[i]) == EACCES);
        CHECK(!unlink(secret) && !unlink(open_file) && put(open_file, "open") && !chmod(open_file, 0644));
        break;
    case 4:
        CHECK(opens("/Users/root") == ENOENT && opens("/Users/brian") == 0);
        CHECK(opens(links[0]) == 0 && opens(links[1]) == 0);
        for (int i = 0; i < 3; i++) CHECK(!unlink(links[i]));
        break;
    }
    puts(failures ? "USER ACCOUNTS FAILED" : "USER ACCOUNTS PASS");
    return failures != 0;
}

int main(int argc, char **argv) {
    // The pressure guest has no Linux base and therefore no /bin/sh.
    static const char probe[] = "#!/opt/linux_user_folders --interpret\nexit 7\n";
    if (argc > 1 && !strcmp(argv[1], "--interpret"))
        return argc == 3 && has(argv[2], probe) ? 7 : 98;
    static const char *folders[] = { "Desktop", "Documents", "Downloads", "Music", "Pictures", "Videos" };
    char home[64], real[128], path[300], other[300], name[300] = {0};
    struct stat a, b;
    if (argc > 2 && !strcmp(argv[1], "accounts")) return accounts(atoi(argv[2]));
    if (argc > 2 && !strcmp(argv[1], "seen")) {
        if (!gone(argv[2])) return puts("it is there already"), 1;
        puts("WAITING");
        fflush(stdout);
        for (int i = 0; i < 100; i++, usleep(200000))
            if (!lstat(argv[2], &a)) return puts("USER FOLDERS SEEN"), 0;
        return puts("not seen"), 1;
    }
    if (argc < 2) return 2;
    snprintf(home, sizeof home, "%s", getenv("HOME") ? getenv("HOME") : "");
    snprintf(real, sizeof real, "/Users/%s", argv[1]);
    printf("home %s, user %d\n", home, getuid());
    CHECK(!chdir(home));
    for (int i = 0; i < 6; i++) {
        CHECK(listed(".", folders[i]));
        CHECK(!stat(folders[i], &a) && S_ISDIR(a.st_mode));
        snprintf(path, sizeof path, "%s/%s", real, folders[i]);
        CHECK(!stat(path, &b) && a.st_ino == b.st_ino && a.st_dev == b.st_dev);
        CHECK(rmdir(folders[i]) && errno == EBUSY);
        CHECK(rename(folders[i], "uf-other") && errno == EBUSY);
    }
    // One file, whatever name opened it.
    CHECK(put("Downloads/uf-one", "one"));
    snprintf(path, sizeof path, "%s/Downloads/uf-one", real);
    snprintf(other, sizeof other, "%s/Downloads/uf-one", home);
    CHECK(has(path, "one") && !stat(path, &a) && !stat(other, &b) && a.st_ino == b.st_ino);
    int fd = open(path, O_RDONLY);
    snprintf(name, sizeof name, "/proc/self/fd/%d", fd);
    snprintf(path, sizeof path, "%s", name);
    memset(name, 0, sizeof name);
    CHECK(fd >= 0 && readlink(path, name, sizeof name - 1) > 0 && !strcmp(name, other));
    CHECK(!fstat(fd, &a) && a.st_ino == b.st_ino && a.st_dev == b.st_dev);
    close(fd);
    // The working directory, relative paths and descriptors of folders
    snprintf(path, sizeof path, "%s/Downloads", real);
    snprintf(other, sizeof other, "%s/Downloads", home);
    CHECK(!chdir(path) && getcwd(name, sizeof name) && !strcmp(name, other));
    CHECK(has("uf-one", "one") && has("../Downloads/uf-one", "one"));
    CHECK(!stat("..", &a) && !stat(home, &b) && a.st_ino == b.st_ino);
    CHECK((fd = open(".", O_RDONLY | O_DIRECTORY)) >= 0);
    int file = openat(fd, "uf-one", O_RDONLY);
    CHECK(file >= 0 && !close(file));
    CHECK(!mkdirat(fd, "uf-dir", 0755) && listed("uf-dir/..", "uf-dir") && !unlinkat(fd, "uf-dir", AT_REMOVEDIR));
    CHECK((file = openat(fd, "../Documents/uf-doc", O_CREAT | O_EXCL | O_WRONLY, 0600)) >= 0 && !close(file));
    snprintf(path, sizeof path, "%s/Documents/uf-doc", real);
    CHECK(!stat(path, &a) && !unlink(path) && gone("../Documents/uf-doc"));
    close(fd);
    // Moving in and out, as browsers do at the end of a download
    CHECK(put("uf-part", "two") && !rename("uf-part", "uf-two") && gone("uf-part") && has("uf-two", "two"));
    CHECK(!rename("uf-two", "../uf-two") && gone("uf-two") && !rename("../uf-two", "uf-two") && has("uf-two", "two"));
    CHECK(!unlink("uf-two"));
    // Links lead by their Linux names.
    CHECK(!symlink("uf-one", "uf-link") && has("uf-link", "one") && !lstat("uf-link", &a) && S_ISLNK(a.st_mode));
    CHECK(!symlink("../uf-home", "uf-out") && put("../uf-home", "home") && has("uf-out", "home"));
    CHECK(!symlink("Downloads", "../uf-german") && has("../uf-german/uf-one", "one"));
    snprintf(other, sizeof other, "%s/uf-german/uf-late", home);
    CHECK(gone(other) && put("uf-late", "late") && has(other, "late"));
    CHECK(!link("uf-one", "uf-hard") && !stat("uf-hard", &a) && a.st_nlink == 2 && !unlink("uf-one") && has("uf-hard", "one"));
    CHECK(!rename("uf-hard", "uf-one"));
    // Programs
    const char *script = argc == 3 && !strcmp(argv[2], "--pressure") ? probe : "#!/bin/sh\nexit 7\n";
    CHECK(put("uf-run", script) && runs("./uf-run") != -1);
    CHECK(!chmod("uf-run", 0755) && !stat("uf-run", &a) && (a.st_mode & 0777) == 0755 && runs("./uf-run") == 7);
    CHECK(!chmod("uf-run", 0640) && !stat("uf-run", &a) && (a.st_mode & 0777) == 0640);
    // The disk knows only one spelling. Nothing may be lost by that.
    CHECK(put("uf-case", "small") && has("UF-CASE", "small") && listed(".", "uf-case") && !listed(".", "UF-CASE"));
    CHECK(open("UF-CASE", O_CREAT | O_EXCL | O_WRONLY, 0600) < 0 && errno == EEXIST);
    // Only the own account and the folder of all, without settings
    CHECK(listed("/", "Users") && listed("/Users", argv[1]) && listed("/Users", "Shared"));
    DIR *users = opendir("/Users");
    for (struct dirent *e; users && (e = readdir(users));) {
        snprintf(path, sizeof path, "/Users/%s", e->d_name);
        CHECK(*e->d_name == '.' || !strcmp(e->d_name, argv[1]) || !strcmp(e->d_name, "Shared"));
    }
    if (users) closedir(users);
    for (int i = 0; i < 4; i++) {
        snprintf(path, sizeof path, "/Users/%s", (const char *[]){ "root", "brian", "strati", "uf-nobody" }[i]);
        if (strcmp(path, real)) CHECK(gone(path) && mkdir(path, 0700));
    }
    CHECK(rename(real, "/Users/uf-other") && errno == EBUSY);
    snprintf(path, sizeof path, "%s/.config", real);
    CHECK(gone(path) && mkdir(path, 0700));
    CHECK(put("/Users/Shared/uf-all", "all") && has("/Users/Shared/uf-all", "all") && !unlink("/Users/Shared/uf-all"));
    snprintf(path, sizeof path, "%s/uf-more", real);
    if (getuid() != 59999) {
        // Anything else in the folder of the account keeps its name.
        CHECK(!mkdir(path, 0700) && !chdir(path) && getcwd(name, sizeof name) && !strcmp(name, path));
        CHECK(!chdir("..") && listed(".", "uf-more") && !listed(".", ".config") && !rmdir(path));
    } else CHECK(mkdir(path, 0700));
    CHECK(!chdir("/"));
    int status = 1;
    pid_t child = fork();
    if (!child) { failures = 0; in_a_sandbox(home); fflush(stdout); _exit(failures != 0); }
    waitpid(child, &status, 0);
    CHECK(!status);
    CHECK(!chdir(home));
    for (int i = 0; i < 7; i++)
        unlink((const char *[]){ "Downloads/uf-one", "Downloads/uf-link", "Downloads/uf-out", "uf-home", "uf-german", "Downloads/uf-late", "Downloads/uf-run" }[i]);
    unlink("Downloads/uf-case");
    puts(failures ? "USER FOLDERS FAILED" : "USER FOLDERS PASS");
    return failures != 0;
}
