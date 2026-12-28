// The table of a Linux program: LXE, the host of MXE, and tests.
#define _GNU_SOURCE
#include <errno.h>
#include <limits.h>
#include <linux/futex.h>
#include <stdlib.h>
#include <sys/mman.h>
#include <sys/syscall.h>
#include <time.h>
#include <unistd.h>
#include <x86run_system.h>

static void *map(size_t size) {
    void *p = mmap(NULL, size, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS | MAP_NORESERVE, -1, 0);
    return p == MAP_FAILED ? NULL : p;
}

static void unmap(void *memory, size_t size) {
    munmap(memory, size);
}

static int protect(void *memory, size_t size, enum x86_access access) {
    static const int kinds[] = {PROT_NONE, PROT_READ | PROT_WRITE, PROT_READ | PROT_EXEC};
    return mprotect(memory, size, kinds[access]);
}

static void clear(void *memory, size_t size) {
    madvise(memory, size, MADV_DONTNEED);
}

static void *map_code(size_t size) {
    if (size > X86_CODE_DISTANCE) return NULL;
    const int memory = memfd_create("x86 code", MFD_CLOEXEC);
    if (memory < 0) return NULL;
    const size_t all = X86_CODE_DISTANCE + size;
    char *run = mmap(NULL, all, PROT_NONE, MAP_PRIVATE | MAP_ANONYMOUS | MAP_NORESERVE, -1, 0);
    const int place = run != MAP_FAILED;
    const int good = place && !ftruncate(memory, size) &&
                     mmap(run, size, PROT_READ | PROT_EXEC, MAP_SHARED | MAP_FIXED, memory, 0) != MAP_FAILED &&
                     mmap(run + X86_CODE_DISTANCE, size, PROT_READ | PROT_WRITE, MAP_SHARED | MAP_FIXED, memory, 0) != MAP_FAILED;
    close(memory);
    if (!good && place) munmap(run, all);
    if (!good) return NULL;
    if (size < X86_CODE_DISTANCE) munmap(run + size, X86_CODE_DISTANCE - size);
    return run;
}

static void unmap_code(void *code, size_t size) {
    munmap(code, size);
    munmap((char *)code + X86_CODE_DISTANCE, size);
}

static void wait(uint32_t *word, uint32_t value, uint64_t nanoseconds) {
    const int before = errno;
    const struct timespec limit = {nanoseconds / 1000000000, nanoseconds % 1000000000};
    syscall(SYS_futex, word, FUTEX_WAIT_PRIVATE, value, nanoseconds == UINT64_MAX ? NULL : &limit);
    errno = before;
}

static void wake(uint32_t *word, int all) {
    syscall(SYS_futex, word, FUTEX_WAKE_PRIVATE, all ? INT_MAX : 1);
}

static uint64_t thread(void) {
    static __thread uint64_t number;
    if (!number) number = syscall(SYS_gettid);
    return number;
}

static uint64_t now(int wall) {
    struct timespec t;
    clock_gettime(wall ? CLOCK_REALTIME : CLOCK_MONOTONIC, &t);
    return t.tv_sec * 1000000000ull + t.tv_nsec;
}

static void message(const char *text, size_t size) {
    while (size) {
        ssize_t n = write(2, text, size);
        if (n <= 0) return;
        text += n, size -= n;
    }
}

const x86_system *x86_linux(void) {
    static x86_system table = {
        .version = X86_SYSTEM_VERSION, .allocate = malloc, .release = free, .map = map, .unmap = unmap,
        .protect = protect, .clear = clear, .map_code = map_code, .unmap_code = unmap_code, .wait = wait, .wake = wake,
        .thread = thread, .time = now, .log = message, .fail = abort,
    };
    long n = sysconf(_SC_NPROCESSORS_ONLN);
    table.processors = n > 0 ? n : 1;
    return &table;
}
