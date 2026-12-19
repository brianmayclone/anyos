// SPDX-License-Identifier: MIT
// Freestanding FFmpeg runtime. File reads go through the client callback.
#include <stddef.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
#include <errno.h>
#include <sys/time.h>

typedef struct { void *base; size_t length; } Block;

int video_posix_memalign(void **out, size_t alignment, size_t size) {
    if (!alignment || (alignment & (alignment - 1)) || alignment > 4096) return 22;
    if (size > SIZE_MAX - alignment - sizeof(Block)) return 12;
    void *base = malloc(size + alignment + sizeof(Block));
    if (!base) return 12;
    uintptr_t aligned = ((uintptr_t)base + sizeof(Block) + alignment - 1) & ~(alignment - 1);
    Block *b = (Block *)aligned - 1;
    b->base = base;
    b->length = size;
    *out = (void *)aligned;
    return 0;
}
void *video_malloc(size_t size) {
    void *p = NULL;
    video_posix_memalign(&p, 64, size);
    return p;
}
void video_free(void *p) {
    if (p) free(((Block *)p - 1)->base);
}
void *video_realloc(void *old, size_t size) {
    if (!size) { video_free(old); return NULL; }
    void *p = video_malloc(size);
    if (!p || !old) return p;
    size_t before = ((Block *)old - 1)->length;
    memcpy(p, old, size < before ? size : before);
    video_free(old);
    return p;
}

int *__errno_location(void) { return &errno; }
int __xpg_strerror_r(int err, char *out, size_t len) {
    if (!len) return 34;
    const char *why = strerror(err);
    if (!why) why = "error";
    size_t n = strlen(why);
    if (n >= len) n = len - 1;
    memcpy(out, why, n);
    out[n] = 0;
    return 0;
}
long long llrint(double value) { long long i; __asm__("cvtsd2si %1,%0" : "=r"(i) : "x"(value)); return i; }
int clock_gettime(int id, long *out) {
    (void)id;
    struct timeval t;
    int result = gettimeofday(&t, NULL);
    if (result == 0) {out[0] = t.tv_sec; out[1] = t.tv_usec * 1000;}
    return result;
}
// File protocols are disabled. Refuse optional file/log handles and
// executable memory used by legacy MMXEXT scaling code.
int open64(const char *name, int flags, ...) { errno = 38; return -1; }
int fcntl64(int fd, int cmd, ...) { errno = 38; return -1; }
void *mmap64(void *p, size_t len, int prot, int flags, int fd, long off) {
    errno = 38; return (void *)-1;
}

// FFmpeg's fixed-point transforms need round-to-current-mode, 64-bit output.
long long llrintf(float value) {
    long long rounded;
    __asm__("cvtss2siq %1,%0" : "=r"(rounded) : "x"(value));
    return rounded;
}
