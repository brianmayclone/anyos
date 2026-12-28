// The table of a program in WXE that no DLL belongs to. It only calls the
// kernel, and reads its thread number where the kernel wrote it.
#include "pieces.h"
#include "windows.h"

typedef uint32_t U32;
typedef uint64_t U64;

enum {
    TERMINATE_PROCESS = 1, CLOSE = 3, SYSTEM_TIME = 7, COUNTER = 8, ALLOCATE = 9, FREE = 10, PROTECT = 11,
    SYSTEM_INFO = 0x229, CREATE_SECTION = 0x26d, UNMAP_VIEW = 0x26f, DEBUG_TEXT = 0x2b2, MAP_VIEW_AT = 0x315,
    WAIT_WORD = 0x331, WAKE_WORD = 0x332,
};
enum { COMMIT = 0x1000, RESERVE = 0x2000, DECOMMIT = 0x4000, RELEASE = 0x8000 };
enum { NO_ACCESS = 1, READ_WRITE = 4, EXECUTE_READ = 0x20, EXECUTE_READ_WRITE = 0x40 };
enum { SECTION_RESERVE = 0x4000000, VIEW_WRITE = 2, VIEW_READ = 4, VIEW_EXECUTE = 0x20 };
enum { PAGE = 4096, PLACES = 16, MOST_CODE = 16 };
static const U64 SELF = ~0ull, PIECE = 1 << 20, GRANULARITY = 1 << 16, LEAST_CODE = 16 << 20;

static U64 call(U32 service, U64 a, U64 b, U64 c, U64 d, U64 e, U64 f) {
    register U64 x8 __asm__("x8") = service;
    register U64 x0 __asm__("x0") = a;
    register U64 x1 __asm__("x1") = b;
    register U64 x2 __asm__("x2") = c;
    register U64 x3 __asm__("x3") = d;
    register U64 x4 __asm__("x4") = e;
    register U64 x5 __asm__("x5") = f;
    __asm__ volatile("svc #0" : "+r"(x0), "+r"(x1), "+r"(x2), "+r"(x3), "+r"(x4), "+r"(x5) : "r"(x8) : "memory", "cc");
    return x0;
}

static void *take(void *at, U64 size, U32 kind, U32 access) {
    U64 base = (U64)at;
    return (U32)call(ALLOCATE, SELF, (U64)&base, 0, (U64)&size, kind, access) ? 0 : (void *)base;
}

static void give(void *at, U64 size, U32 kind) {
    U64 base = (U64)at;
    call(FREE, SELF, (U64)&base, (U64)&size, kind, 0, 0);
}

static void *map(size_t size) {
    return take(0, size, RESERVE | COMMIT, READ_WRITE);
}

static void unmap(void *memory, size_t size) {
    (void)size;
    give(memory, 0, RELEASE);
}

// Code gets its memory in pieces, when somebody first writes there.
static struct Code { U64 start, size; } codes[MOST_CODE];

static int is_code(U64 address) {
    for (int i = 0; i < MOST_CODE; i++) {
        U64 start = __atomic_load_n(&codes[i].start, __ATOMIC_ACQUIRE);
        if (start <= 1) continue;
        if (address - start < codes[i].size || address - start - X86_CODE_DISTANCE < codes[i].size) return 1;
    }
    return 0;
}

static int protect(void *memory, size_t size, enum x86_access access) {
    static const U32 kinds[] = {NO_ACCESS, READ_WRITE, EXECUTE_READ};
    // Its views never change, and its last page never exists.
    if (is_code((U64)memory)) return 0;
    U64 base = (U64)memory, length = size;
    U32 before;
    return (U32)call(PROTECT, SELF, (U64)&base, (U64)&length, kinds[access], (U64)&before, 0) ? -1 : 0;
}

static void clear(void *memory, size_t size) {
    give(memory, size, DECOMMIT);
    // The pages were there before. Without them the next access would fail
    // somewhere inside of the translator.
    if (!take(memory, size, COMMIT, READ_WRITE)) x86_windows()->fail();
}

static int remember(U64 start, U64 size) {
    for (int i = 0; i < MOST_CODE; i++) {
        U64 none = 0;
        if (!__atomic_compare_exchange_n(&codes[i].start, &none, 1, 0, __ATOMIC_ACQUIRE, __ATOMIC_RELAXED)) continue;
        codes[i].size = size;
        __atomic_store_n(&codes[i].start, start, __ATOMIC_RELEASE);
        return 1;
    }
    return 0;
}

int x86_windows_code(uint64_t address) {
    for (int i = 0; i < MOST_CODE; i++) {
        U64 start = __atomic_load_n(&codes[i].start, __ATOMIC_ACQUIRE);
        if (start <= 1) continue;
        U64 written = start + X86_CODE_DISTANCE;
        U64 end = written + codes[i].size - PAGE; // the last page never exists
        if (address < written || address >= end) continue;
        U64 from = address & -PIECE, to = from + PIECE;
        if (from < written) from = written;
        if (to > end) to = end;
        return take((void *)from, to - from, COMMIT, READ_WRITE) != 0;
    }
    return 0;
}

static void *map_code(size_t size) {
    if (!size || size > X86_CODE_DISTANCE) return 0;
    U64 whole = size < LEAST_CODE ? LEAST_CODE : size;
    U64 section = call(CREATE_SECTION, SELF, 0, EXECUTE_READ_WRITE | SECTION_RESERVE, 0, whole, 0);
    if (!section) return 0;
    U64 run = 0;
    // Another thread may take the place between the two steps.
    for (int i = 0; i < PLACES && !run; i++) {
        void *place = take(0, X86_CODE_DISTANCE + whole, RESERVE, NO_ACCESS);
        if (!place) break;
        give(place, 0, RELEASE);
        U64 at = ((U64)place + GRANULARITY - 1) & -GRANULARITY;
        run = call(MAP_VIEW_AT, section, VIEW_READ | VIEW_EXECUTE, 0, 0, whole, at);
        if (!run) continue;
        U64 write = call(MAP_VIEW_AT, section, VIEW_WRITE, 0, 0, whole, at + X86_CODE_DISTANCE);
        if (write && remember(run, size)) break;
        if (write) call(UNMAP_VIEW, write, 0, 0, 0, 0, 0);
        call(UNMAP_VIEW, run, 0, 0, 0, 0, 0);
        run = 0;
        if (write) break;
    }
    call(CLOSE, section, 0, 0, 0, 0, 0); // the views keep the memory
    return (void *)run;
}

static void unmap_code(void *code, size_t size) {
    (void)size;
    call(UNMAP_VIEW, (U64)code + X86_CODE_DISTANCE, 0, 0, 0, 0, 0);
    call(UNMAP_VIEW, (U64)code, 0, 0, 0, 0, 0);
    for (int i = 0; i < MOST_CODE; i++) {
        U64 start = (U64)code;
        __atomic_compare_exchange_n(&codes[i].start, &start, 0, 0, __ATOMIC_RELEASE, __ATOMIC_RELAXED);
    }
}

static void wait(uint32_t *word, uint32_t value, uint64_t nanoseconds) {
    const U32 forever = ~0u;
    U64 ms = nanoseconds / 1000000 + (nanoseconds % 1000000 != 0);
    if (nanoseconds == UINT64_MAX) ms = forever;
    else if (ms >= forever) ms = forever - 1;
    call(WAIT_WORD, (U64)word, value, ms, 0, 0, 0);
}

static void wake(uint32_t *word, int all) {
    call(WAKE_WORD, (U64)word, all ? ~0u : 1, 0, 0, 0, 0);
}

static uint64_t thread(void) {
    U64 number;
    __asm__("ldr %0, [x18, #0x48]" : "=r"(number)); // ClientId.UniqueThread
    return number;
}

static uint64_t now(int wall) {
    static const U64 UNIX = 116444736000000000; // from 1601 to 1970
    U64 ticks = 0; // of 100 ns
    call(wall ? SYSTEM_TIME : COUNTER, (U64)&ticks, 0, 0, 0, 0, 0);
    return (wall ? ticks - UNIX : ticks) * 100;
}

static void message(const char *text, size_t size) {
    char line[256];
    while (size) {
        size_t part = size < sizeof line - 1 ? size : sizeof line - 1;
        for (size_t i = 0; i < part; i++) line[i] = text[i];
        line[part] = 0;
        call(DEBUG_TEXT, (U64)line, 0, 0, 0, 0, 0);
        text += part, size -= part;
    }
}

static void fail(void) {
    for (;;) call(TERMINATE_PROCESS, SELF, 0xc0000409, 0, 0, 0, 0); // the status of a fail fast
}

static void *allocate(size_t size) {
    return pieces_take(x86_windows(), size);
}

static void release(void *memory) {
    pieces_give(x86_windows(), memory);
}

const x86_system *x86_windows(void) {
    static x86_system table = {
        .version = X86_SYSTEM_VERSION, .allocate = allocate, .release = release, .map = map, .unmap = unmap,
        .protect = protect, .clear = clear, .map_code = map_code, .unmap_code = unmap_code, .wait = wait,
        .wake = wake, .thread = thread, .time = now, .log = message, .fail = fail,
    };
    if (!table.processors) {
        U32 info[12] = {0}; // SYSTEM_INFO
        call(SYSTEM_INFO, (U64)info, 0, 0, 0, 0, 0);
        table.processors = info[8] ? info[8] : 1;
    }
    return &table;
}
