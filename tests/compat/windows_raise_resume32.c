// SPDX-License-Identifier: MIT
// Resume a PE32 worker's own suspended computation from a software exception.
// The first round moves ESP, which used to terminate WXE with 0xc0000028.
#include <windows.h>
#include <stdio.h>
#define CHECK(x) do { if (!(x)) { printf("raise32 line %d\n", __LINE__); ExitProcess(__LINE__); } } while (0)
#define SOFTWARE 0xe0123456u
enum { ALL_PARTS = CONTEXT_FULL | CONTEXT_DEBUG_REGISTERS | CONTEXT_FLOATING_POINT | CONTEXT_EXTENDED_REGISTERS };
extern char spin_begin[], spin_end[], raise_moved[], raise_same[], after_raise[];
volatile DWORD ready, advance, limit, stack_at_spin, value;
static DWORD worker_id, delta;
static volatile DWORD hits;
static int floating_only;
static CONTEXT saved;
DWORD WINAPI worker(void *arg);

// The idle loop preserves flags. Each exception must restore the carry,
// stack, running total and x87 value. Extended saves must also restore XMM5.
__asm__(".intel_syntax noprefix\n.text\n.globl _worker@4\n_worker@4:\n"
        " push ebx\n mov [_stack_at_spin], esp\n xor ebx, ebx\n fld1\n"
        "1: mov eax, 7\n movd xmm5, eax\n xor ecx, ecx\n stc\n"
        " inc dword ptr [_ready]\n"
        ".globl _spin_begin\n_spin_begin:\n pause\n mov ecx, [_advance]\n jecxz _spin_begin\n"
        ".globl _spin_end\n_spin_end:\n jnc 2f\n cmp esp, [_stack_at_spin]\n jne 2f\n"
        " mov dword ptr [_advance], 0\n fst dword ptr [_value]\n"
        " cmp dword ptr [_value], 0x3f800000\n jne 2f\n"
        " movd eax, xmm5\n add ebx, eax\n mov ecx, [_ready]\n cmp ecx, [_limit]\n jb 1b\n"
        " mov eax, ebx\n jmp 3f\n2: xor eax, eax\n"
        "3: mov esp, [_stack_at_spin]\n fstp st(0)\n pop ebx\n ret 4\n"
        ".globl _raise_moved\n_raise_moved:\n sub esp, 16\n"
        ".globl _raise_same\n_raise_same:\n mov ebx, -1\n fstp st(0)\n fldz\n"
        " push 0\n push 0\n push 0\n push 0xe0123456\n clc\n call _RaiseException@16\n"
        ".globl _after_raise\n_after_raise:\n jmp 2b\n.att_syntax\n");

static LONG CALLBACK resume(EXCEPTION_POINTERS *info) {
    EXCEPTION_RECORD *r = info->ExceptionRecord;
    CONTEXT *c = info->ContextRecord;
    if (r->ExceptionCode != SOFTWARE || GetCurrentThreadId() != worker_id)
        return EXCEPTION_CONTINUE_SEARCH;
    CHECK(!r->ExceptionFlags && r->ExceptionAddress == after_raise);
    CHECK(c->Eip == (DWORD)after_raise && c->Esp + delta == saved.Esp);
    CHECK(c->Ebx == 0xffffffff && !(c->EFlags & 1));
    *c = saved;
    if (floating_only) {
        c->ContextFlags = CONTEXT_FULL | CONTEXT_FLOATING_POINT;
        ZeroMemory(c->ExtendedRegisters + 32, 10);
    } else {
        c->ExtendedRegisters[27] = 0xff; // reserved MXCSR bits must be masked
    }
    ++hits;
    advance = 1;
    return EXCEPTION_CONTINUE_EXECUTION;
}

static void run(DWORD rounds, DWORD shift, int old_layout) {
    DWORD code;
    delta = shift;
    floating_only = old_layout;
    hits = ready = advance = 0;
    limit = rounds;
    HANDLE t = CreateThread(NULL, 0, worker, NULL, 0, &worker_id);
    CHECK(t);
    for (DWORD i = 1; i <= rounds; ++i) {
        DWORD start = GetTickCount();
        while (ready != i) {
            CHECK(GetTickCount() - start < 10000 && WaitForSingleObject(t, 0) == WAIT_TIMEOUT);
            Sleep(1);
        }
        CHECK(SuspendThread(t) == 0);
        saved.ContextFlags = ALL_PARTS;
        CHECK(GetThreadContext(t, &saved));
        CHECK(saved.Eip >= (DWORD)spin_begin && saved.Eip < (DWORD)spin_end);
        CHECK(saved.Esp == stack_at_spin && saved.Ebx == 7 * (i - 1) && (saved.EFlags & 1));
        CHECK(saved.FloatSave.RegisterArea[8] == 0xff && saved.FloatSave.RegisterArea[9] == 0x3f);
        CHECK(saved.ExtendedRegisters[160 + 5 * 16] == 7);
        CONTEXT redirect = saved;
        redirect.ContextFlags = CONTEXT_CONTROL | CONTEXT_EXTENDED_REGISTERS;
        redirect.Eip = (DWORD)(shift ? raise_moved : raise_same);
        if (!old_layout) redirect.ExtendedRegisters[160 + 5 * 16] = 0;
        CHECK(SetThreadContext(t, &redirect));
        CHECK(ResumeThread(t) == 1);
    }
    CHECK(WaitForSingleObject(t, 10000) == WAIT_OBJECT_0 && hits == rounds);
    CHECK(GetExitCodeThread(t, &code) && code == 7 * rounds && CloseHandle(t));
    printf("RAISE32 delta %lu floating-only %d rounds %lu total %lu\n", shift, old_layout, rounds, code);
}

int main(void) {
    void *handler = AddVectoredExceptionHandler(1, resume);
    CHECK(handler);
    run(300, 16, 0);
    run(1, 0, 0);
    run(1, 16, 1);
    CHECK(RemoveVectoredExceptionHandler(handler));
    puts("RAISE32 PASS");
    return 0;
}
