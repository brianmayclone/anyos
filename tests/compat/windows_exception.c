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
IMPORT Filter SetUnhandledExceptionFilter(Filter);
IMPORT void RtlCaptureContext(Context *);
IMPORT void *RtlPcToFileHeader(void *, void **);
IMPORT void *RtlLookupFunctionEntry(U64, U64 *, void *);
IMPORT void *RtlVirtualUnwind(U32, U64, U64, void *, Context *, void **, U64 *, void *);
IMPORT Record **__current_exception(void);
IMPORT Context **__current_exception_context(void);
unsigned long _exception_code(void);
void *_exception_info(void);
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

static __declspec(noinline) int walk(void) {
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

static int run(void) {
    const char *arg = GetCommandLineA();
    while (*arg && *arg != ' ')
        ++arg;
    if (*arg && arg[1] == 'c') {
        SetUnhandledExceptionFilter(inspect_cpp);
        throw_integer();
        return 78;
    }
    if (*arg && arg[1] == 'u') {
        RaiseException(0xe0123456, 0, 0, NULL);
        return 71;
    }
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
    return check_catch();
}

void mainCRTStartup(void) { ExitProcess(run()); }
