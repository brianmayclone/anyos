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
// No kernel service reads or changes the registers of another thread.
int WIN(GetThreadContext, 8) GetThreadContext(u32 thread, void *context) {
    (void)thread;
    (void)context;
    return fail(NOT_IMPLEMENTED);
}
int WIN(SetThreadContext, 8) SetThreadContext(u32 thread, const void *context) {
    (void)thread;
    (void)context;
    return fail(NOT_IMPLEMENTED);
}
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
int WIN(SetConsoleCtrlHandler, 8) SetConsoleCtrlHandler(void *handler, int add) {
    (void)handler;
    (void)add;
    return 1; // The native terminal ends a console program directly.
}
int WIN(ReadConsoleW, 20) ReadConsoleW(u32 handle, u16 *out, u32 count, u32 *done, const void *control) {
    (void)handle;
    (void)out;
    (void)count;
    (void)control;
    if (done) *done = 0;
    return fail(NOT_SUPPORTED);
}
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

// Setup and configuration manager views without exposed device nodes.
u32 WIN(SetupDiGetClassDevsW, 16) SetupDiGetClassDevsW(const void *class, const u16 *filter, u32 parent, u32 flags) {
    (void)class;
    (void)filter;
    (void)parent;
    (void)flags;
    fail(259); // ERROR_NO_MORE_ITEMS
    return UINT32_MAX;
}
int WIN(SetupDiEnumDeviceInterfaces, 20) SetupDiEnumDeviceInterfaces(u32 set, void *device, const void *class,
                                                                     u32 index, void *out) {
    (void)set;
    (void)device;
    (void)class;
    (void)index;
    (void)out;
    return fail(259);
}
int WIN(SetupDiGetDeviceInterfaceDetailW, 24) SetupDiGetDeviceInterfaceDetailW(u32 set, void *interface, void *out,
                                                                               u32 size, u32 *needed, void *device) {
    (void)set;
    (void)interface;
    (void)out;
    (void)size;
    (void)device;
    if (needed) *needed = 0;
    return fail(6);
}
u32 WIN(SetupDiOpenDevRegKey, 24) SetupDiOpenDevRegKey(u32 set, void *device, u32 scope, u32 profile, u32 type,
                                                       u32 access) {
    (void)set;
    (void)device;
    (void)scope;
    (void)profile;
    (void)type;
    (void)access;
    fail(6);
    return UINT32_MAX;
}
enum { CR_INVALID_POINTER = 3, CR_NO_SUCH_DEVNODE = 13 };
u32 WIN(CM_Get_Device_ID_List_SizeW, 12) CM_Get_Device_ID_List_SizeW(u32 *size, const u16 *filter, u32 flags) {
    (void)filter;
    (void)flags;
    if (!size) return CR_INVALID_POINTER;
    *size = 1;
    return 0;
}
u32 WIN(CM_Get_Device_ID_ListW, 16) CM_Get_Device_ID_ListW(const u16 *filter, u16 *out, u32 size, u32 flags) {
    (void)filter;
    (void)flags;
    if (!out || !size) return CR_INVALID_POINTER;
    *out = 0;
    return 0;
}
u32 WIN(CM_Locate_DevNodeW, 12) CM_Locate_DevNodeW(u32 *node, const u16 *id, u32 flags) {
    (void)id;
    (void)flags;
    if (node) *node = 0;
    return CR_NO_SUCH_DEVNODE;
}
#ifdef _M_IX86
u32 WIN(CM_Locate_DevNodeA, 12) CM_Locate_DevNodeA(u32 *node, const char *id, u32 flags) {
    (void)id;
    return CM_Locate_DevNodeW(node, NULL, flags);
}
u32 WIN(CM_Enable_DevNode, 8) CM_Enable_DevNode(u32 node, u32 flags) {
    (void)node, (void)flags;
    return CR_NO_SUCH_DEVNODE;
}
u32 WIN(CM_Disable_DevNode, 8) CM_Disable_DevNode(u32 node, u32 flags) {
    (void)node, (void)flags;
    return CR_NO_SUCH_DEVNODE;
}
#endif
#define NO_NODE(name, bytes, ...) \
    u32 WIN(name, bytes) name(__VA_ARGS__)
NO_NODE(CM_Get_Child, 12, u32 *out, u32 node, u32 flags) {
    (void)out, (void)node, (void)flags;
    return CR_NO_SUCH_DEVNODE;
}
NO_NODE(CM_Get_Sibling, 12, u32 *out, u32 node, u32 flags) {
    (void)out, (void)node, (void)flags;
    return CR_NO_SUCH_DEVNODE;
}
NO_NODE(CM_Get_DevNode_Status, 16, u32 *status, u32 *problem, u32 node, u32 flags) {
    (void)status, (void)problem, (void)node, (void)flags;
    return CR_NO_SUCH_DEVNODE;
}
NO_NODE(CM_Get_DevNode_Registry_PropertyW, 24, u32 node, u32 property, u32 *type, void *out, u32 *size, u32 flags) {
    (void)node, (void)property, (void)type, (void)out, (void)size, (void)flags;
    return CR_NO_SUCH_DEVNODE;
}
NO_NODE(CM_Get_Device_IDW, 16, u32 node, u16 *out, u32 size, u32 flags) {
    (void)node, (void)out, (void)size, (void)flags;
    return CR_NO_SUCH_DEVNODE;
}
NO_NODE(CM_Open_DevNode_Key, 24, u32 node, u32 access, u32 profile, u32 mode, u32 *key, u32 flags) {
    (void)node, (void)access, (void)profile, (void)mode, (void)key, (void)flags;
    return CR_NO_SUCH_DEVNODE;
}
