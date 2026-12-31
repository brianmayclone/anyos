// SPDX-License-Identifier: MIT
// PE32 device, locale and thread queries with a fixed answer on this system.
#include "runtime.h"
enum { NOT_SUPPORTED = 50, INVALID_PARAMETER = 87, NOT_IMPLEMENTED = 120 };
static u32 fail(u32 error) {
    SetLastError(error);
    return 0;
}

u32 wxe_child_thread(u32);
u32 __stdcall GetLastError(void);
u32 __stdcall OpenProcess(u32, int, u32);
int __stdcall CloseHandle(u32);
// The kernel counts how often a thread was suspended. The first thread of a
// child is reached through its process.
enum { RESUME = 0x27b, SUSPEND = 0x318, SUSPEND_FIRST = 3, RESUME_FIRST = 4 };
static u32 count_thread(u32 thread, int on) {
    const u32 child = wxe_child_thread(thread);
    if (!child) return wxe_call(on ? SUSPEND : RESUME, thread, 0, 0, 0);
    const u32 own = child == UINT32_MAX ? 0 : OpenProcess(0x800, 0, child); // PROCESS_SUSPEND_RESUME
    if (!own) return UINT32_MAX;
    const u32 count = wxe_call(SUSPEND, own, on ? SUSPEND_FIRST : RESUME_FIRST, 0, 0), error = GetLastError();
    CloseHandle(own);
    if (count == UINT32_MAX) SetLastError(error);
    return count;
}
u32 WIN(SuspendThread, 4) SuspendThread(u32 thread) { return count_thread(thread, 1); }
u32 WIN(ResumeThread, 4) ResumeThread(u32 thread) { return count_thread(thread, 0); }
int WIN(TerminateThread, 8) TerminateThread(u32 thread, u32 code) {
    (void)thread;
    (void)code;
    return fail(NOT_IMPLEMENTED);
}
u32 __stdcall GetCurrentThreadId(void);
u32 WIN(GetThreadId, 4) GetThreadId(u32 thread) {
    const u32 child = wxe_child_thread(thread);
    if (child) return child == UINT32_MAX ? 0 : child;
    return thread == UINT32_MAX - 1 ? GetCurrentThreadId() : wxe_call(0x311, thread, 0, 0, 0);
}
u32 WIN(GetProcessIdOfThread, 4) GetProcessIdOfThread(u32 thread) { return wxe_call(0x311, thread, 1, 0, 0); }
// The thread of this process that takes user APCs through a handle, or 0.
u32 wxe_apc_thread(u32 thread) {
    return thread == UINT32_MAX - 1 ? GetCurrentThreadId() : wxe_call(0x311, thread, 7, 0, 0);
}

// As on i386 Windows the frame of the caller is left out: the stored position
// is the return address of the function that calls this one.
__asm__(".text\n.globl _RtlCaptureContext@4\n_RtlCaptureContext@4:\n"
        "pushl %eax\n movl 8(%esp), %eax\n"
        "movl %ebx, 0xa4(%eax)\n movl %ecx, 0xac(%eax)\n movl %edx, 0xa8(%eax)\n"
        "movl %esi, 0xa0(%eax)\n movl %edi, 0x9c(%eax)\n"
        "popl %ecx\n movl %ecx, 0xb0(%eax)\n"
        "pushfl\n popl 0xc0(%eax)\n"
        "movl %cs, %ecx\n movl %ecx, 0xbc(%eax)\n movl %ds, %ecx\n movl %ecx, 0x98(%eax)\n movl %es, %ecx\n movl %ecx, 0x94(%eax)\n"
        "movl %fs, %ecx\n movl %ecx, 0x90(%eax)\n movl %gs, %ecx\n movl %ecx, 0x8c(%eax)\n movl %ss, %ecx\n movl %ecx, 0xc8(%eax)\n"
        "movl 4(%ebp), %ecx\n movl %ecx, 0xb8(%eax)\n"
        "movl (%ebp), %ecx\n movl %ecx, 0xb4(%eax)\n"
        "leal 8(%ebp), %ecx\n movl %ecx, 0xc4(%eax)\n"
        "movl $0x10007, (%eax)\n" // CONTEXT_FULL
        "movl 0xac(%eax), %ecx\n retl $4\n");
#pragma comment(linker, "/export:RtlCaptureContext=_RtlCaptureContext@4")

u32 WIN(GetConsoleWindow, 0) GetConsoleWindow(void) { return 0; }
int WIN(DeviceIoControl, 32) DeviceIoControl(u32 device, u32 code, void *in, u32 in_size, void *out, u32 out_size,
                                             u32 *done, void *overlapped) {
    (void)device;
    (void)code;
    (void)in;
    (void)in_size;
    (void)out;
    (void)out_size;
    (void)overlapped;
    if (done) *done = 0;
    return fail(1); // ERROR_INVALID_FUNCTION
}

// The ANSI code page is UTF-8 or single-byte. Neither has DBCS lead bytes.
int WIN(IsDBCSLeadByte, 4) IsDBCSLeadByte(u8 byte) {
    (void)byte;
    return 0;
}
int WIN(IsDBCSLeadByteEx, 8) IsDBCSLeadByteEx(u32 page, u8 byte) {
    if (page == 932) return (byte >= 0x81 && byte <= 0x9f) || (byte >= 0xe0 && byte <= 0xfc);
    if (page == 936 || page == 949 || page == 950) return byte >= 0x81 && byte <= 0xfe;
    return 0;
}

int WIN(AllocateLocallyUniqueId, 4) AllocateLocallyUniqueId(u32 *out) {
    static u32 next = 1000; // Lower values are reserved for well-known LUIDs.
    if (!out) return fail(INVALID_PARAMETER);
    out[0] = __atomic_add_fetch(&next, 1, __ATOMIC_RELAXED);
    out[1] = DWORD(teb() + 0x20); // Distinguish processes.
    return 1;
}

