// SPDX-License-Identifier: MIT
// Directory change records, completion key, event and cancellation on ARM64.
#include <stdint.h>

typedef uintptr_t Handle;
typedef uint32_t U32;
typedef uint16_t W;
typedef struct { uintptr_t status, bytes, offset, event; } Overlapped;
_Static_assert(sizeof(Overlapped) == 32, "Win64 OVERLAPPED");
#define I __declspec(dllimport)
I Handle CreateFileW(const W *, U32, U32, void *, U32, U32, Handle);
I int DeleteFileW(const W *);
I int CreateDirectoryW(const W *, void *);
I int RemoveDirectoryW(const W *);
I U32 GetCurrentProcessId(void);
I Handle CreateEventW(void *, int, int, const W *);
I U32 WaitForSingleObject(Handle, U32);
I Handle CreateIoCompletionPort(Handle, Handle, uintptr_t, U32);
I int GetQueuedCompletionStatus(Handle, U32 *, uintptr_t *, Overlapped **, U32);
I int ReadDirectoryChangesW(Handle, void *, U32, int, U32, U32 *, Overlapped *, void *);
I int CancelIoEx(Handle, Overlapped *);
I int CancelIo(Handle);
I U32 GetLastError(void);
I int CloseHandle(Handle);
I __declspec(noreturn) void ExitProcess(U32);

#define KEY UINT64_C(0xb3476789abcdef01)
static W dir[] = L"C:\\test\\watch-00000000";
static W file[] = L"C:\\test\\watch-00000000\\test";
static Handle handle, port;
static Overlapped op;
static U32 buf[128];
static int created;

static int start(void) {
    return ReadDirectoryChangesW(handle, buf, sizeof buf, 1, 1, 0, &op, 0) &&
           op.status == 0x103 && !op.bytes && WaitForSingleObject(op.event, 0) == 258;
}

// Zero action means an ERROR_OPERATION_ABORTED completion.
static int receive(U32 action) {
    U32 bytes = ~0u;
    uintptr_t key = 0;
    Overlapped *which = 0;
    int ok = GetQueuedCompletionStatus(port, &bytes, &key, &which, 4000);
    U32 error = GetLastError();
    if (key != KEY || which != &op || op.bytes != bytes || WaitForSingleObject(op.event, 0))
        return 0;
    if (!action) return !ok && error == 995 && !bytes && op.status == 0xc0000120u;
    return ok && !op.status && bytes == 20 && !buf[0] && buf[1] == action && buf[2] == 8 &&
           buf[3] == 0x00650074 && buf[4] == 0x00740073;
}

static U32 exercise(void) {
    handle = CreateFileW(dir, 1, 7, 0, 3, 0x42000000, 0); // BACKUP_SEMANTICS | OVERLAPPED
    if (handle == UINTPTR_MAX) return 62;
    port = CreateIoCompletionPort(handle, 0, KEY, 0);
    op.event = CreateEventW(0, 1, 1, 0);
    if (!port || !op.event) return 63;
    if (!start()) return 64;
    Handle f = CreateFileW(file, 0x40000000, 1, 0, 1, 0, 0);
    if (f == UINTPTR_MAX) return 65;
    created = 1;
    if (!CloseHandle(f) || !receive(1)) return 66;
    if (!start() || !DeleteFileW(file)) return 67;
    created = 0;
    if (!receive(2)) return 68;
    if (!start() || !CancelIoEx(handle, &op) || !receive(0)) return 69;
    if (CancelIoEx(handle, &op) || GetLastError() != 1168) return 70;
    if (!start() || !CancelIo(handle) || !receive(0)) return 71;
    if (!start() || !CloseHandle(handle)) return 72;
    handle = UINTPTR_MAX;
    return receive(0) ? 42 : 73;
}

void mainCRTStartup(void) {
    U32 pid = GetCurrentProcessId();
    for (unsigned i = sizeof("C:\\test\\watch-") - 1; i < sizeof dir / 2 - 1; ++i) {
        dir[i] = file[i] = L"0123456789abcdef"[pid & 15];
        pid >>= 4;
    }
    if (!CreateDirectoryW(dir, 0)) ExitProcess(61);
    U32 code = exercise();
    if (handle != UINTPTR_MAX) CloseHandle(handle);
    if (port) CloseHandle(port);
    if (op.event) CloseHandle(op.event);
    if (created) DeleteFileW(file);
    if (!RemoveDirectoryW(dir) && code == 42) code = 74;
    ExitProcess(code);
}
