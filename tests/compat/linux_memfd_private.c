/* Private mappings of a memfd as JavaScript engines reserve their memory,
 * and the processor features in /proc/cpuinfo. */
#define _GNU_SOURCE
#include <stdio.h>
#include <string.h>
#include <sys/mman.h>
#include <unistd.h>

#define SIZE (4u << 20)
#define CHECK(c) do { if (!(c)) { printf("linux_memfd_private: FAIL line %d\n", __LINE__); return 1; } } while (0)

int main(void) {
    int fd = memfd_create("JITCode", MFD_CLOEXEC);
    CHECK(fd >= 0 && ftruncate(fd, SIZE) == 0);
    unsigned char *p = mmap(0, SIZE, PROT_NONE, MAP_PRIVATE | MAP_NORESERVE, fd, 0);
    CHECK(p != MAP_FAILED);
    CHECK(madvise(p, SIZE, MADV_DONTNEED) == 0);
    CHECK(mprotect(p, 65536, PROT_READ | PROT_WRITE) == 0);
    for (int i = 0; i < 65536; i += 4096) CHECK(p[i] == 0);
    memset(p, 7, 65536);
    char c = 1;
    CHECK(pread(fd, &c, 1, 100) == 1 && c == 0); /* private */
    CHECK(madvise(p, 65536, MADV_DONTNEED) == 0 && p[100] == 0);

    /* Contents of the file still arrive, also behind zeros. */
    CHECK(pwrite(fd, "data", 4, 8192) == 4);
    char *q = mmap(0, 16384, PROT_READ | PROT_WRITE, MAP_PRIVATE, fd, 0);
    CHECK(q != MAP_FAILED && q[0] == 0 && !memcmp(q + 8192, "data", 4));
    q[8192] = 'x';
    CHECK(pread(fd, &c, 1, 8192) == 1 && c == 'd');

    char line[4096];
    int flags = 0;
    FILE *f = fopen("/proc/cpuinfo", "r");
    CHECK(f);
    while (fgets(line, sizeof line, f))
        if (!strncmp(line, "flags", 5)) flags = strstr(line, " sse2 ") && strstr(line, " lm ");
    CHECK(flags);
    puts("linux_memfd_private: PASS");
    return 0;
}
