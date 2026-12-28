// SPDX-License-Identifier: MIT
// Only root gives files away; an owner can choose one of their own groups.
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <ftw.h>
#include <grp.h>
#include <stdio.h>
#include <stdlib.h>
#include <sys/stat.h>
#include <sys/wait.h>
#include <unistd.h>

#define DIR_ "/var/tmp/chown"
static int failed;

static void check(int ok, const char *what) {
    if (!ok) { printf("linux_chown: FAIL %s (errno %d)\n", what, errno); failed = 1; }
}
static void make(const char *path, uid_t uid, gid_t gid) {
    int fd = open(path, O_CREAT | O_WRONLY, 0644);
    check(fd >= 0 && fchown(fd, uid, gid) == 0, path);
    close(fd);
}
static int owned(const char *path, uid_t uid, gid_t gid) {
    struct stat st;
    return lstat(path, &st) == 0 && st.st_uid == uid && st.st_gid == gid;
}
// Without a shell: the small guest of --pressure has none.
static int discard(const char *path, const struct stat *st, int type, struct FTW *walk) {
    (void)st; (void)type; (void)walk;
    return remove(path);
}
static int refused(int result) { return result == -1 && errno == EPERM; }

static void user(void) {
    gid_t extra = 1005;
    check(!setgroups(1, &extra) && !setresgid(1000, 1000, 1000) && !setresuid(1000, 1000, 1000), "become a user");
    check(refused(chown("other", 1000, 1000)), "take a file");
    check(refused(chown("other", -1, 1000)), "take the group of a file");
    check(refused(fchownat(AT_FDCWD, "other", 1000, 1000, 0)), "take a file with fchownat");
    int fd = open("other", O_RDONLY);
    check(fd >= 0 && refused(fchown(fd, 1000, 1000)), "take an open file");
    check(refused(fchownat(fd, "", 1000, 1000, AT_EMPTY_PATH)), "take an open file by number");
    close(fd);
    check(refused(chown("link", 1000, 1000)), "take a file through a link");
    check(refused(chown("dir/other", 1000, 1000)), "take a file in a linked directory");
    check(refused(chown("system", 1000, 1000)) || owned("system", 1000, 0), "file of root");
    check(refused(chown("mine", 1001, -1)), "give a file away");
    check(refused(chown("mine", 0, 0)), "give a file to root");
    check(refused(chown("mine", -1, 1001)), "a foreign group");
    check(chown("other", -1, -1) == 0, "change nothing");
    check(chown("mine", 1000, 1000) == 0, "keep the owner");
    check(chown("mine", -1, 1005) == 0 && owned("mine", 1000, 1005), "an own group");
    check(chown("mine", 65536, -1) == -1, "a number that is too large");
    fd = open("new", O_CREAT | O_WRONLY, 0600);
    check(fd >= 0 && fchown(fd, 1000, 1000) == 0, "a new file");
    _exit(failed);
}

int main(void) {
    int status;
    setvbuf(stdout, 0, _IONBF, 0);
    if (geteuid()) { puts("linux_chown: FAIL needs root"); return 1; }
    nftw(DIR_, discard, 8, FTW_DEPTH | FTW_PHYS);  // from an earlier run
    check(!mkdir(DIR_, 0777) && !chmod(DIR_, 0777) && !chdir(DIR_), "directory");
    make("other", 1002, 1002);
    make("system", 0, 0);
    make("mine", 1000, 1000);
    check(!mkdir("real", 0777) && !symlink("real", "dir"), "linked directory");
    make("real/other", 1002, 1002);
    check(!symlink("other", "link") && !lchown("link", 1000, 1000), "link of the user");
    check(owned("link", 1000, 1000) && owned("other", 1002, 1002), "lchown changes only the link");
    pid_t child = fork();
    if (!child) user();
    check(waitpid(child, &status, 0) == child && !status, "checks as a user");
    check(owned("other", 1002, 1002) && owned("real/other", 1002, 1002), "owners are unchanged");
    check(owned("system", 0, 0), "root keeps its file");
    check(!chown("link", 1003, 1003) && owned("other", 1003, 1003) && owned("link", 1000, 1000), "chown follows a link");
    check(!chown("dir/other", 1003, -1) && owned("real/other", 1003, 1002), "root gives a file away");
    // Linux keeps all 32 bits, a file system with 16-bit owners shows nobody.
    check(!chown("real/other", 1001330000, 1001330000)
          && (owned("real/other", 1001330000, 1001330000) || owned("real/other", 65534, 65534)), "a number above 16 bits");
    puts(failed ? "linux_chown: FAIL" : "linux_chown: PASS");
    return failed;
}
