// SPDX-License-Identifier: MIT
// Native ARM64 PE guest. No Windows SDK or CRT.
#include "../../../libs/libwxecore/arm64/seh.h"

typedef struct { Record *record; Context *context; } ExceptionPointers;
#define IMPORT __declspec(dllimport)
IMPORT __declspec(noreturn) void ExitProcess(U32);
IMPORT void RtlCaptureContext(Context *);
IMPORT Function *RtlLookupFunctionEntry(U64, U64 *, void *);
IMPORT void RaiseException(U32, U32, U32, const U64 *);
IMPORT void *AddVectoredExceptionHandler(U32, int (*)(ExceptionPointers *));
IMPORT U32 RemoveVectoredExceptionHandler(void *);

#define ACCESS 0xc0000005u
#define DIVIDE 0xc0000094u
#define USER 0xe0001234u

// One known 4-byte faulting instruction with a real caller scope. Keeping
// this as a separate leaf also prevents a compiler from removing a null load.
extern U32 fault(void);
extern const U32 bad_load;
__asm__(".text\n"
        ".p2align 2\n"
        ".globl fault\n"
        "fault:\n"
        "mov x9, xzr\n"
        ".globl bad_load\n"
        "bad_load:\n"
        "ldr w0, [x9]\n"
        "ret\n");

static volatile U32 resumed;
static int resume(ExceptionPointers *p) {
    if (p->record->code != ACCESS || p->context->pc != (U64)&bad_load ||
        p->record->address != &bad_load || p->record->count < 2 ||
        p->record->info[0] != 0 || p->record->info[1] != 0) return 0;
    p->context->pc += 4;
    p->context->x[0] = 0x1234;
    resumed++;
    return -1; // EXCEPTION_CONTINUE_EXECUTION
}

static int match(ExceptionPointers *p, U32 code) {
    if (p->record->code != code) return 0;
    if (code == ACCESS)
        return p->record->address == &bad_load && p->context->pc == (U64)&bad_load;
    if (code == USER)
        return p->record->count == 2 && p->record->info[0] == 17 &&
               p->record->info[1] == 0x1122334455667788ULL;
    return 1;
}

#define FILTER(code) match((ExceptionPointers *)_exception_info(), code)

__declspec(noinline) static void check_access(void) {
    __try {
        fault();
        ExitProcess(61);
    } __except (FILTER(ACCESS)) {
        return;
    }
}

__declspec(noinline) static void check_divide(void) {
    // AArch64 SDIV returns zero for a zero divisor. Generate the Windows
    // integer exception explicitly so this tests the actual dispatcher.
    __try {
        RaiseException(DIVIDE, 0, 0, 0);
        ExitProcess(62);
    } __except (FILTER(DIVIDE)) {
        return;
    }
}

__declspec(noinline) static void check_nested(void) {
    volatile U32 phase = 1;
    const U64 args[] = {17, 0x1122334455667788ULL};
    __try {
        __try {
            RaiseException(USER, 0, 2, args);
            phase = 7;
        } __finally {
            phase = phase * 10 + 2;
        }
    } __except (FILTER(USER)) {
        if (phase != 12) ExitProcess(63);
        phase = 123;
    }
    if (phase != 123) ExitProcess(64);
}

static int modules(U8 *peb) {
    U8 *ldr = *(U8 **)(peb + 0x18);
    if (!ldr || !ldr[4]) return 0;
    U8 *head = ldr + 0x10;
    U8 *entry = *(U8 **)head;
    if (!entry || entry == head || *(U64 *)(entry + 0x30) != *(U64 *)(peb + 0x10)) return 0;
    U8 *prev = head;
    int found = 0;
    for (unsigned i = 0; i < 128 && entry && entry != head; i++) {
        if (*(U8 **)(entry + 8) != prev) return 0;
        U16 *name = *(U16 **)(entry + 0x60);
        if (*(U16 *)(entry + 0x58) == 18 && name) {
            unsigned j = 0;
            while (j < 9 && (name[j] | 32) == (U16)"ntdll.dll"[j]) j++;
            if (j == 9 && *(U64 *)(entry + 0x30) && *(U32 *)(entry + 0x40)) found = 1;
        }
        prev = entry;
        entry = *(U8 **)entry;
    }
    return found && entry == head && *(U8 **)(head + 8) == prev;
}

IMPORT U64 VirtualQuery(const void *, void *, U64);
static const U64 read_only = 0x44776655;
static int protection(const void *address, U32 mask) {
    struct {
        U64 base, allocation;
        U32 initial, partition;
        U64 size;
        U32 state, protect, type, pad;
    } region;
    return VirtualQuery(address, &region, sizeof region) == sizeof region &&
        region.state == 0x1000 && (region.protect & mask) &&
        (U64)address - region.base < region.size;
}

void mainCRTStartup(void) {
    Context ctx;
    if (!protection(check_nested, 0xf0)) ExitProcess(71);
    if (!protection(&read_only, 0x02)) ExitProcess(72);
    if (!protection((const void *)&resumed, 0x0c)) ExitProcess(73);
    if (!protection(&ctx, 0x04)) ExitProcess(74);
    RtlCaptureContext(&ctx);
    U8 *teb;
    __asm__ volatile("mov %0, x18" : "=r"(teb));
    if (!teb || ctx.x[18] != (U64)teb || (ctx.sp & 15) || !ctx.pc ||
        ctx.pc != ctx.x[30] || (ctx.flags & 0x400007) != 0x400007) ExitProcess(65);
    U8 *peb = *(U8 **)(teb + 0x60);
    if (!peb || !modules(peb)) ExitProcess(66);
    U64 image = 0;
    Function *fn = RtlLookupFunctionEntry((U64)check_nested, &image, 0);
    if (!fn || image != *(U64 *)(peb + 0x10) ||
        image + fn->begin != (U64)check_nested) ExitProcess(67);

    check_access();
    check_divide();
    check_nested();
    void *veh = AddVectoredExceptionHandler(1, resume);
    if (!veh) ExitProcess(68);
    if (fault() != 0x1234 || resumed != 1) ExitProcess(69);
    if (!RemoveVectoredExceptionHandler(veh)) ExitProcess(70);
    ExitProcess(42);
}
