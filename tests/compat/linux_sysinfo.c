// SPDX-License-Identifier: MIT
// Use the guest libc directly so the host need not have i386 headers.
extern long syscall(long, ...);
extern int *__errno_location(void);
extern int printf(const char *, ...), puts(const char *);
extern int open(const char *, int, ...), close(int);
extern long read(int, void *, unsigned long);
extern void *mmap(void *, unsigned long, int, int, int, long);
extern int mprotect(void *, unsigned long, int), munmap(void *, unsigned long);
extern void exit(int) __attribute__((noreturn));

#ifdef __i386__
enum { sysinfo_nr = 116, clock_nr = 265, size = 64 };
#else
enum { sysinfo_nr = 99, clock_nr = 228, size = 112 };
#endif
struct info {
    long uptime;
    unsigned long loads[3], total, free, shared, buffers, swap, swapfree;
    unsigned short procs, pad;
    unsigned long totalhigh, freehigh;
    unsigned int unit;
#ifdef __i386__
    char reserved[8];
#endif
};
_Static_assert(sizeof(struct info) == size, "sysinfo layout");
#define ERRNO (*__errno_location())
#define CHECK(e) do { if (!(e)) { printf("SYSINFO FAIL line=%d errno=%d\n", __LINE__, ERRNO); return 1; } } while (0)

static int probe(void) {
    unsigned char *p = mmap(0, 8192, 3, 0x22, -1, 0);
    CHECK(p != (void *)-1);
    CHECK(!mprotect(p + 4096, 4096, 1));
    struct info *s = (void *)(p + 4096 - size);
    for (int i = 4095 - size; i < 4096; ++i) p[i] = 0x5a;
    long start[2], end[2];
    CHECK(!syscall(clock_nr, 1, start));
    CHECK(!syscall(sysinfo_nr, s));
    CHECK(!syscall(clock_nr, 1, end));
    CHECK(p[4095 - size] == 0x5a && !s->pad);
    CHECK(s->uptime >= start[0] && s->uptime <= end[0] + 1);
    CHECK(s->procs > 1 && s->unit && s->total && s->free <= s->total);
    CHECK(s->buffers <= s->total && s->swapfree <= s->swap);
    CHECK(s->freehigh <= s->totalhigh && s->totalhigh <= s->total);
    unsigned long long bytes = (unsigned long long)s->total * s->unit;
    int fd = open("/proc/meminfo", 0);
    CHECK(fd >= 0);
    char text[64];
    long n = read(fd, text, sizeof(text));
    CHECK(!close(fd) && n > 10);
    int i = 9; // MemTotal:
    while (i < n && text[i] == ' ') ++i;
    unsigned long long kb = 0;
    while (i < n && text[i] >= '0' && text[i] <= '9') kb = kb * 10 + text[i++] - '0';
    CHECK(kb == bytes / 1024);
    printf("SYSINFO size=%d uptime=%ld tasks=%u memory=%llu KiB unit=%u\n",
           size, s->uptime, (unsigned)s->procs, kb, s->unit);
    CHECK(syscall(sysinfo_nr, 0) == -1 && ERRNO == 14);
    CHECK(syscall(sysinfo_nr, p + 4096) == -1 && ERRNO == 14);
    CHECK(syscall(sysinfo_nr, p + 4097 - size) == -1 && ERRNO == 14);
    CHECK(!munmap(p, 8192));
    puts("LXE_SYSINFO_OK");
    return 0;
}

#ifdef __i386__
__attribute__((force_align_arg_pointer)) void _start(void) { exit(probe()); }
#else
int main(void) { return probe(); }
#endif
