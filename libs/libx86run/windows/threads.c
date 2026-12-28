#include "threads.h"
#include "../loader/windows.h"
#include <x86run.h>

// From below: a guard page, the stack, another guard page, and the stack for
// exceptions, with Own at its end.
enum { STACK = 128 * PAGE, WHOLE = PAGE + STACK + PAGE + RECOVERY, RELEASE = 0x8000 };

uint64_t *thread_stack(uint64_t function) {
    const x86_system *system = x86_windows();
    char *block = system->map(WHOLE);
    if (!block) return 0;
    if (system->protect(block, PAGE, X86_NONE) || system->protect(block + PAGE + STACK, PAGE, X86_NONE)) {
        system->unmap(block, WHOLE);
        return 0;
    }
    Own *own = (Own *)((uint64_t)(block + WHOLE - sizeof(Own)) & -16ull);
    *own = (Own) {.top = (uint64_t)own, .block = block, .function = function};
    uint64_t *stack = (uint64_t *)(block + PAGE + STACK) - 2;
    // What the kernel puts into X0, and the first instruction
    stack[0] = (uint64_t)own, stack[1] = (uint64_t)thread_begin;
    return stack;
}

void thread_none(uint64_t *stack) {
    x86_windows()->unmap(((Own *)stack[0])->block, WHOLE);
}

int thread_ends(const uint64_t *given) {
    static const uint64_t CURRENT = ~1ull;
    if ((uint32_t)given[RAX] != TERMINATE_THREAD || (given[R10] && given[R10] != CURRENT)) return 0;
    Own *own = own_get();
    own->ending = 1, own->status = (uint32_t)given[RDX];
    return 1;
}

_Noreturn void thread_end(void) {
    Own *own = own_get();
    x86_thread_destroy(own->thread);
    uint64_t status = own->status;
    if (own->block) {
        // The stack goes first, and nothing may need it afterwards. The two
        // values lie on the stack of the program, which the kernel frees.
        uint64_t *place = (uint64_t *)((teb(TEB_STACK_TOP) & -16ull) - 32);
        place[0] = (uint64_t)own->block, place[1] = 0;
        register uint64_t x0 __asm__("x0") = ~0ull;
        register uint64_t *x1 __asm__("x1") = place;
        register uint64_t *x2 __asm__("x2") = place + 1;
        register uint64_t x3 __asm__("x3") = RELEASE;
        register uint64_t x8 __asm__("x8") = FREE;
        register uint64_t x19 __asm__("x19") = status;
        __asm__ volatile("svc #0; mov x0, #0; mov x1, x19; mov x8, %5; svc #0; brk #1"
            : : "r"(x0), "r"(x1), "r"(x2), "r"(x3), "r"(x8), "i"(TERMINATE_THREAD), "r"(x19) : "memory");
        __builtin_unreachable();
    }
    kernel(TERMINATE_THREAD, 0, status, 0, 0, 0, 0);
    end("wxe translator: the thread did not end", 0xc0000005);
}
