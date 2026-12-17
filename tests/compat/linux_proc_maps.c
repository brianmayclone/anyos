#define _GNU_SOURCE
#include <fcntl.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <unistd.h>

#define CHECK(expr) do { if (!(expr)) { perror(#expr); return 1; } } while (0)

static int mapping(void *at, const char *perms, const char *path, unsigned long off) {
    FILE *f = fopen("/proc/self/maps", "r");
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
    puts("LXE_MAPS_OK");
    return 0;
}
