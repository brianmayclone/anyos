// SPDX-License-Identifier: MIT
// Kernel32 owns completion packets. The kernel owns the event used to wait
// on a port, and binds each file's port and key to its open file description.
#include <stdint.h>
#include <stddef.h>

typedef uintptr_t DispatchHandle;
typedef uint32_t u32;
#define WIN(name, n) __declspec(dllexport)
#define IMPORT __declspec(dllimport)
#define DISPATCH_PORT ((DispatchHandle)0x5300000000)
#define DISPATCH_ID_MASK ((DispatchHandle)0xffffff)
#define dispatch_wait WaitForSingleObject
#define dispatch_close CloseHandle

extern void SetLastError(u32);
extern void Sleep(u32);
extern u32 GetTickCount(void);
extern u32 WaitForSingleObject(DispatchHandle, u32);
extern int CloseHandle(DispatchHandle);
extern DispatchHandle CreateEventW(const void *, int, int, const uint16_t *);
extern int SetEvent(DispatchHandle);
extern int ResetEvent(DispatchHandle);
extern DispatchHandle GetProcessHeap(void);
extern void *HeapAlloc(DispatchHandle, u32, size_t);
extern int HeapFree(DispatchHandle, u32, void *);
IMPORT u32 WxeDescriptor(DispatchHandle, u32, uintptr_t);
IMPORT int WxeReadFile(DispatchHandle, void *, u32, u32 *, void *);
IMPORT int WxeWriteFile(DispatchHandle, const void *, u32, u32 *, void *);

static void *packet_alloc(size_t bytes) { return HeapAlloc(GetProcessHeap(), 0, bytes); }
static void packet_free(void *p) { HeapFree(GetProcessHeap(), 0, p); }

#include "iocp_shared.h"

DispatchHandle WIN(CreateIoCompletionPort, 16)
CreateIoCompletionPort(DispatchHandle file, DispatchHandle existing, uintptr_t key, u32 concurrency) {
    // As on PE32+, this port does not impose a worker concurrency limit.
    (void)concurrency;
    if (file == UINTPTR_MAX) return new_port(existing);
    // Disk descriptors only. No asynchronous pipe worker or socket provider
    // is registered with these ports. Never attach one without its producer.
    if (file >= 0x4e000000u) return fail(50);
    DispatchHandle port = existing ? existing : new_port(0);
    if (!port) return 0;
    uintptr_t binding[2] = {port, key};
    enter();
    u32 error = ports[port % COUNT].handle == port
        ? WxeDescriptor(file, 3, (uintptr_t)binding) : 6;
    leave();
    if (!error) return port;
    if (!existing) close_port(port);
    return fail(error);
}

// Regular files finish inline, as in win32/pipes.c. Capture the association
// before issuing I/O. Only read InternalHigh after the service has validated
// and completed OVERLAPPED. The event may be an odd WXE handle.
static int transfer(DispatchHandle file, void *data, u32 bytes, u32 *count, void *overlapped, int write) {
    uintptr_t binding[2] = {0};
    int attached = overlapped && file < 0x4e000000u &&
                   WxeDescriptor(file, 4, (uintptr_t)binding) == 0;
    int ok = write ? WxeWriteFile(file, data, bytes, count, overlapped)
                   : WxeReadFile(file, data, bytes, count, overlapped);
    if (ok && attached && binding[0]) {
        const uintptr_t *op = overlapped;
        PostQueuedCompletionStatus(binding[0], (u32)op[1], binding[1], (uintptr_t)op);
    }
    return ok;
}

int WIN(ReadFile, 20) ReadFile(DispatchHandle file, void *data, u32 bytes, u32 *count, void *overlapped) {
    return transfer(file, data, bytes, count, overlapped, 0);
}

int WIN(WriteFile, 20) WriteFile(DispatchHandle file, const void *data, u32 bytes, u32 *count, void *overlapped) {
    return transfer(file, (void *)data, bytes, count, overlapped, 1);
}
