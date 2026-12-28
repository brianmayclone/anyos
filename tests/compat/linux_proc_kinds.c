/* The kinds of files in /proc: a folder is a folder, a link to a socket leads
 * to a socket, both with stat and statx. */
#define _GNU_SOURCE
#include <dirent.h>
#include <fcntl.h>
#include <stdio.h>
#include <string.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <unistd.h>

static int kind(const char *path, mode_t wanted)
{
    struct stat plain;
    struct statx extended;
    if (stat(path, &plain) || (plain.st_mode & S_IFMT) != wanted) {
        printf("FAIL: stat %s\n", path);
        return 1;
    }
    if (statx(AT_FDCWD, path, 0, STATX_TYPE, &extended) || (extended.stx_mode & S_IFMT) != wanted) {
        printf("FAIL: statx %s\n", path);
        return 1;
    }
    return 0;
}

int main(void)
{
    int pair[2], bad = 0, found = 0;
    char path[64];
    if (socketpair(AF_UNIX, SOCK_STREAM, 0, pair)) return 1;
    snprintf(path, sizeof path, "/proc/self/fd/%d", pair[0]);
    bad |= kind(path, S_IFSOCK);
    bad |= kind("/proc/sys/kernel", S_IFDIR);
    bad |= kind("/proc/sys/kernel/random", S_IFDIR);
    bad |= kind("/proc/sys/kernel/random/boot_id", S_IFREG);
    DIR *dir = opendir("/proc/sys/kernel/random");
    for (struct dirent *entry; dir && (entry = readdir(dir));) found |= !strcmp(entry->d_name, "boot_id");
    if (!found) {
        puts("FAIL: list of /proc/sys/kernel/random");
        bad = 1;
    }
    if (!bad) puts("linux_proc_kinds: PASS");
    return bad;
}
