// SPDX-License-Identifier: MIT
// Both ABIs use native anonymous pipes. Validate handles before converting
// them to 32-bit file descriptors, including on the private fcntl path.
#include "dispatcher.h"

typedef struct {
    u32 length;
    void *descriptor;
    int inherit;
} SecurityAttributes;
_Static_assert(sizeof(SecurityAttributes) == (sizeof(void *) == 4 ? 12 : 24), "SECURITY_ATTRIBUTES");
#ifdef _M_IX86
#define WxePipe(fds, flags) wxe_call(0x2a3, U(fds), flags, 0, 0)
#define WxeDescriptor(fd, op, flags) wxe_call(0x2a4, fd, op, flags, 0)
#define WxePeek(fd, buffer, length) wxe_call(0x2a6, fd, U(buffer), length, 0)
#else
DISPATCH_IMPORT u32 WxeDescriptor(uintptr_t, u32, uintptr_t);
int PostQueuedCompletionStatus(DispatchHandle, u32, uintptr_t, uintptr_t);
DISPATCH_IMPORT u32 WxePipe(u32 *, u32);
DISPATCH_IMPORT u32 WxePeek(u32, void *, u32);
DISPATCH_IMPORT u32 GetFileType(uintptr_t);
DISPATCH_IMPORT int WxeReadFile(uintptr_t, void *, u32, u32 *, void *);

DISPATCH_IMPORT int WxeWriteFile(uintptr_t, const void *, u32, u32 *, void *);

DISPATCH_IMPORT uintptr_t WxeNamedPipe(u32, uintptr_t, uintptr_t, const void *);
int submit_pipe_read(uintptr_t, uintptr_t, const uintptr_t *, void *, u32, uintptr_t *, u32 *);
int submit_pipe_connection(uintptr_t, uintptr_t, uintptr_t, const uintptr_t *, uintptr_t *);

// Regular Win64 file transfers complete inline. Publish a packet only after
// the kernel has validated OVERLAPPED and made InternalHigh visible.
static int transfer(uintptr_t h, void *data, u32 len, u32 *count, void *overlap, int write) {
    uintptr_t binding[2];
    int attached = !WxeDescriptor(h, 4, (uintptr_t)binding);
    if (attached && !write && GetFileType(h) == 3) {
        uintptr_t ticket = WxeNamedPipe(8, h, 0, NULL);
        if (!ticket) return 0;
        return submit_pipe_read(h, ticket, binding, data, len, overlap, count);
    }
    int ok = write ? WxeWriteFile(h, data, len, count, overlap)
                   : WxeReadFile(h, data, len, count, overlap);
    if (ok && attached) {
        const uintptr_t *op = overlap;
        // WXE event handles are dense and may legitimately be odd.
        PostQueuedCompletionStatus(binding[0], (u32)op[1], binding[1], (uintptr_t)op);
    }
    return ok;
}

WIN(WxeDispatchWrite, 20) int WxeDispatchWrite(uintptr_t h, const void *data, u32 len, u32 *n, void *ov) {
    if (!ov)
        return WxeWriteFile(h, data, len, n, NULL);
    return transfer(h, (void *)data, len, n, ov, 1);
}

// Preserve successful zero-byte reads for regular files. An empty
// synchronous read on a pipe with no writers is ERROR_BROKEN_PIPE.
WIN(WxeDispatchRead, 20) int WxeDispatchRead(uintptr_t h, void *data, u32 bytes, u32 *read, void *overlap) {
    if (read)
        *read = 0;
    if (overlap)
        return transfer(h, data, bytes, read, overlap, 0);
    if (!data && bytes) {
        SetLastError(87);
        return 0;
    }
    u32 actual = 0;
    if (!WxeReadFile(h, data, bytes, &actual, NULL))
        return 0; // Preserve the specific file error, including lock conflicts.
    if (bytes && !actual && GetFileType(h) == 3) {
        SetLastError(109);
        return 0;
    }
    if (read)
        *read = actual;
    return 1;
}
#endif

int WIN(CreatePipe, 16) CreatePipe(uintptr_t *read, uintptr_t *write, const SecurityAttributes *attrs, u32 hint) {
    (void)hint; // Anonymous pipes have a kernel-managed capacity.
    if (!read || !write || read == write) {
        SetLastError(87);
        return 0;
    }
    if (attrs && attrs->descriptor) {
        SetLastError(50);
        return 0;
    }
    u32 fds[2];
    if (WxePipe(fds, attrs && attrs->inherit ? 0 : 0x10)) {
        SetLastError(8);
        return 0;
    }
    *read = fds[0];
    *write = fds[1];
    return 1;
}
int WIN(GetHandleInformation, 8) GetHandleInformation(uintptr_t h, u32 *flags) {
    if (!flags) {
        SetLastError(87);
        return 0;
    }
    u32 value = WxeDescriptor(h, 1, 0);
    if (value > 1) {
        SetLastError(6);
        return 0;
    }
    *flags = value ^ 1;
    return 1;
}
int WIN(SetHandleInformation, 12) SetHandleInformation(uintptr_t h, u32 mask, u32 flags) {
    if (mask & ~1u) {
        SetLastError(50);
        return 0;
    }
    if (!mask)
        return GetHandleInformation(h, &flags);
    if (WxeDescriptor(h, 2, (flags & 1) ^ 1)) {
        SetLastError(6);
        return 0;
    }
    return 1;
}

// Anonymous pipes carry bytes, so nothing is left of a message there.
// The available count includes the copied prefix.
int WIN(PeekNamedPipe, 24)
    PeekNamedPipe(uintptr_t handle, void *buf, u32 capacity, u32 *copied, u32 *available, u32 *left) {
    if (copied)
        *copied = 0;
    if (available)
        *available = 0;
    if (left)
        *left = 0;
#ifndef _M_IX86
    if (WxeNamedPipe(15, handle, 0, NULL)) {
        uintptr_t to[2] = {(uintptr_t)buf, buf ? capacity : 0};
        u32 seen[3];
        if (!WxeNamedPipe(14, handle, (uintptr_t)to, seen)) return 0;
        if (copied) *copied = seen[0];
        if (available) *available = seen[1];
        if (left) *left = seen[2];
        return 1;
    }
#endif
    u32 count = handle > UINT32_MAX ? UINT32_MAX : WxePeek((u32)handle, buf, buf ? capacity : 0);
    if ((int)count < 0) {
        SetLastError(count == UINT32_MAX - 1 ? 109 : 6);
        return 0;
    }
    if (available)
        *available = count;
    if (copied && buf)
        *copied = count < capacity ? count : capacity;
    return 1;
}

#ifndef _M_IX86
DISPATCH_IMPORT uintptr_t CreateThread(const u32 *, uintptr_t, u32 (*)(void *), void *, u32, u32 *);
DISPATCH_IMPORT int SetEvent(uintptr_t);
DISPATCH_IMPORT int ResetEvent(uintptr_t);
DISPATCH_IMPORT u32 GetLastError(void);
extern void *malloc(size_t);
extern void free(void *);

uintptr_t WIN(CreateNamedPipeW, 32) CreateNamedPipeW(const u16 *name, u32 open, u32 mode,
    u32 count, u32 out, u32 in, u32 timeout, const SecurityAttributes *attrs) {
    u32 options[] = {open, mode, count, out, in, timeout};
    uintptr_t h = WxeNamedPipe(0, (uintptr_t)name, (uintptr_t)options, attrs);
    return h ? h : UINTPTR_MAX;
}

// Keep the OVERLAPPED pointer in the server process only. The kernel ticket
// distinguishes pending requests even if the caller reuses the handle slot.
static int wait_connection(uintptr_t server, uintptr_t request) {
    while (!WxeNamedPipe(2, server, request, NULL)) {
        if (GetLastError() != 997) return 0;
        Sleep(5);
    }
    return 1;
}

int WIN(ConnectNamedPipe, 8) ConnectNamedPipe(uintptr_t server, uintptr_t *overlap) {
    uintptr_t request = WxeNamedPipe(1, server, 0, NULL);
    if (!request) return 0;
    uintptr_t ticket = overlap ? WxeNamedPipe(8, server, 0, NULL) : 0;
    if (!ticket) {
        // A synchronous pipe waits here, with or without the structure.
        int ok = wait_connection(server, request);
        if (overlap) {
            overlap[1] = 0;
            overlap[0] = ok ? 0 : 0xc0000120u;
            if (overlap[3] & ~(uintptr_t)1) SetEvent(overlap[3] & ~(uintptr_t)1);
        }
        return ok;
    }
    uintptr_t binding[2];
    int attached = !WxeDescriptor(server, 4, (uintptr_t)binding);
    int ok = submit_pipe_connection(server, ticket, request, attached ? binding : NULL, overlap);
    if (GetLastError() != 997) {
        u32 error = GetLastError();
        WxeNamedPipe(7, server, request, NULL);
        SetLastError(error);
    }
    return ok;
}

int WIN(DisconnectNamedPipe, 4) DisconnectNamedPipe(uintptr_t server) {
    return !!WxeNamedPipe(3, server, 0, NULL);
}

int WIN(WaitNamedPipeW, 8) WaitNamedPipeW(const u16 *name, u32 ms) {
    return !!WxeNamedPipe(4, (uintptr_t)name, ms, NULL);
}

static int pipe_pid(u32 op, uintptr_t handle, u32 *out) {
    if (!out) {
        SetLastError(87);
        return 0;
    }
    u32 pid = WxeNamedPipe(op, handle, 0, NULL);
    if (!pid) return 0;
    *out = pid;
    return 1;
}
int WIN(GetNamedPipeServerProcessId, 8) GetNamedPipeServerProcessId(uintptr_t h, u32 *out) {
    return pipe_pid(5, h, out);
}
int WIN(GetNamedPipeClientProcessId, 8) GetNamedPipeClientProcessId(uintptr_t h, u32 *out) {
    return pipe_pid(6, h, out);
}

int WIN(SetNamedPipeHandleState, 16)
SetNamedPipeHandleState(uintptr_t h, const u32 *mode, const u32 *collect, const u32 *timeout) {
    if (collect || timeout) { // Only for clients of a remote pipe.
        SetLastError(87);
        return 0;
    }
    return !mode || WxeNamedPipe(10, h, *mode, NULL);
}
int WIN(GetNamedPipeInfo, 20) GetNamedPipeInfo(uintptr_t h, u32 *flags, u32 *out, u32 *in, u32 *limit) {
    u32 info[6];
    if (!WxeNamedPipe(11, h, (uintptr_t)info, NULL)) return 0;
    if (flags) *flags = info[0];
    if (out) *out = info[1];
    if (in) *in = info[2];
    if (limit) *limit = info[3];
    return 1;
}
int WIN(GetNamedPipeHandleStateW, 28)
GetNamedPipeHandleStateW(uintptr_t h, u32 *state, u32 *count, u32 *collect, u32 *timeout, u16 *user, u32 chars) {
    u32 info[6];
    (void)chars;
    if (collect || timeout || user) {
        SetLastError(user ? 50 : 87);
        return 0;
    }
    if (!WxeNamedPipe(11, h, (uintptr_t)info, NULL)) return 0;
    if (state) *state = info[4];
    if (count) *count = info[5];
    return 1;
}
// One request and its reply on a pipe that reads messages.
int WIN(TransactNamedPipe, 28)
TransactNamedPipe(uintptr_t h, const void *in, u32 in_bytes, void *out, u32 out_bytes, u32 *read, void *overlap) {
    if (read) *read = 0;
    if (overlap) {
        SetLastError(50);
        return 0;
    }
    uint64_t request[] = {(uintptr_t)in, in_bytes, (uintptr_t)out, out_bytes};
    uintptr_t result = WxeNamedPipe(12, h, (uintptr_t)request, NULL);
    if (!result) return 0;
    if (read) *read = (u32)result;
    if (result >> 33 & 1) {
        SetLastError(234); // ERROR_MORE_DATA
        return 0;
    }
    return 1;
}
#endif
