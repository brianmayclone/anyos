/* What libx86run needs from the program that uses it. The translator itself
 * is one block of ARM64 code without system calls, so that it runs in Linux,
 * Windows and macOS programs alike. Each kind of host brings this table.
 *
 * All functions may be called by several threads at once. They must not
 * change X18 or enter x86run again. */
#ifndef X86RUN_SYSTEM_H
#define X86RUN_SYSTEM_H
#include <stddef.h>
#include <stdint.h>
#ifdef __cplusplus
extern "C" {
#endif

/* The code can be written this many bytes behind the place where it runs. */
#define X86_CODE_DISTANCE ((size_t)128 << 20)

enum x86_access { X86_NONE, X86_READ_WRITE, X86_EXECUTE /* and read */ };

typedef struct {
    uint32_t version; /* X86_SYSTEM_VERSION */
    uint32_t processors;
    /* Small pieces, 16 bytes aligned. NULL if there is no memory left. */
    void *(*allocate)(size_t size);
    void (*release)(void *memory);
    /* Whole pages of 4 KiB, zero and writable. They should only take memory
     * once they are used. unmap gets what map returned. */
    void *(*map)(size_t size);
    void (*unmap)(void *memory, size_t size);
    int (*protect)(void *memory, size_t size, enum x86_access access); /* 0 if done */
    void (*clear)(void *memory, size_t size); /* zero again, and gives the memory back */
    /* The same pages twice: to execute at the result, to write
     * X86_CODE_DISTANCE behind. No page is ever both. size is not larger. */
    void *(*map_code)(size_t size);
    void (*unmap_code)(void *code, size_t size);
    /* Sleeps while *word is value, at most so many nanoseconds, UINT64_MAX
     * without a limit. May return early. */
    void (*wait)(uint32_t *word, uint32_t value, uint64_t nanoseconds);
    void (*wake)(uint32_t *word, int all);
    uint64_t (*thread)(void);   /* a number for this thread, not 0 */
    uint64_t (*time)(int wall); /* nanoseconds since 1970, or of a clock that never goes back */
    void (*log)(const char *text, size_t size);
    void (*fail)(void); /* ends the program */
} x86_system;

enum { X86_SYSTEM_VERSION = 1 };

/* The table of a Linux program. */
const x86_system *x86_linux(void);

/* Once, before any other function. 0 if the translator is ready. */
int x86_load(const x86_system *system);

#ifdef __cplusplus
}
#endif
#endif
