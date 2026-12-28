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

extern uintptr_t GetModuleHandleW(const uint16_t *);
extern void *GetProcAddress(uintptr_t, const char *);
extern u32 GetFileType(DispatchHandle);
static void *socket_provider(const char *entry) {
    uintptr_t module = GetModuleHandleW(L"ws2_32.dll");
    return module ? GetProcAddress(module, entry) : NULL;
}

typedef uint16_t u16;
#define DISPATCH_IMPORT extern
IMPORT uintptr_t WxeNamedPipe(u32, uintptr_t, uintptr_t, const void *);
extern u32 GetCurrentThreadId(void);
extern u32 GetLastError(void);
extern uintptr_t CreateThread(const u32 *, uintptr_t, u32 (*)(void *), void *, u32, u32 *);
static int live_port(DispatchHandle);
static int named_pipe(uintptr_t file) {
    return file - 0x52000000u < 0x1000000u && WxeNamedPipe(15, file, 0, NULL);
}
extern int wxe_run_apcs(void);
#include "iocp_shared.h"

static int live_port(DispatchHandle port) {
    enter();
    int live = port && ports[port % COUNT].handle == port;
    leave();
    return live;
}

typedef u32 (*BindSocket)(DispatchHandle, DispatchHandle, uintptr_t);

__declspec(dllexport) int WxeSocketPacket(DispatchHandle port, u32 bytes, uintptr_t key,
                                         uintptr_t ov, u32 error) {
    return post_packet(port, bytes, key, ov, error);
}

DispatchHandle WIN(CreateIoCompletionPort, 16)
CreateIoCompletionPort(DispatchHandle file, DispatchHandle existing, uintptr_t key, u32 concurrency) {
    // As on PE32+, this port does not impose a worker concurrency limit.
    (void)concurrency;
    if (file == UINTPTR_MAX) return new_port(existing);
    BindSocket bind = NULL;
    if ((file >> 24) == 0x4e) {
        bind = (BindSocket)socket_provider("WxeBindCompletionPort");
        if (!bind) return fail(6);
    } else if (!named_pipe(file) && (file >= 0x4e000000u || GetFileType(file) == 3)) {
        return fail(50);
    }
    DispatchHandle port = existing ? existing : new_port(0);
    if (!port) return 0;
    uintptr_t binding[2] = {port, key};
    enter();
    u32 error = 6;
    if (ports[port % COUNT].handle == port)
        error = bind ? bind(file, port, key) : WxeDescriptor(file, 3, (uintptr_t)binding);
    leave();
    if (!error) return port;
    if (!existing) close_port(port);
    return fail(error);
}

// Regular files finish inline, as in win32/pipes.c. Capture the association
// before issuing I/O. Only read InternalHigh after the service has validated
// and completed OVERLAPPED. A tagged event suppresses the packet.
static int transfer(DispatchHandle file, void *data, u32 bytes, u32 *count, void *overlapped, int write) {
    uintptr_t binding[2] = {0};
    int pipe = overlapped && named_pipe(file);
    int attached = overlapped && (pipe || file < 0x4e000000u) &&
                   WxeDescriptor(file, 4, (uintptr_t)binding) == 0;
    if (pipe) {
        uintptr_t ticket = WxeNamedPipe(8, file, 0, NULL);
        if (ticket)
            return submit_pipe_transfer(file, ticket, binding, data, bytes, overlapped, count, write);
    }
    int ok = write ? WxeWriteFile(file, data, bytes, count, overlapped)
                   : WxeReadFile(file, data, bytes, count, overlapped);
    if (ok && attached && binding[0]) {
        const uintptr_t *op = overlapped;
        if (!(op[3] & 1)) PostQueuedCompletionStatus(binding[0], (u32)op[1], binding[1], (uintptr_t)op);
    }
    return ok;
}

int WIN(ReadFile, 20) ReadFile(DispatchHandle file, void *data, u32 bytes, u32 *count, void *overlapped) {
    if (overlapped) return transfer(file, data, bytes, count, overlapped, 0);
    u32 actual = 0;
    if (count) *count = 0;
    if (!WxeReadFile(file, data, bytes, &actual, NULL)) return 0;
    if (bytes && !actual && GetFileType(file) == 3) return fail(109);
    if (count) *count = actual;
    return 1;
}

int WIN(WriteFile, 20) WriteFile(DispatchHandle file, const void *data, u32 bytes, u32 *count, void *overlapped) {
    return transfer(file, (void *)data, bytes, count, overlapped, 1);
}


void end_pipe_requests(uintptr_t file) {
    if (named_pipe(file)) wxe_end_reads(file);
}

// The provider validates both the slot and the generation. Passing no
// new mode bits only checks whether this is a live socket.
int WIN(SetFileCompletionNotificationModes, 8)
SetFileCompletionNotificationModes(DispatchHandle file, uint8_t modes) {
    if (modes & ~3u) return fail(87);
    if ((file >> 24) != 0x4e) return fail(50);
    typedef u32 (*SetModes)(uintptr_t, u32);
    SetModes set = (SetModes)socket_provider("WxeSocketCompletionModes");
    u32 error = set ? set(file, modes) : 6;
    return error ? fail(error) : 1;
}
