// SPDX-License-Identifier: MIT
// Registers of a suspended PE32 thread: one that computes, one that waits in a
// call, the x87 and vector registers, and a change of all of them.
#include <windows.h>
#include <stdio.h>
#define CHECK(x) do { if (!(x)) { printf("line %d, error %lu\n", __LINE__, GetLastError()); ExitProcess(__LINE__); } } while (0)
enum { REGISTERS = CONTEXT_FULL | CONTEXT_FLOATING_POINT | CONTEXT_EXTENDED_REGISTERS | CONTEXT_DEBUG_REGISTERS };
volatile int spinning;
static HANDLE event;
extern char spin_begin[], spin_end[], landed[];
DWORD WINAPI spin(void *unused);
// Every register that the caller has to keep gets a value of its own. The
// place `landed` is reached by SetThreadContext only.
__asm__(".intel_syntax noprefix\n.text\n.globl _spin@4\n_spin@4:\n push ebx\n push esi\n push edi\n push ebp\n"
        " mov ebx, 0x11112222\n mov esi, 0x33334444\n mov edi, 0x55556666\n mov ebp, 0x77778888\n mov ecx, 0x9999\n mov edx, 0xaaaa\n mov eax, 0xbbbb\n"
        " movd xmm5, ebx\n fldpi\n fld1\n mov dword ptr [_spinning], 1\n"
        ".globl _spin_begin\n_spin_begin:\n pause\n jmp _spin_begin\n.globl _spin_end\n_spin_end:\n"
        ".globl _landed\n_landed:\n fstp st(0)\n fstp st(0)\n movd eax, xmm5\n add eax, ebx\n add eax, ecx\n add eax, ebp\n"
        " pop ebp\n pop edi\n pop esi\n pop ebx\n ret 4\n.att_syntax\n");
static DWORD WINAPI waits(void *unused) {
    (void)unused;
    return WaitForSingleObject(event, 60000) + 40;
}
int main(void) {
    static CONTEXT c, d;
    DWORD id, code;
    event = CreateEventW(NULL, TRUE, FALSE, NULL);
    HANDLE t = CreateThread(NULL, 0, spin, NULL, 0, &id);
    CHECK(t && event);
    while (!spinning) Sleep(1);
    for (int i = 0; i < 200; ++i) {
        CHECK(SuspendThread(t) == 0);
        memset(&c, 0, sizeof c);
        c.ContextFlags = REGISTERS;
        CHECK(GetThreadContext(t, &c));
        CHECK(c.Eip >= (DWORD)spin_begin && c.Eip < (DWORD)spin_end);
        CHECK(c.Ebx == 0x11112222 && c.Esi == 0x33334444 && c.Edi == 0x55556666 && c.Ebp == 0x77778888);
        CHECK(c.Ecx == 0x9999 && c.Edx == 0xaaaa && c.Eax == 0xbbbb);
        CHECK(*(DWORD *)(c.ExtendedRegisters + 160 + 5 * 16) == c.Ebx && !c.Dr7);
        // 1.0 on top, pi below it, six registers empty
        const BYTE *st = c.FloatSave.RegisterArea;
        CHECK(*(WORD *)(st + 8) == 0x3fff && *(WORD *)(st + 18) == 0x4000 && *(DWORD *)(st + 14) == 0xc90fdaa2);
        CHECK((c.FloatSave.StatusWord >> 11 & 7) == 6 && (c.FloatSave.TagWord & 0xffff) == 0x0fff);
        MEMORY_BASIC_INFORMATION m;
        CHECK(VirtualQuery((void *)c.Esp, &m, sizeof m) && m.State == MEM_COMMIT && m.Protect == PAGE_READWRITE);
        CHECK(ResumeThread(t) == 1);
    }
    // A handle without the right, and flags of another processor
    HANDLE weak = OpenThread(THREAD_SUSPEND_RESUME, FALSE, id);
    CHECK(weak && !GetThreadContext(weak, &c) && GetLastError() == ERROR_ACCESS_DENIED);
    c.ContextFlags = 0x100007;
    CHECK(!GetThreadContext(t, &c) && GetLastError() == ERROR_INVALID_PARAMETER);

    CHECK(SuspendThread(t) == 0);
    c.ContextFlags = REGISTERS;
    CHECK(GetThreadContext(t, &c));
    c.Eip = (DWORD)landed, c.Ebx = 1000, c.Ecx = 200, c.Ebp = 30;
    *(DWORD *)(c.ExtendedRegisters + 160 + 5 * 16) = 50000;
    CHECK(SetThreadContext(t, &c));
    d.ContextFlags = REGISTERS;
    CHECK(GetThreadContext(t, &d) && d.Eip == c.Eip && d.Ebx == 1000 && d.Ebp == 30 && d.Esp == c.Esp && d.Esi == c.Esi);
    CHECK(ResumeThread(t) == 1 && !WaitForSingleObject(t, 10000));
    CHECK(GetExitCodeThread(t, &code) && code == 51230);

    t = CreateThread(NULL, 0, waits, NULL, 0, NULL);
    Sleep(200);
    CHECK(t && SuspendThread(t) == 0);
    c.ContextFlags = CONTEXT_FULL;
    CHECK(GetThreadContext(t, &c) && c.Eip && c.Esp);
    SetEvent(event);
    CHECK(WaitForSingleObject(t, 200) == WAIT_TIMEOUT);
    c.ContextFlags = CONTEXT_FULL;
    CHECK(GetThreadContext(t, &c)); // now at the end of its call
    CHECK(ResumeThread(t) == 1 && !WaitForSingleObject(t, 10000));
    CHECK(GetExitCodeThread(t, &code) && code == 40);
    return 0;
}
