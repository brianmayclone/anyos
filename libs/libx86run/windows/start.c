// The ARM64 program that runs an x64 program of Windows. The kernel maps it
// next to that program and starts it instead. It uses no DLL, since all of them
// belong to the x64 program. See docs/arm64/translated-loader.md.
#include "../loader/windows.h"
#include "kernel.h"
#include "threads.h"
#include <x86run.h>

// What the kernel wrote for the start, in this order.
typedef struct {
    uint64_t base, function, kind;
} Start;
enum { PROGRAM = 0, TLS_CALLBACK = 1, DLL_MAIN = 2 };

enum { ATTACH = 1 };

static x86_process *process;

static void say(const char *text) {
    size_t size = 0;
    while (text[size]) size++;
    x86_windows()->log(text, size);
}

_Noreturn void end(const char *why, uint32_t status) {
    if (why) say(why);
    for (;;) kernel(TERMINATE_PROCESS, ~0ull, status, 0, 0, 0, 0);
}

// Calls return to this x64 instruction, SYSCALL. No program contains it.
static _Alignas(16) const uint8_t returned[16] = {0x0f, 0x05};

static int region(uint64_t address, Region *r) {
    return kernel(QUERY_MEMORY, address, (uint64_t)r, sizeof *r, 0, 0, 0) == sizeof *r && r->state == COMMITTED;
}

static int executable(void *user, uint64_t address, uint64_t *start, uint64_t *size, int *writable) {
    (void)user;
    if (address - (uint64_t)returned < sizeof returned) {
        *start = (uint64_t)returned, *size = sizeof returned, *writable = 0;
        return 1;
    }
    Region r;
    if (!region(address, &r) || !(r.protection & ANY_EXECUTE)) return 0;
    *start = r.base, *size = r.size, *writable = !!(r.protection & WRITE_EXECUTE);
    return 1;
}

// Code that is gone or changed must not run from its translation.
static void forget(const uint64_t *given) {
    uint32_t service = (uint32_t)given[RAX];
    if (service == UNMAP_VIEW) { // the size is not known any more
        x86_invalidate(process, given[R10], X86_CODE_DISTANCE);
    } else if (service == FREE || service == PROTECT) {
        x86_invalidate(process, *(uint64_t *)given[RDX], *(uint64_t *)given[R8]);
    }
}

static int on_call(void *user, x86_thread *thread) {
    (void)user;
    x86_state s;
    x86_get_state(thread, &s);
    if (s.rip == (uint64_t)returned + 2) return 1; // behind the instruction
    uint64_t given[GIVEN] = {s.reg[X86_RAX], s.reg[10], s.reg[X86_RDX], s.reg[8], s.reg[9], s.reg[X86_RSP], s.rip};
    if (thread_ends(given)) return 1;
    uint64_t *stack = (uint32_t)given[RAX] == CREATE_THREAD ? thread_stack(given[R10]) : 0;
    uint64_t answer = kernel(CALL_OF_PROGRAM, (uint64_t)given, (uint64_t)stack, 0, 0, 0, 0);
    if (stack && !answer) thread_none(stack);
    if (!(answer >> 31 & 1)) forget(given);
    s.reg[X86_RAX] = answer;
    s.rip = given[RIP]; // elsewhere after a library call of ntdll
    s.reg[X86_RCX] = s.rip;
    s.reg[11] = s.eflags;
    x86_set_state(thread, &s);
    return 0;
}

// The kernel jumps here with an exception of this thread, on its own stack.
static _Noreturn void on_exception(const Exception *e, Registers *r) {
    Own *own = own_get();
    uint32_t code = e->code;
    int access = code == ACCESS_VIOLATION && e->count >= 2;
    uint64_t address = e->count >= 2 ? e->info[1] : 0;
    if (!access || !x86_windows_code(address)) {
        if (!access && code != MISALIGNED && code != BREAKPOINT) end("wxe translator: unknown exception", code);
        if (!own->thread) end("wxe translator: failed at its start", code);
        Region at;
        int there = region(address, &at) && !(at.protection & (NO_ACCESS | GUARD));
        uint32_t error = 4 | (there ? 1 : 0) | (access && e->info[0] == 1 ? 2 : 0);

        x86_host h = {.sp = r->sp, .pc = r->pc, .pstate = r->cpsr};
        for (int i = 0; i < 31; i++) h.x[i] = r->x[i];
        for (int i = 0; i < 32; i++) h.v[i] = r->v[i];
        enum x86_fault_kind kind = access ? X86_FAULT_ACCESS : code == MISALIGNED ? X86_FAULT_ALIGNMENT : X86_FAULT_BREAK;
        enum x86_fault_result result = x86_fault(own->thread, &h, kind, address, error);
        if (result == X86_FOREIGN) end("wxe translator: failed outside of the program", code);
        if (result == X86_BROKEN) end("wxe translator: broken", code);
        for (int i = 0; i < 31; i++) r->x[i] = h.x[i];
        for (int i = 0; i < 32; i++) r->v[i] = h.v[i];
        r->sp = h.sp, r->pc = h.pc, r->cpsr = (uint32_t)h.pstate;
    }
    __atomic_store_n(&own->used, 0, __ATOMIC_RELEASE);
    kernel(CONTINUE, (uint64_t)r, 0, 0, 0, 0, 0);
    end("wxe translator: cannot continue", code);
}

// An exception that no handler of the program took.
static _Noreturn void unhandled(uint32_t code, uint64_t rip) {
    static const char digits[] = "0123456789abcdef", before[] = "wxe translator: exception ", between[] = " of the x64 program at ";
    char text[sizeof before + sizeof between + 26], *to = text;
    for (const char *from = before; *from;) *to++ = *from++;
    for (int i = 28; i >= 0; i -= 4) *to++ = digits[code >> i & 15];
    for (const char *from = between; *from;) *to++ = *from++;
    for (int i = 60; i >= 0; i -= 4) *to++ = digits[rip >> i & 15];
    *to++ = '\n';
    *to = 0;
    end(text, code);
}

// The handlers of the program run next, on its stack.
static void deliver(x86_state *s, const x86_event *e) {
    uint64_t given[] = {s->rip, s->eflags, s->reg[X86_RSP], e->trap, e->error, e->address};
    // An address with other upper bits than bit 47 is a protection fault on
    // x86-64, which does not tell the address.
    enum { PROTECTION = 13, PAGE_FAULT = 14 };
    if (e->trap == PAGE_FAULT && (uint64_t)((int64_t)(e->address << 16) >> 16) != e->address) given[3] = PROTECTION, given[4] = given[5] = 0;
    uint32_t code = (uint32_t)kernel(FAULT_OF_PROGRAM, (uint64_t)given, 0, 0, 0, 0, 0);
    if (code) unhandled(code, s->rip);
    s->rip = given[0], s->eflags = (uint32_t)given[1], s->reg[X86_RSP] = given[2];
}

static x86_state beginning(uint64_t function) {
    return (x86_state) {
        .rip = function, .gs_base = teb(TEB_SELF), .eflags = 0x202, .mxcsr = 0x1f80, .x87_control = 0x27f,
        .cs = 0x33, .ds = 0x2b, .es = 0x2b, .fs = 0x53, .gs = 0x2b, .ss = 0x2b,
    };
}

// Goes on until a function of the program returns, or its thread ends.
static uint64_t go(x86_thread *thread, x86_state *s) {
    for (;;) {
        x86_event e;
        x86_set_state(thread, s);
        x86_run(thread, &e);
        if (own_get()->ending) thread_end();
        x86_get_state(thread, s);
        if (e.reason == X86_CALL) return s->reg[X86_RAX];
        deliver(s, &e);
    }
}

static x86_thread *thread_new(x86_state s) {
    x86_thread *thread = x86_thread_create(process, &s, 0);
    if (!thread) end("wxe translator: no thread", 0xc0000017);
    return thread;
}

// A new thread of the program. Its first code there calls DllMain and ends it.
_Noreturn void thread_begin(Own *own) {
    own_set(own);
    x86_state s = beginning(own->function);
    s.reg[X86_RSP] = teb(TEB_STACK_TOP) - 32; // the kernel left four values there
    own->thread = thread_new(s);
    go(own->thread, &s);
    end("wxe translator: a thread returned", 0xc0000005);
}

// Runs one function of the program to its end, on the stack of the program.
static uint64_t run(x86_thread *thread, uint64_t function, uint64_t rcx, uint64_t rdx, uint64_t r8) {
    x86_state s = beginning(function);
    s.reg[X86_RCX] = rcx, s.reg[X86_RDX] = rdx, s.reg[8] = r8;
    // Where a call puts its return, below the 32 bytes that belong to the callee
    uint64_t stack = (teb(TEB_STACK_TOP) & -16ull) - 40;
    *(uint64_t *)stack = (uint64_t)returned;
    s.reg[X86_RSP] = stack;
    return go(thread, &s);
}

_Noreturn void x64Start(const Start *list) {
    static const uint32_t NO_MEMORY = 0xc0000017, INIT_FAILED = 0xc0000142;
    const x86_system *system = x86_windows();
    static Own own;
    char *recovery = system->map(PAGE + RECOVERY);
    if (!recovery || system->protect(recovery, PAGE, X86_NONE)) end("wxe translator: no memory", NO_MEMORY);
    own.top = (uint64_t)recovery + PAGE + RECOVERY;
    own_set(&own);
    if (kernel(FAULT_ENTRY, (uint64_t)on_exception, 0, 0, 0, 0, 0)) end("wxe translator: entry refused", INIT_FAILED);

    static const x86_config config = {.wide = 1, .on_call = on_call, .executable = executable};
    if (x86_load(system) || !(process = x86_process_create(&config))) end("wxe translator: does not start", NO_MEMORY);
    own.thread = thread_new(beginning(0));

    for (; list->kind != PROGRAM; list++) {
        uint32_t good = (uint32_t)run(own.thread, list->function, list->base, ATTACH, 0);
        if (list->kind == DLL_MAIN && !good) end("wxe: a DLL refused to start", INIT_FAILED);
    }
    end(0, (uint32_t)run(own.thread, list->function, teb(TEB_PEB), 0, 0));
}
