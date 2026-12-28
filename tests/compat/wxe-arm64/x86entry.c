// SPDX-License-Identifier: MIT
// Exceptions of a program in the translator arrive at an entry that it set,
// on a stack of their own. The last one happens while another is handled, so
// the process has to end with its code, STATUS_ASSERTION_FAILURE. translator.py
// starts this program in place of the translator. Started like any other
// program it may not set such an entry and ends with 42.
typedef unsigned int U32;
typedef unsigned long long U64;
typedef struct { U32 code, flags; void *next, *address; U32 count, pad; U64 info[15]; } Record;
typedef struct { U32 flags, cpsr; U64 x[31], sp, pc; } Context;

enum { TERMINATE = 1, CONTINUE = 0x13, FAULT_ENTRY = 0x2001, ROUNDS = 1000 };
static const U32 INVALID = 0xc000000d, ALREADY = 0xc0000718, DENIED = 0xc0000022, ACCESS_VIOLATION = 0xc0000005;

static _Alignas(16) char stack[0x8000];
static volatile struct { U64 top, used; } thread;
static volatile U32 seen, wrong, nested;
static volatile U64 last;

static U32 call(U32 service, U64 a, U64 b) {
    register U64 x8 __asm__("x8") = service;
    register U64 x0 __asm__("x0") = a;
    register U64 x1 __asm__("x1") = b;
    __asm__ volatile("svc #0" : "+r"(x0) : "r"(x1), "r"(x8) : "memory");
    return (U32)x0;
}

static void end(U32 code) {
    for (;;) call(TERMINATE, ~0ull, code);
}

// Not a function that returns: the kernel jumps here.
static void entry(const Record *record, Context *context) {
    char *here = __builtin_frame_address(0);
    if (here < stack || here >= stack + sizeof stack || !thread.used) wrong = 20;
    if (record->code != ACCESS_VIOLATION || record->count != 2 || record->info[0] != 1) wrong = 21;
    if ((U64)record->address != context->pc || (context->sp >= (U64)stack && context->sp < (U64)stack + sizeof stack)) wrong = 22;
    last = record->info[1];
    seen++;
    if (nested) __asm__ volatile("brk #0xf001");
    context->pc += 4;
    thread.used = 0;
    call(CONTINUE, (U64)context, 0);
    end(23);
}

static void store(U64 address) {
    __asm__ volatile("str wzr, [%0]" : : "r"(address) : "memory");
}

void mainCRTStartup(void) {
    if (call(FAULT_ENTRY, 0, 0) != INVALID || call(FAULT_ENTRY, (U64)entry + 1, 0) != INVALID) end(10);
    if (call(FAULT_ENTRY, 0xffff000040080000, 0) != INVALID) end(11);
    U32 answer = call(FAULT_ENTRY, (U64)entry, 0);
    if (answer) end(answer == DENIED ? 42 : 12);
    if (call(FAULT_ENTRY, (U64)entry, 0) != ALREADY) end(13);
    thread.top = (U64)(stack + sizeof stack);
    __asm__ volatile("msr tpidr_el0, %0" : : "r"(&thread));
    for (U32 i = 0; i < ROUNDS; i++) {
        store(0x10 + i * 4);
        if (wrong) end(wrong);
        if (seen != i + 1 || last != 0x10 + i * 4 || thread.used) end(14);
    }
    nested = 1;
    store(0x20);
    end(15);
}
