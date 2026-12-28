// SPDX-License-Identifier: MIT
// Guest-only named pipe. Connect, read and cancel on an IOCP-bound server.
#include <stdint.h>
typedef uintptr_t Handle;
typedef uint32_t U32;
typedef struct { uintptr_t status, bytes, offset; Handle event; } Overlapped;
_Static_assert(sizeof(Overlapped) == 32, "Win64 OVERLAPPED");

#define I __declspec(dllimport)
I Handle CreateNamedPipeW(const uint16_t *, U32, U32, U32, U32, U32, U32, void *);
I int ConnectNamedPipe(Handle, Overlapped *);
I int DisconnectNamedPipe(Handle);
I Handle CreateIoCompletionPort(Handle, Handle, uintptr_t, U32);
I int GetQueuedCompletionStatus(Handle, U32 *, uintptr_t *, Overlapped **, U32);
I Handle CreateEventW(void *, int, int, const uint16_t *);
I U32 WaitForSingleObject(Handle, U32);
I Handle CreateFileW(const uint16_t *, U32, U32, void *, U32, U32, Handle);
I int ReadFile(Handle, void *, U32, U32 *, Overlapped *);
I int WriteFile(Handle, const void *, U32, U32 *, Overlapped *);
I int CancelIoEx(Handle, Overlapped *);
I U32 GetCurrentProcessId(void);
I U32 GetLastError(void);
I int CloseHandle(Handle);
I __declspec(noreturn) void ExitProcess(U32);

#define KEY UINT64_C(0x7abcd00012345678)
enum { TIMEOUT = 258, IO_PENDING = 997, ABORTED = 995 };

static int pending(Overlapped *op) {
    return GetLastError() == IO_PENDING && op->status == 0x103 &&
           WaitForSingleObject(op->event, 0) == TIMEOUT;
}

static int complete(Handle port, Overlapped *op, U32 length, int cancelled) {
    U32 bytes = UINT32_MAX;
    uintptr_t key = 0;
    Overlapped *result = 0;
    int success = GetQueuedCompletionStatus(port, &bytes, &key, &result, 5000);
    if (cancelled ? success || GetLastError() != ABORTED : !success) return 0;
    return result == op && key == KEY && bytes == length &&
           !WaitForSingleObject(op->event, 1000) && op->bytes == length &&
           op->status == (cancelled ? 0xc0000120u : 0);
}

void mainCRTStartup(void) {
    static uint16_t name[] = L"\\\\.\\pipe\\WXE-ARM64-00000000";
    U32 pid = GetCurrentProcessId();
    for (U32 i = 0; i < 8; ++i) {
        name[sizeof(name) / sizeof(*name) - 9 + i] = L"0123456789abcdef"[pid & 15];
        pid >>= 4;
    }
    // PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED, local message mode. Node says
    // \\?\pipe, the client \\.\pipe. Both mean the same pipe.
    name[2] = '?';
    Handle server = CreateNamedPipeW(name, 0x40000003, 14, 1, 4096, 4096, 5000, 0);
    name[2] = '.';
    if (!server || server == UINTPTR_MAX) ExitProcess(61);
    Handle port = CreateIoCompletionPort(server, 0, KEY, 1);
    if (!port) ExitProcess(62);
    Handle event = CreateEventW(0, 1, 1, 0);
    if (!event) ExitProcess(63);
    Overlapped connect = {.event = event};
    if (ConnectNamedPipe(server, &connect) || !pending(&connect)) ExitProcess(64);
    Handle client = CreateFileW(name, 0xc0000000, 0, 0, 3, 0, 0);
    if (!client || client == UINTPTR_MAX) ExitProcess(65);
    if (!complete(port, &connect, 0, 0)) ExitProcess(66);

    // Reusing the signalled event checks that submission resets it.
    Overlapped read = {.event = event};
    U32 n, data = 0;
    if (ReadFile(server, &data, sizeof(data), &n, &read) || !pending(&read))
        ExitProcess(67);
    const U32 message = 0x434f4900;
    if (!WriteFile(client, &message, sizeof(message), &n, 0) || n != sizeof(message))
        ExitProcess(68);
    if (!complete(port, &read, sizeof(message), 0) || data != message) ExitProcess(69);

    Overlapped cancel = {.event = event};
    if (ReadFile(server, &data, sizeof(data), &n, &cancel) || !pending(&cancel))
        ExitProcess(70);
    if (!CancelIoEx(server, &cancel)) ExitProcess(71);
    if (!complete(port, &cancel, 0, 1) || data != message) ExitProcess(72);
    Overlapped *extra = &cancel;
    uintptr_t key;
    if (GetQueuedCompletionStatus(port, &n, &key, &extra, 0) ||
        GetLastError() != TIMEOUT || extra) ExitProcess(73);
    if (!DisconnectNamedPipe(server) || !CloseHandle(client) ||
        !CloseHandle(server) || !CloseHandle(event) || !CloseHandle(port)) ExitProcess(74);
    ExitProcess(42);
}
