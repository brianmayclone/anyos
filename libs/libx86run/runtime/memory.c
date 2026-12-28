// Memory: pieces from the host, with their size in front, and whole pages.
// The translator does not look whether there was some, so it ends here if not.
#include "runtime.h"
#include <malloc.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>

typedef struct {
    void *start; // as the host gave it
    size_t size;
} Head;
_Static_assert(sizeof(Head) == 16, "pieces stay aligned");

static Head *head(void *p) {
    return (Head *)p - 1;
}

void *memalign(size_t align, size_t size) {
    if (align < 16) align = 16;
    size_t all;
    if (align & (align - 1) || __builtin_add_overflow(size, align + sizeof(Head), &all)) give_up("a piece of memory of an impossible size");
    char *start = host->allocate(all);
    if (!start) give_up("no memory left");
    char *p = (char *)(((uintptr_t)start + sizeof(Head) + align - 1) & -align);
    *head(p) = (Head) {start, size};
    return p;
}

void *aligned_alloc(size_t align, size_t size) {
    return memalign(align, size);
}

int posix_memalign(void **out, size_t align, size_t size) {
    void *p = memalign(align, size);
    *out = p;
    return 0;
}

void *valloc(size_t size) {
    return memalign(4096, size);
}

void *malloc(size_t size) {
    return memalign(16, size);
}

void *calloc(size_t count, size_t size) {
    size_t all;
    if (__builtin_mul_overflow(count, size, &all)) give_up("a piece of memory of an impossible size");
    return memset(malloc(all), 0, all);
}

void free(void *p) {
    if (p) host->release(head(p)->start);
}

void *realloc(void *old, size_t size) {
    void *p = malloc(size);
    if (!old) return p;
    size_t before = head(old)->size;
    memcpy(p, old, before < size ? before : size);
    free(old);
    return p;
}

ALIAS(void *, __libc_malloc, malloc, size_t size)
ALIAS(void *, __libc_calloc, calloc, size_t count, size_t size)
ALIAS(void *, __libc_realloc, realloc, void *old, size_t size)
ALIAS(void, __libc_free, free, void *p)

size_t malloc_usable_size(void *p) {
    return p ? head(p)->size : 0;
}

// Only fresh pages at any place. The translator maps no files.
void *mmap(void *place, size_t size, int access, int flags, int file, off_t offset) {
    (void)place, (void)offset;
    if (!(flags & MAP_ANONYMOUS) || flags & (MAP_FIXED | MAP_FIXED_NOREPLACE) || file != -1 || access & PROT_EXEC)
        return refuse(ENOSYS), MAP_FAILED;
    size = (size + 4095) & -4096ul;
    void *p = host->map(size);
    if (!p) give_up("no memory left");
    if (access == PROT_NONE && host->protect(p, size, X86_NONE)) give_up("no memory left");
    return p;
}

int munmap(void *p, size_t size) {
    host->unmap(p, (size + 4095) & -4096ul);
    return 0;
}

int mprotect(void *p, size_t size, int access) {
    if ((access & (PROT_WRITE | PROT_EXEC)) == (PROT_WRITE | PROT_EXEC)) return refuse(EACCES);
    if (access == PROT_READ) return refuse(ENOSYS);
    enum x86_access kind = access & PROT_EXEC ? X86_EXECUTE : access & PROT_WRITE ? X86_READ_WRITE : X86_NONE;
    return host->protect(p, size, kind) ? refuse(ENOMEM) : 0;
}

ALIAS(void *, __mmap, mmap, void *place, size_t size, int access, int flags, int file, off_t offset)
ALIAS(int, __munmap, munmap, void *p, size_t size)

int madvise(void *p, size_t size, int advice) {
    if (advice == MADV_DONTNEED) host->clear(p, size);
    return 0; // the rest are only hints
}
