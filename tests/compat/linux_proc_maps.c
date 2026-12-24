#define _GNU_SOURCE
#include <fcntl.h>
#include <linux/capability.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/prctl.h>
#include <sys/syscall.h>
#include <sys/wait.h>
#include <unistd.h>

#define CHECK(expr) do { if (!(expr)) { perror(#expr); return 1; } } while (0)

static char maps[32] = "/proc/self/maps";

static int mapping(void *at, const char *perms, const char *path, unsigned long off) {
    FILE *f = fopen(maps, "r");
    if (!f) return 0;
    unsigned long addr = (unsigned long)at;
    char line[1024], mode[5];
    int ok = 0;
    while (fgets(line, sizeof line, f)) {
        unsigned long start, end, offset;
        if (sscanf(line, "%lx-%lx %4s %lx", &start, &end, mode, &offset) == 4 &&
            start <= addr && addr < end) {
            ok = !strcmp(mode, perms) && (!path || (strstr(line, path) && offset == off));
            break;
        }
    }
    fclose(f);
    return ok;
}

// A debugger looks for the libraries of the program it started.
static int other_process(void) {
    int ready[2], go[2], status;
    char byte;
    CHECK(pipe(ready) == 0 && pipe(go) == 0);
    pid_t child = fork();
    CHECK(child >= 0);
    if (!child) {
        int fd = open("/opt/maptest", O_RDONLY);
        char *p = mmap((void *)0x230000000, 4096, PROT_READ, MAP_PRIVATE | MAP_FIXED, fd, 0);
        if (p == MAP_FAILED || write(ready[1], "1", 1) != 1 || read(go[0], &byte, 1) != 1) _exit(1);
        // From here on it does not want to be looked at.
        if (prctl(PR_SET_DUMPABLE, 0) || write(ready[1], "2", 1) != 1) _exit(2);
        if (read(go[0], &byte, 1) != 1) _exit(3);
        _exit(0);
    }
    void *there = (void *)0x230000000;
    CHECK(read(ready[0], &byte, 1) == 1);
    CHECK(!mapping(there, "r--p", "/opt/maptest", 0)); // not in this process
    snprintf(maps, sizeof maps, "/proc/%d/maps", child);
    CHECK(mapping(there, "r--p", "/opt/maptest", 0));
    int early = open(maps, O_RDONLY);
    CHECK(early >= 0);
    CHECK(write(go[1], "1", 1) == 1 && read(ready[0], &byte, 1) == 1);
    if (geteuid()) CHECK(open(maps, O_RDONLY) < 0);
    CHECK(write(go[1], "2", 1) == 1 && waitpid(child, &status, 0) == child && status == 0);
    CHECK(read(early, &byte, 1) <= 0); // it is gone
    CHECK(open(maps, O_RDONLY) < 0);
    strcpy(maps, "/proc/self/maps");
    return close(early);
}

// Nobody else sees the layout: no other user, and nobody with fewer rights.
static int strangers(void) {
    int status;
    if (geteuid()) return 0; // only the administrator can become somebody else
    snprintf(maps, sizeof maps, "/proc/%d/maps", getpid());
    for (int weaker = 0; weaker < 2; ++weaker) {
        pid_t child = fork();
        CHECK(child >= 0);
        if (!child) {
            int fd = open(maps, O_RDONLY);
            if (fd < 0) _exit(1); // as the same user with the same rights it may
            if (weaker) {
                struct __user_cap_header_struct head = {_LINUX_CAPABILITY_VERSION_3, 0};
                struct __user_cap_data_struct none[2] = {{0}};
                if (syscall(SYS_capset, &head, none)) _exit(2);
            } else if (setresgid(1000, 1000, 1000) || setresuid(1000, 1000, 1000)) {
                _exit(3);
            }
            _exit(open(maps, O_RDONLY) < 0 ? 0 : 4);
        }
        CHECK(waitpid(child, &status, 0) == child);
        if (status) {
            printf("%s: %d\n", weaker ? "fewer rights" : "other user", WEXITSTATUS(status));
            return 1;
        }
    }
    strcpy(maps, "/proc/self/maps");
    return 0;
}

int main(void) {
    int fd = open("/proc/self/maps", O_RDONLY);
    CHECK(fd >= 0);
    CHECK(mapping(&fd, "rw-p", "[stack]", 0));
    CHECK(mapping(main, "r-xp", NULL, 0));
    CHECK(close(fd) == 0);
    fd = open("/opt/maptest", O_RDONLY);
    CHECK(fd >= 0);
    char *p = mmap(NULL, 12288, PROT_READ, MAP_PRIVATE, fd, 0);
    CHECK(p != MAP_FAILED && close(fd) == 0);
    CHECK(mapping(p, "r--p", "/opt/maptest", 0));
    CHECK(mprotect(p+4096, 4096, PROT_NONE) == 0);
    CHECK(mapping(p+4096, "---p", "/opt/maptest", 4096));
    CHECK(munmap(p+4096, 4096) == 0);
    CHECK(!mapping(p+4096, "---p", "/opt/maptest", 4096));
    CHECK(mapping(p+8192, "r--p", "/opt/maptest", 8192));
    CHECK(munmap(p, 4096) == 0 && munmap(p+8192, 4096) == 0);
    if (other_process() || strangers()) return 1;
    puts("LXE_MAPS_OK");
    return 0;
}
