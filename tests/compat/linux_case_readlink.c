/* Check the caseprobe fixture in lxe_apt_case.py. Pass /usr/bin and the
 * relative target (nproc before the upgrade, test afterwards), or /usr/share,
 * the target of pair and the target of PAIR. */
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <stdio.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>

static int failures;

static void probe(int dir, const char *name, const char *target, size_t limit) {
    char buf[256];
    memset(buf, '#', sizeof(buf));
    ssize_t n = dir == AT_FDCWD ? readlink(name, buf, limit)
                                : readlinkat(dir, name, buf, limit);
    int err = errno;
    size_t want = target ? strlen(target) : 0;
    if (want > limit) want = limit;
    int ok = target ? n == (ssize_t)want && !memcmp(buf, target, want) && buf[want] == '#'
                    : n == -1 && err == EINVAL;
    printf("%s %s limit=%zu result=%zd errno=%d %s\n",
           dir == AT_FDCWD ? "readlink" : "readlinkat", name, limit, n,
           n < 0 ? err : 0, ok ? "OK" : "FAILED");
    if (!ok && target && n >= 0 && (size_t)n <= limit) {
        printf("target expected=%.*s actual=%.*s sentinel=%s\n",
               (int)want, target, (int)n, buf, buf[n] == '#' ? "intact" : "changed");
    }
    failures += !ok;
}

int main(int argc, char **argv) {
    if ((argc != 3 && argc != 4) || chdir(argv[1])) return 2;
    for (int i = 2; i < argc; ++i)
        if (!argv[i][0] || strlen(argv[i]) >= 256) return 2;
    int pair = argc == 4;
    const char *lower = pair ? "caseprobe/pair" : "head";
    const char *upper = pair ? "caseprobe/PAIR" : "HEAD";
    const char *lower_target = pair ? argv[2] : NULL;
    const char *upper_target = argv[argc - 1];
    int dir = open(".", O_DIRECTORY | O_RDONLY);
    struct stat first, second;
    if (dir < 0 || lstat(lower, &first) ||
        (pair ? !S_ISLNK(first.st_mode) : !S_ISREG(first.st_mode)) ||
        lstat(upper, &second) || !S_ISLNK(second.st_mode)) {
        puts("linux_case_readlink: wrong fixture");
        return 2;
    }
    probe(AT_FDCWD, lower, lower_target, 255);
    probe(AT_FDCWD, upper, upper_target, 255);
    if (pair) {
        // Keep the alias in the syscall path. chdir into it would hide the lookup.
        probe(AT_FDCWD, "casealias/pair", lower_target, 255);
        probe(AT_FDCWD, "casealias/PAIR", upper_target, 255);
    }
    if (chdir("/")) return 2;
    probe(dir, lower, lower_target, 255);
    probe(dir, upper, upper_target, 255);
    probe(dir, upper, upper_target, 2);
    if (pair) {
        probe(dir, lower, lower_target, 2);
        probe(dir, "casealias/pair", lower_target, 255);
        probe(dir, "casealias/PAIR", upper_target, 255);
    }
    close(dir);
    if (failures) return 1;
    puts("linux_case_readlink: PASS");
    return 0;
}
