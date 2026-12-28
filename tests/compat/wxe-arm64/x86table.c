// SPDX-License-Identifier: MIT
// The table that the translator for x86-64 gets in Windows programs, and the
// translator itself with a few instructions made by hand.
#include "../../../libs/libx86run/loader/pieces.h"
#include "../../../libs/libx86run/loader/windows.h"
#include <x86run.h>

typedef struct { uint32_t code, flags; void *next, *address; uint32_t count, pad; uint64_t info[15]; } Record;
typedef struct { Record *record; void *context; } Pointers;
#define IMPORT __declspec(dllimport)
IMPORT uint32_t NtTerminateProcess(void *, uint32_t);
IMPORT void *RtlAddVectoredExceptionHandler(uint32_t, int (*)(Pointers *));

enum { PAGE = 4096, NO_CODE_MEMORY = 77 };
static const uint32_t ACCESS_VIOLATION = 0xc0000005;
static int calls;

static int on_fault(Pointers *p) {
    const Record *r = p->record;
    return r->code == ACCESS_VIOLATION && r->count == 2 && x86_windows_code(r->info[1]) ? -1 : 0;
}

static uint32_t memory(const x86_system *s) {
    char *pages = s->map(5 * PAGE);
    if (!pages || (uint64_t)pages % PAGE || pages[0] || pages[5 * PAGE - 1]) return 1;
    pages[PAGE] = 1;
    s->clear(pages + PAGE, PAGE);
    if (pages[PAGE]) return 2;
    if (s->protect(pages, PAGE, X86_NONE) || s->protect(pages, PAGE, X86_READ_WRITE)) return 3;
    pages[0] = 1;
    s->unmap(pages, 5 * PAGE);

    static char *some[600];
    static const uint32_t sizes[] = {0, 1, 16, 17, 500, 4000, 32752, 32753, 100000};
    for (uint32_t round = 0; round < 3; round++) {
        for (uint32_t i = 0; i < 600; i++) {
            uint32_t size = sizes[i % 9];
            some[i] = s->allocate(size);
            if (!some[i] || (uint64_t)some[i] % 16) return 4;
            for (uint32_t k = 0; k < size; k += 97) some[i][k] = (char)i;
        }
        for (uint32_t i = 0; i < 600; i++) {
            for (uint32_t k = 0; k < sizes[i % 9]; k += 97)
                if (some[i][k] != (char)i) return 5;
            s->release(some[i]);
        }
    }
    s->release(0);
    return s->allocate(~(size_t)0) ? 6 : 0;
}

static uint32_t others(const x86_system *s) {
    if (s->version != X86_SYSTEM_VERSION || !s->processors || s->processors > 64) return 10;
    if (!s->thread() || s->thread() != s->thread()) return 11;
    uint64_t before = s->time(0);
    uint32_t word = 5;
    s->wait(&word, 4, UINT64_MAX); // another value: does not sleep
    s->wait(&word, 5, 20000000);
    s->wake(&word, 0);
    s->wake(&word, 1);
    uint64_t slept = s->time(0) - before;
    if (slept < 10000000 || slept > 10000000000) return 12;
    // Between the years 2020 and 2200
    if (s->time(1) < 1577836800000000000 || s->time(1) > 7258118400000000000) return 13;
    s->log("x86 table\n", 10);
    return 0;
}

static uint32_t code(const x86_system *s) {
    const size_t size = 16 << 20;
    char *run = s->map_code(size);
    if (!run) return NO_CODE_MEMORY;
    volatile uint32_t *write = (uint32_t *)(run + X86_CODE_DISTANCE);
    uint32_t last = size / 4 - PAGE / 4 - 2;
    for (uint32_t i = 0; i <= last; i += last) {
        write[i] = 0x52800540;     // mov w0, #42
        write[i + 1] = 0xd65f03c0; // ret
        __asm__ volatile("dc cvau, %0\n dsb ish\n ic ivau, %1\n dsb ish\n isb" : : "r"(write + i), "r"(run + i * 4ull));
        if (((uint32_t(*)(void))(run + i * 4ull))() != 42) return 20;
    }
    s->unmap_code(run, size);
    return 0;
}

static int on_call(void *user, x86_thread *thread) {
    x86_state state;
    x86_get_state(thread, &state);
    calls++;
    return user != &calls || state.reg[X86_RAX] != 5050;
}

static int executable(void *user, uint64_t address, uint64_t *start, uint64_t *size, int *writable) {
    (void)user;
    *start = address & -(uint64_t)PAGE;
    *size = PAGE;
    *writable = 0;
    return 1;
}

static uint32_t translator(void) {
    static const uint8_t guest[] = {
        0x31, 0xc0,                   // xor eax, eax
        0xb9, 100, 0, 0, 0,           // mov ecx, 100
        0x01, 0xc8, 0xff, 0xc9,       // add eax, ecx; dec ecx
        0x75, 0xfa,                   // jnz back to add
        0x50, 0x5b,                   // push rax; pop rbx
        0x0f, 0x05,                   // syscall
        0xcc,                         // int3
    };
    static _Alignas(16) char stack[PAGE];
    if (x86_load(x86_windows())) return 30;
    x86_config config = {.wide = 1, .user = &calls, .on_call = on_call, .executable = executable};
    x86_process *process = x86_process_create(&config);
    if (!process) return 31;
    static x86_state state;
    state.rip = (uint64_t)guest;
    state.reg[X86_RSP] = (uint64_t)(stack + sizeof stack);
    state.eflags = 0x202, state.mxcsr = 0x1f80, state.x87_control = 0x37f;
    state.cs = 0x33, state.ss = state.ds = state.es = 0x2b;
    x86_thread *thread = x86_thread_create(process, &state, 0);
    if (!thread) return 32;
    x86_event event;
    x86_run(thread, &event);
    x86_get_state(thread, &state);
    if (event.reason != X86_TRAP || event.trap != 3 || calls != 1) return 33;
    if (state.reg[X86_RBX] != 5050 || state.reg[X86_RSP] != (uint64_t)(stack + sizeof stack)) return 34;
    x86_thread_destroy(thread);
    x86_process_destroy(process);
    return 0;
}

void start(void) {
    const x86_system *system = x86_windows();
    RtlAddVectoredExceptionHandler(1, on_fault);
    uint32_t result = memory(system);
    if (!result) result = others(system);
    if (!result) result = code(system);
    if (!result) result = translator();
    NtTerminateProcess((void *)-1, result);
}
