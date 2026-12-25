// SPDX-License-Identifier: MIT
// Fibers for PE32 and PE32+: stacks that a program switches by itself. A switch keeps the
// registers that a function call has to preserve and the stack bounds of the
// thread, which exception handling and stack probes read.
#include "dispatcher.h"
DISPATCH_IMPORT void *malloc(size_t);
DISPATCH_IMPORT void free(void *);
DISPATCH_IMPORT void *__stdcall VirtualAlloc(void *, size_t, u32, u32);
DISPATCH_IMPORT int __stdcall VirtualFree(void *, size_t, u32);
DISPATCH_IMPORT void __stdcall ExitThread(u32);
typedef void(__stdcall *Start)(void *);
typedef void *Any;

typedef struct {
    void *data; // GetFiberData reads the first field
    uintptr_t sp, base, limit, bottom;
    Start start;
    void *memory;
#ifdef _M_IX86
    uintptr_t handlers; // the chain of exception handlers lies on the stack
#endif
} Fiber;

enum { HAS_FIBER = 4 };
#ifdef _M_IX86
#define TEB(type, offset) (*(type __seg_fs *)(offset))
enum { HANDLERS = 0, STACK_BASE = 4, STACK_LIMIT = 8, FIBER_DATA = 16, STACK_BOTTOM = 0xe0c, FIBER_FLAGS = 0xfca };
// Four registers, MXCSR and the x87 control word
enum { SAVED = 6, CONTROL = 0 };

// Save the call-preserved state of one stack and continue on another one.
__attribute__((naked)) static void __cdecl change(uintptr_t *from, uintptr_t to) {
    __asm__("movl 4(%esp), %eax\n movl 8(%esp), %edx\n"
            "pushl %ebp\n pushl %ebx\n pushl %edi\n pushl %esi\n"
            "subl $8, %esp\n stmxcsr (%esp)\n fnstcw 4(%esp)\n"
            "movl %esp, (%eax)\n movl %edx, %esp\n"
            "ldmxcsr (%esp)\n fldcw 4(%esp)\n addl $8, %esp\n"
            "popl %esi\n popl %edi\n popl %ebx\n popl %ebp\n retl\n");
}
#else
#define TEB(type, offset) (*(type __seg_gs *)(offset))
enum { STACK_BASE = 8, STACK_LIMIT = 16, FIBER_DATA = 32, STACK_BOTTOM = 0x1478, FIBER_FLAGS = 0x17ee };
// Eight registers, ten vectors, MXCSR and the x87 control word
enum { SAVED = 8 + 21, CONTROL = 20 };

// Save the call-preserved state of one stack and continue on another one.
__attribute__((naked)) static void change(uintptr_t *from, uintptr_t to) {
    __asm__("pushq %rbp\n pushq %rbx\n pushq %rdi\n pushq %rsi\n"
            "pushq %r12\n pushq %r13\n pushq %r14\n pushq %r15\n"
            "subq $168, %rsp\n"
            "movaps %xmm6, (%rsp)\n movaps %xmm7, 16(%rsp)\n movaps %xmm8, 32(%rsp)\n"
            "movaps %xmm9, 48(%rsp)\n movaps %xmm10, 64(%rsp)\n movaps %xmm11, 80(%rsp)\n"
            "movaps %xmm12, 96(%rsp)\n movaps %xmm13, 112(%rsp)\n movaps %xmm14, 128(%rsp)\n"
            "movaps %xmm15, 144(%rsp)\n stmxcsr 160(%rsp)\n fnstcw 164(%rsp)\n"
            "movq %rsp, (%rcx)\n movq %rdx, %rsp\n"
            "ldmxcsr 160(%rsp)\n fldcw 164(%rsp)\n"
            "movaps (%rsp), %xmm6\n movaps 16(%rsp), %xmm7\n movaps 32(%rsp), %xmm8\n"
            "movaps 48(%rsp), %xmm9\n movaps 64(%rsp), %xmm10\n movaps 80(%rsp), %xmm11\n"
            "movaps 96(%rsp), %xmm12\n movaps 112(%rsp), %xmm13\n movaps 128(%rsp), %xmm14\n"
            "movaps 144(%rsp), %xmm15\n addq $168, %rsp\n"
            "popq %r15\n popq %r14\n popq %r13\n popq %r12\n"
            "popq %rsi\n popq %rdi\n popq %rbx\n popq %rbp\n retq\n");
}
#endif

// Reached by a return, so the stack is not aligned like that of a call.
__attribute__((force_align_arg_pointer)) static void enter(void) {
    Fiber *f = TEB(Fiber *, FIBER_DATA);
    f->start(f->data);
    ExitThread(0); // the end of a fiber ends its thread
}

int WIN(IsThreadAFiber, 0) IsThreadAFiber(void) { return (TEB(u16, FIBER_FLAGS) & HAS_FIBER) != 0; }
Any WIN(CreateFiberEx, 20) CreateFiberEx(size_t commit, size_t reserve, u32 flags, Start start, void *data) {
    (void)flags; // floating point state always changes with the fiber
    size_t size = reserve > commit ? reserve : commit;
    if (!size) size = 1 << 20;
    if (!start || size > (size_t)1 << (sizeof size == 8 ? 32 : 30)) {
        SetLastError(87);
        return NULL;
    }
    size = (size + 0xffff) & ~(size_t)0xffff;
    Fiber *f = malloc(sizeof *f);
    char *stack = f ? VirtualAlloc(NULL, size, 0x3000, 4) : NULL;
    if (!stack) {
        free(f);
        SetLastError(8);
        return NULL;
    }
    // The first switch pops this frame and returns to enter().
    uintptr_t *top = (uintptr_t *)(stack + size) - 8;
    *--top = (uintptr_t)enter;
    top -= SAVED;
    static const u32 control[] = {0x1f80, 0x027f}; // default MXCSR and x87 control word
    __builtin_memcpy(top + CONTROL, control, sizeof control);
    *f = (Fiber){data, (uintptr_t)top, (uintptr_t)(stack + size), (uintptr_t)stack, (uintptr_t)stack, start, stack
#ifdef _M_IX86
                 , ~(uintptr_t)0 // no handler
#endif
    };
    return f;
}
Any WIN(CreateFiber, 12) CreateFiber(size_t size, Start start, void *data) {
    return CreateFiberEx(size, 0, 0, start, data);
}
Any WIN(ConvertThreadToFiberEx, 8) ConvertThreadToFiberEx(void *data, u32 flags) {
    (void)flags;
    if (IsThreadAFiber()) {
        SetLastError(1280); // ERROR_ALREADY_FIBER
        return NULL;
    }
    Fiber *f = malloc(sizeof *f);
    if (!f) {
        SetLastError(8);
        return NULL;
    }
    *f = (Fiber){.data = data};
    TEB(Fiber *, FIBER_DATA) = f;
    TEB(u16, FIBER_FLAGS) |= HAS_FIBER;
    return f;
}
Any WIN(ConvertThreadToFiber, 4) ConvertThreadToFiber(void *data) { return ConvertThreadToFiberEx(data, 0); }
int WIN(ConvertFiberToThread, 0) ConvertFiberToThread(void) {
    if (!IsThreadAFiber()) {
        SetLastError(1281); // ERROR_ALREADY_THREAD
        return 0;
    }
    Fiber *f = TEB(Fiber *, FIBER_DATA);
    TEB(Fiber *, FIBER_DATA) = NULL;
    TEB(u16, FIBER_FLAGS) &= ~HAS_FIBER;
    if (!f->memory) free(f); // the stack of a created fiber is still in use
    return 1;
}
void WIN(SwitchToFiber, 4) SwitchToFiber(void *target) {
    Fiber *from = TEB(Fiber *, FIBER_DATA), *to = target;
    if (from == to) return;
    from->base = TEB(uintptr_t, STACK_BASE);
    from->limit = TEB(uintptr_t, STACK_LIMIT);
    from->bottom = TEB(uintptr_t, STACK_BOTTOM);
    TEB(uintptr_t, STACK_BASE) = to->base;
    TEB(uintptr_t, STACK_LIMIT) = to->limit;
    TEB(uintptr_t, STACK_BOTTOM) = to->bottom;
    TEB(Fiber *, FIBER_DATA) = to;
#ifdef _M_IX86
    from->handlers = TEB(uintptr_t, HANDLERS);
    TEB(uintptr_t, HANDLERS) = to->handlers;
#endif
    change(&from->sp, to->sp);
}
void WIN(DeleteFiber, 4) DeleteFiber(void *fiber) {
    Fiber *f = fiber;
    if (!f) return;
    if (f == TEB(Fiber *, FIBER_DATA)) ExitThread(1);
    if (f->memory) VirtualFree(f->memory, 0, 0x8000);
    free(f);
}
