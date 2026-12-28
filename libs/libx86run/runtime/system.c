// Time and settings, and all that the translator must do without: files,
// processes and signals. So its caches on disk stay off.
#include "runtime.h"
#include <dirent.h>
#include <fcntl.h>
#include <stdlib.h>
#include <string.h>
#include <sys/file.h>
#include <sys/mman.h>
#include <sys/prctl.h>
#include <sys/stat.h>
#include <sys/utsname.h>
#include <time.h>
#include <unistd.h>

const x86_system *host;

// One for all threads. Whoever asks for it does so right after an error.
static int error_number;

int *__errno_location(void) {
    return &error_number;
}

ALIAS(int *, ___errno_location, __errno_location, void)

int refuse(int error) {
    error_number = error;
    return -1;
}

int clock_gettime(clockid_t clock, struct timespec *out) {
    uint64_t now = host->time(clock == CLOCK_REALTIME);
    out->tv_sec = now / 1000000000, out->tv_nsec = now % 1000000000;
    return 0;
}

int nanosleep(const struct timespec *time, struct timespec *left) {
    uint32_t never = 0;
    uint64_t now = host->time(0), end = now + time->tv_sec * 1000000000ull + time->tv_nsec;
    for (; now < end; now = host->time(0)) host->wait(&never, 0, end - now);
    if (left) *left = (struct timespec) {0};
    return 0;
}

void give_up(const char *why) {
    static const char name[] = "x86run: ", end[] = "\n";
    host->log(name, sizeof name - 1);
    host->log(why, strlen(why));
    host->log(end, 1);
    abort();
}

_Noreturn void abort(void) {
    host->fail();
    __builtin_trap();
}

// Nothing in here ends before the program does.
void *__dso_handle;

int __cxa_atexit(void (*end)(void *), void *object, void *library) {
    (void)end, (void)object, (void)library;
    return 0;
}

// Variables for each thread are only used by parts that are off here:
// allocators of FEX and exceptions of C++. One for all threads will do.
typedef struct {
    size_t size, align;
    void *place;
    const void *first;
} Variable;

void *__emutls_get_address(Variable *v) {
    static _Alignas(16) char room[256];
    static size_t used;
    if (!v->place) {
        if (v->align > 16 || used + v->size > sizeof room) abort();
        v->place = room + used;
        used += (v->size + 15) & -16ul;
        if (v->first) memcpy(v->place, v->first, v->size);
    }
    return v->place;
}

char *getenv(const char *name) {
    (void)name;
    return NULL;
}

pid_t getpid(void) {
    return 1;
}

pid_t gettid(void) {
    return (pid_t)host->thread();
}

long sysconf(int what) {
    if (what == _SC_PAGESIZE) return 4096;
    if (what == _SC_NPROCESSORS_CONF || what == _SC_NPROCESSORS_ONLN) return host->processors;
    return refuse(EINVAL);
}

int uname(struct utsname *out) {
    *out = (struct utsname) {.sysname = "x86run", .release = "6.0.0", .machine = "aarch64"};
    return 0;
}

#pragma clang diagnostic ignored "-Wunused-parameter"
#define WITHOUT(type, name, ...) type name(__VA_ARGS__) { return refuse(ENOSYS); }
WITHOUT(int, prctl, int what, ...)
WITHOUT(int, open, const char *path, int flags, ...)
WITHOUT(int, openat, int folder, const char *path, int flags, ...)
WITHOUT(int, access, const char *path, int how)
WITHOUT(int, stat, const char *restrict path, struct stat *restrict out)
WITHOUT(int, fstat, int file, struct stat *out)
WITHOUT(int, fstatat, int folder, const char *restrict path, struct stat *restrict out, int flags)
WITHOUT(int, mkdir, const char *path, mode_t mode)
WITHOUT(int, unlinkat, int folder, const char *path, int flags)
WITHOUT(int, ftruncate, int file, off_t size)
WITHOUT(int, flock, int file, int how)
WITHOUT(int, close, int file)
WITHOUT(int, memfd_create, const char *name, unsigned flags)
WITHOUT(int, getdents, int file, struct dirent *out, size_t size)
WITHOUT(ssize_t, read, int file, void *out, size_t size)
WITHOUT(ssize_t, pread, int file, void *out, size_t size, off_t at)
WITHOUT(ssize_t, pwrite, int file, const void *text, size_t size, off_t at)
WITHOUT(off_t, lseek, int file, off_t at, int from)
ALIAS(off_t, __lseek, lseek, int file, off_t at, int from)

void *mremap(void *old, size_t before, size_t after, int flags, ...) {
    return refuse(ENOSYS), MAP_FAILED;
}
