// SPDX-License-Identifier: MIT
// An actual PE with compiler-emitted AMD64 exception tables.
#include <stddef.h>
#include <stdint.h>
typedef uint32_t U32;
typedef uint64_t U64;
typedef struct __declspec(align(16)) {
    U64 home[6];
    U32 flags, mxcsr;
    uint8_t reserved[64];
    U64 reg[16], rip;
    uint8_t tail[976];
} Context;
typedef struct {
    U32 code, flags;
    void *nested, *address;
    U32 count, pad;
    U64 args[15];
} Record;
typedef struct {
    Record *record;
    Context *context;
} Pointers;
typedef int (*Filter)(Pointers *);
#define IMPORT __declspec(dllimport)
IMPORT const char *GetCommandLineA(void);
IMPORT void RaiseException(U32, U32, U32, const U64 *);
IMPORT void *AddVectoredExceptionHandler(U32, Filter);
IMPORT U32 RemoveVectoredExceptionHandler(void *);
IMPORT Filter SetUnhandledExceptionFilter(Filter);
IMPORT uint16_t RtlCaptureStackBackTrace(U32, U32, void **, U32 *);
IMPORT void RtlCaptureContext(Context *);
IMPORT void *RtlPcToFileHeader(void *, void **);
IMPORT void *RtlLookupFunctionEntry(U64, U64 *, void *);
IMPORT void *RtlVirtualUnwind(U32, U64, U64, void *, Context *, void **, U64 *, void *);
IMPORT __declspec(noreturn) void RtlUnwindEx(U64, U64, Record *, U64, Context *, void *);
IMPORT Record **__current_exception(void);
IMPORT Context **__current_exception_context(void);
IMPORT int *__processing_throw(void);
unsigned long _exception_code(void);
void *_exception_info(void);
static volatile int sequence;
static void *first_handler;
static int before(Pointers *info) {
    if (info->record->code == 0xe0012344 && info->context->rip &&
        RemoveVectoredExceptionHandler(first_handler))
        sequence = sequence * 10 + 1;
    return 0;
}
static int resume_vector(Pointers *info) {
    if (info->record->code != 0xe0012344)
        return 0;
    sequence = sequence * 10 + 2;
    return -1;
}

static volatile int seen;
static const U64 arguments[] = {42, 0x1234567887654321ull};

IMPORT __declspec(noreturn) void ExitProcess(U32);

static int inspect_cpp(Pointers *info) {
    Record *r = info->record;
    void *base = NULL;
    if (r != *__current_exception() || info->context != *__current_exception_context() ||
        r->code != 0xe06d7363 || r->flags != 1 || r->count != 4 ||
        r->args[0] != 0x19930520 || !r->args[1] || *(int *)r->args[1] != 42 ||
        !RtlPcToFileHeader((void *)r->args[2], &base) || r->args[3] != (U64)base)
        ExitProcess(86);
    return 0;
}

static int inspect(Pointers *info) {
    Record *r = info->record;
    Context *c = info->context;
    if (r != *__current_exception() || c != *__current_exception_context() ||
        r->address != (void *)c->rip || !c->reg[4] || r->count != 2 ||
        r->args[0] != arguments[0] || r->args[1] != arguments[1])
        return 0;
    ++seen;
    return -1;
}

// Hand-encode the two forms of AMD64 v2 epilog metadata so the test
// also runs with host assemblers that only generate version 1 records.
#define V2_FRAME(name, codes) \
    extern void name(void); \
    __asm__(".text\n.globl " #name "\n" #name ":\n" \
            "subq $40, %rsp\nnop\naddq $40, %rsp\nretq\n" #name "_end:\n" \
            ".section .xdata,\"dr\"\n.p2align 2\n" #name "_info:\n" \
            ".byte 2,4,3,0," codes ",4,0x42,0,0\n" \
            ".section .pdata,\"dr\"\n.p2align 2\n.rva " #name "," #name "_end," #name "_info\n.text\n")
V2_FRAME(v2_final, "5,0x16,0,6");
V2_FRAME(v2_offset, "5,6,5,6");
V2_FRAME(v2_bad, "5,6,11,6");
#undef V2_FRAME

static int walk_v2(U64 pc, int valid) {
    Context ctx;
    RtlCaptureContext(&ctx);
    U64 stack[6] = {0, 0, 0, 0, 0, 12345};
    U64 base = 0, frame = 0;
    void *entry = RtlLookupFunctionEntry(pc, &base, NULL);
    if (!entry || !base)
        return 0;
    ctx.rip = pc;
    ctx.reg[4] = (U64)stack;
    RtlVirtualUnwind(0, base, pc, entry, &ctx, NULL, &frame, NULL);
    if (!valid)
        return !frame && ctx.reg[4] == (U64)stack && ctx.rip == pc;
    return frame == (U64)stack && ctx.reg[4] == (U64)(stack + 6) && ctx.rip == stack[5];
}

IMPORT void *GetModuleHandleA(const char *);
IMPORT void *GetProcAddress(void *, const char *);
static int walk_dynamic(void) {
    void *nt = GetModuleHandleA("ntdll.dll");
    U32 (*add)(void **, void *, U32, U32, U64, U64) = GetProcAddress(nt, "RtlAddGrowableFunctionTable");
    void (*grow)(void *, U32) = GetProcAddress(nt, "RtlGrowFunctionTable");
    void (*remove)(void *) = GetProcAddress(nt, "RtlDeleteGrowableFunctionTable");
    if (!add || !grow || !remove) return 0;
    // The function array need not reside within the registered range.
    static U32 functions[2][3] = {{8, 24, 64}, {32, 48, 64}};
    void *kernel = GetModuleHandleA("kernel32.dll");
    void *(*alloc_page)(void *, U64, U32, U32) = GetProcAddress(kernel, "VirtualAlloc");
    int (*free_page)(void *, U64, U32) = GetProcAddress(kernel, "VirtualFree");
    if (!alloc_page || !free_page) return 0;
    U32 *area = alloc_page(NULL, 4096, 0x3000, 4);
    if (!area) return 0;
    area[16] = 1; // v1, no prologue or unwind slots
    U64 start = (U64)area, end = start + 4096, base = 0;
    void *table = NULL;
    if (!add(&table, functions, 2, 1, start, end) ||
        add(&table, functions, 1, 2, start, end) || !table ||
        RtlLookupFunctionEntry(start + 9, &base, NULL) != functions || base != start ||
        RtlLookupFunctionEntry(start + 33, &base, NULL)) return 0;
    functions[1][0] = 16;
    grow(table, 2); // overlapping entry
    if (RtlLookupFunctionEntry(start + 33, &base, NULL)) return 0;
    functions[1][0] = 32;
    grow(table, 2);
    void *entry = RtlLookupFunctionEntry(start + 33, &base, NULL);
    if (entry != functions[1] || base != start) return 0;
    U64 stack[2] = {1234, 0}, frame = 0;
    Context ctx;
    RtlCaptureContext(&ctx);
    ctx.reg[4] = (U64)stack;
    ctx.rip = start + 33;
    RtlVirtualUnwind(0, base, ctx.rip, entry, &ctx, NULL, &frame, NULL);
    remove(table);
    return frame == (U64)stack && ctx.rip == 1234 && ctx.reg[4] == (U64)(stack + 1) &&
           !RtlLookupFunctionEntry(start + 33, &base, NULL) && free_page(area, 0, 0x8000);
}

static __declspec(noinline) int walk(void) {
    void *frames[3] = {NULL, NULL, (void *)1}, *caller;
    U32 hash = 0;
    if (RtlCaptureStackBackTrace(0, 2, frames, &hash) != 2 || !frames[0] || !frames[1] ||
        frames[2] != (void *)1 || hash != (U32)((U64)frames[0] + (U64)frames[1]) ||
        RtlCaptureStackBackTrace(1, 1, &caller, NULL) != 1 || caller != frames[1] ||
        RtlCaptureStackBackTrace(0, 0, &caller, &hash) || hash || caller != frames[1])
        return 0;
    if (!walk_v2((U64)v2_final + 4, 1) || !walk_v2((U64)v2_offset + 4, 1) ||
        !walk_v2((U64)v2_bad + 4, 0) || !walk_v2((U64)v2_final + 6, 0))
        return 0;
    Context ctx;
    RtlCaptureContext(&ctx);
    U64 base = 0, frame = 0, old_sp = ctx.reg[4];
    void *module = NULL;
    void *entry = RtlLookupFunctionEntry(ctx.rip, &base, NULL);
    if (!entry || !base || !RtlPcToFileHeader((void *)ctx.rip, &module) ||
        module != (void *)base || RtlLookupFunctionEntry(42, &base, NULL))
        return 0;
    RtlVirtualUnwind(0, base, ctx.rip, entry, &ctx, NULL, &frame, NULL);
    return frame >= old_sp && frame < ctx.reg[4] && ctx.rip &&
           RtlPcToFileHeader((void *)ctx.rip, NULL) == module;
}

static __declspec(noinline) void raise_nested(void) {
    __try {
        RaiseException(0xe0012345, 1, 2, arguments);
        seen = -100;
    } __finally {
        seen += 3;
    }
}

static int match(Pointers *p, U32 code) {
    return p->record->code == code && code == 0xe0012345 && p->record->count == 2 &&
           p->record->args[1] == arguments[1];
}

extern void throw_integer(void);
extern int check_catch(void);
extern int check_rtti(void);

// Use a real local language handler rather than an import thunk. The
// handler asks the dispatcher to clean up both this frame and a nested
// compiler-generated __finally before resuming the target instruction.
extern int invoke_registered(void);
extern void resume_registered(void);
__asm__(".text\n"
        ".globl invoke_registered\n"
        ".seh_proc invoke_registered\n"
        "invoke_registered:\n"
        "subq $40, %rsp\n"
        ".seh_stackalloc 40\n"
        ".seh_endprologue\n"
        ".seh_handler registered_handler, @except, @unwind\n"
        "call raise_registered\n"
        "xorl %eax, %eax\n"
        ".globl resume_registered\n"
        "resume_registered:\n"
        "addq $40, %rsp\n"
        "ret\n"
        ".seh_endproc\n");
static volatile int stage, consolidate;
static Context scratch;
void raise_registered(void) {
    __try {
        RaiseException(0xe0012346, 1, 0, NULL);
        stage = -10;
    } __finally {
        ++stage;
    }
}
static U64 complete_catch(Record *r) {
    // The VCRUNTIME extension DLL locates adjacent fields from these
    // exports. A suspended dispatcher must not occupy the exception spec.
    U64 current = (U64)__current_exception();
    if ((U64)__current_exception_context() != current + 8 ||
        (U64)__processing_throw() != current + 16 || *(void **)(current + 24))
        ExitProcess(95);
    if (r->code != 0x80000029 || r->count != 2 || r->args[1] != 123 || stage != 3)
        ExitProcess(90);
    ++stage;
    if (consolidate == 3) {
        // A second native catch raises across both suspended callbacks.
        consolidate = 2;
        invoke_registered();
        ExitProcess(96);
    }
    if (consolidate == 2)
        RaiseException(0xe0012347, 1, 0, NULL);
    return (U64)resume_registered;
}
int registered_handler(Record *r, U64 frame, Context *ctx, void *dispatch) {
    if (!dispatch || !frame || !ctx)
        ExitProcess(91);
    if (r->code == 0xe0012347) {
        if (r->flags & 2)
            ++stage;
        return 1;
    }
    if (r->flags & 2) {
        if (!(r->flags & 0x20) || stage != 2)
            ExitProcess(92);
        ++stage;
        return 1;
    }
    if (r->code != 0xe0012346)
        return 1;
    stage = 1;
    if (!consolidate)
        RtlUnwindEx(frame, (U64)resume_registered, r, 89, &scratch, NULL);
    Record redirect;
    redirect.code = 0x80000029; // STATUS_UNWIND_CONSOLIDATE
    redirect.flags = 1;
    redirect.count = 2;
    redirect.args[0] = (U64)complete_catch;
    redirect.args[1] = 123;
    RtlUnwindEx(frame, 0, &redirect, 89, &scratch, NULL);
}

static int run(void) {
    const char *arg = GetCommandLineA();
    while (*arg && *arg != ' ')
        ++arg;
    if (*arg && (arg[1] == 'd' || arg[1] == 'm' || arg[1] == 'o' ||
                 arg[1] == 'b' || arg[1] == 'p')) {
        U64 info[9] = {sizeof info, 0, 0, (U64)"example.dll", 1, (U64)"LoadIt", 0, 0, 127};
        U64 param = (U64)info;
        if (arg[1] == 'o') {
            info[4] = 0;
            info[5] = 218;
        } else if (arg[1] == 'b')
            param = 1;
        else if (arg[1] == 'p')
            info[3] = (U64)"folder/example.dll";
        RaiseException(arg[1] == 'm' ? 0xc06d007e : 0xc06d007f, 0, 1, &param);
        return 95;
    }
    if (*arg && arg[1] == 'f') {
        U64 malformed[] = {0x19930520, 1, 1, 1};
        RaiseException(0xe06d7363, 1, 4, malformed);
        return 99;
    }
    if (*arg && arg[1] == 'c') {
        SetUnhandledExceptionFilter(inspect_cpp);
        throw_integer();
        return 78;
    }
    if (*arg && arg[1] == 'u') {
        RaiseException(0xe0123456, 0, 0, NULL);
        return 71;
    }
    void *last = AddVectoredExceptionHandler(0, resume_vector);
    first_handler = AddVectoredExceptionHandler(1, before);
    if (!last || !first_handler)
        return 61;
    RaiseException(0xe0012344, 0, 0, NULL);
    RaiseException(0xe0012344, 0, 0, NULL);
    if (sequence != 122 || RemoveVectoredExceptionHandler(first_handler) ||
        !RemoveVectoredExceptionHandler(last))
        return 62;
    if (!walk_dynamic())
        return 101;
    if (!walk())
        return 72;
    if (SetUnhandledExceptionFilter(inspect) != NULL)
        return 73;
    if (*arg && arg[1] == 'n') {
        RaiseException(0xe0012345, 1, 2, arguments);
        return 74;
    }
    RaiseException(0xe0012345, 0, 2, arguments);
    if (seen != 1 || SetUnhandledExceptionFilter(NULL) != inspect ||
        *__current_exception() || *__current_exception_context())
        return 75;
    __try {
        raise_nested();
        return 76;
    } __except(match(_exception_info(), _exception_code())) {
        seen += 5;
    }
    if (seen != 9)
        return 77;
    // The unwinder keeps out of the last part of the caller's buffer, where
    // programs made with Free Pascal already have a return address.
    scratch.tail[512] = scratch.tail[975] = 0x5a;
    if (invoke_registered() != 89 || stage != 3 || *__current_exception())
        return 87;
    if (scratch.tail[512] != 0x5a || scratch.tail[975] != 0x5a)
        return 99;
    consolidate = 1;
    if (invoke_registered() != 89 || stage != 4 || *__current_exception())
        return 88;
    consolidate = 2;
    __try {
        invoke_registered();
        return 93;
    } __except(_exception_code() == 0xe0012347) {
        if (stage != 5 || *__current_exception())
            return 94;
    }
    consolidate = 3;
    __try {
        invoke_registered();
        return 97;
    } __except(_exception_code() == 0xe0012347) {
        if (stage != 6 || *__current_exception() || *__current_exception_context())
            return 98;
    }
    int rtti = check_rtti();
    return rtti ? rtti : check_catch();
}

void mainCRTStartup(void) { ExitProcess(run()); }
