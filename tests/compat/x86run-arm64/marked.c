/* The table of a Linux program, for a host that owns X18 like Windows does.
 * The library of this host may change that register, so each function puts
 * the mark back. Whoever else changes it is found by mark_kept. */
#include "marked.h"

static const x86_system *real;
static int memory = -1; /* without a limit */

void mark_memory(int times) {
    memory = times;
}

static int left(void) {
    return memory < 0 || (memory && memory--);
}

void mark(void) {
    __asm__ volatile("mov x18, %0" : : "r"(MARK));
}

int mark_kept(void) {
    uint64_t now;
    __asm__ volatile("mov %0, x18" : "=r"(now));
    return now == MARK;
}

#define GIVES(type, name, parameters, ...) static type name parameters { type result = real->name(__VA_ARGS__); mark(); return result; }
#define DOES(name, parameters, ...) static void name parameters { real->name(__VA_ARGS__); mark(); }
static void *allocate(size_t size) {
    void *result = left() ? real->allocate(size) : NULL;
    mark();
    return result;
}
DOES(release, (void *p), p)
static void *map(size_t size) {
    void *result = left() ? real->map(size) : NULL;
    mark();
    return result;
}
DOES(unmap, (void *p, size_t size), p, size)
GIVES(int, protect, (void *p, size_t size, enum x86_access access), p, size, access)
DOES(clear, (void *p, size_t size), p, size)
static void *map_code(size_t size) {
    void *result = left() ? real->map_code(size) : NULL;
    mark();
    return result;
}
DOES(unmap_code, (void *p, size_t size), p, size)
DOES(wait, (uint32_t *word, uint32_t value, uint64_t time), word, value, time)
DOES(wake, (uint32_t *word, int all), word, all)
GIVES(uint64_t, thread, (void))
GIVES(uint64_t, time, (int wall), wall)
DOES(log, (const char *text, size_t size), text, size)

const x86_system *marked(const x86_system *system) {
    static x86_system table;
    real = system;
    table = *system; // the numbers and the function that never returns
    table.allocate = allocate, table.release = release, table.map = map, table.unmap = unmap;
    table.protect = protect, table.clear = clear, table.map_code = map_code, table.unmap_code = unmap_code;
    table.wait = wait, table.wake = wake, table.thread = thread, table.time = time, table.log = log;
    return &table;
}
