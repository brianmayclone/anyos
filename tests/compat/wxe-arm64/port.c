// SPDX-License-Identifier: MIT
// Native ARM64 completion-port ABI, including 64-bit keys and disk offsets.
#include <stddef.h>
#include <stdint.h>

typedef void *Handle;
typedef uint32_t U32;
typedef struct {
    uintptr_t status, transferred;
    U32 offset, offset_high;
    Handle event;
} Overlapped;
typedef struct {
    uintptr_t key;
    Overlapped *op;
    uintptr_t status;
    U32 bytes;
} Entry;
_Static_assert(sizeof(Overlapped) == 32 && offsetof(Overlapped, event) == 24 &&
               sizeof(Entry) == 32 && offsetof(Entry, bytes) == 24, "Win64 IOCP ABI");

#define I __declspec(dllimport)
I Handle CreateIoCompletionPort(Handle, Handle, uintptr_t, U32);
I int PostQueuedCompletionStatus(Handle, U32, uintptr_t, Overlapped *);
I int GetQueuedCompletionStatus(Handle, U32 *, uintptr_t *, Overlapped **, U32);
I int GetQueuedCompletionStatusEx(Handle, Entry *, U32, U32 *, U32, int);
I Handle CreateFileW(const uint16_t *, U32, U32, void *, U32, U32, Handle);
I int DeleteFileW(const uint16_t *);
I int ReadFile(Handle, void *, U32, U32 *, Overlapped *);
I int WriteFile(Handle, const void *, U32, U32 *, Overlapped *);
typedef void (*Completion)(U32, U32, Overlapped *);
I int ReadFileEx(Handle, void *, U32, Overlapped *, Completion);
I int WriteFileEx(Handle, const void *, U32, Overlapped *, Completion);
I int GetFileSizeEx(Handle, int64_t *);
I U32 GetCurrentThreadId(void);
I U32 SleepEx(U32, int);
I U32 WaitForSingleObjectEx(Handle, U32, int);
I U32 WaitForMultipleObjectsEx(U32, const Handle *, int, U32, int);
I Handle CreateEventW(void *, int, int, const uint16_t *);
I U32 GetCurrentProcessId(void);
I U32 GetLastError(void);
I int CloseHandle(Handle);
I __declspec(noreturn) void ExitProcess(U32);

#define KEY UINT64_C(0x456789abcdeffedc)
enum { WAIT_TIMEOUT = 258, IO_PENDING = 997 };

static int empty(Handle port) {
    U32 bytes;
    uintptr_t key;
    Overlapped *op = (Overlapped *)1;
    return !GetQueuedCompletionStatus(port, &bytes, &key, &op, 0) &&
           GetLastError() == WAIT_TIMEOUT && !op;
}

static void packets(Handle port) {
    Overlapped first, last;
    Entry batch[2];
    U32 bytes, count = 99;
    if (!empty(port) || GetQueuedCompletionStatusEx(port, batch, 2, &count, 5, 0) ||
        GetLastError() != WAIT_TIMEOUT || count) ExitProcess(62);
    if (!PostQueuedCompletionStatus(port, 7, KEY, &first) ||
        !PostQueuedCompletionStatus(port, 0, 0, 0) ||
        !PostQueuedCompletionStatus(port, 13, KEY + 1, &last)) ExitProcess(63);
    if (!GetQueuedCompletionStatusEx(port, batch, 2, &count, 0, 0) || count != 2 ||
        batch[0].key != KEY || batch[0].op != &first || batch[0].bytes != 7 ||
        batch[1].key || batch[1].op || batch[1].bytes) ExitProcess(64);
    uintptr_t key;
    Overlapped *op;
    if (!GetQueuedCompletionStatus(port, &bytes, &key, &op, 0) ||
        key != KEY + 1 || op != &last || bytes != 13 || !empty(port)) ExitProcess(65);
}

static U32 owner, completed;
static Overlapped ops[5];
static void complete(U32 error, U32 bytes, Overlapped *op) {
    if (error || bytes != 3 || completed >= 5 || op != ops + completed ||
        op->status || op->transferred != bytes || owner != GetCurrentThreadId()) ExitProcess(80);
    ++completed;
}

static void extended(Handle file, Handle port) {
    owner = GetCurrentThreadId();
    Handle event = CreateEventW(NULL, 1, 0, NULL);
    if (!event) ExitProcess(81);
    char data[3] = {0};
    for (U32 i = 0; i < 5; ++i) {
        ops[i].offset = 7;
        ops[i].event = event; // Application data, never signalled by the Ex calls.
    }
    if (ReadFileEx(file, data, 3, NULL, complete) || GetLastError() != 87 ||
        WriteFileEx(file, "abc", 3, &ops[0], NULL) || GetLastError() != 87) ExitProcess(82);
    if (!WriteFileEx(file, "abc", 3, &ops[0], complete) ||
        !ReadFileEx(file, data, 3, &ops[1], complete)) ExitProcess(83);
    int64_t size;
    if (!GetFileSizeEx(file, &size) || size != 10) ExitProcess(90);
    if (WaitForMultipleObjectsEx(0, &event, 0, 0, 1) != UINT32_MAX ||
        GetLastError() != 87 || completed) ExitProcess(91);
    if (SleepEx(0, 0) || completed || WaitForSingleObjectEx(event, 0, 0) != WAIT_TIMEOUT)
        ExitProcess(84);
    if (SleepEx(0, 1) != 0xc0 || completed != 2 || SleepEx(0, 1) ||
        data[0] != 'a' || data[1] != 'b' || data[2] != 'c') ExitProcess(85);
    if (!ReadFileEx(file, data, 3, &ops[2], complete) ||
        WaitForSingleObjectEx(event, 100, 1) != 0xc0 || completed != 3) ExitProcess(86);
    if (!ReadFileEx(file, data, 3, &ops[3], complete) ||
        WaitForMultipleObjectsEx(1, &event, 0, 100, 1) != 0xc0 || completed != 4) ExitProcess(87);
    Entry entry;
    U32 removed = 1;
    if (!ReadFileEx(file, data, 3, &ops[4], complete) ||
        GetQueuedCompletionStatusEx(port, &entry, 1, &removed, 100, 1) ||
        GetLastError() != 0xc0 || removed || completed != 5 || !empty(port)) ExitProcess(88);
    if (WaitForSingleObjectEx(event, 0, 1) != WAIT_TIMEOUT || !CloseHandle(event)) ExitProcess(89);
}

static U32 transfer(Handle port, Handle file) {
    static const unsigned char message[] = "123ARM64\0port\r\nend";
    static unsigned char data[11];
    static Overlapped write_op, read_op;
    if (CreateIoCompletionPort(file, port, KEY, 0) != port) return 67;
    U32 bytes = 0;
    if (!WriteFile(file, message, sizeof(message), &bytes, &write_op) &&
        GetLastError() != IO_PENDING) return 68;
    uintptr_t key;
    Overlapped *op;
    if (!GetQueuedCompletionStatus(port, &bytes, &key, &op, 5000) ||
        op != &write_op || key != KEY || bytes != sizeof(message) ||
        write_op.status || write_op.transferred != bytes) return 69;

    // Read a slice, so accidentally using the file cursor or offset zero fails.
    read_op.offset = 3;
    bytes = 0;
    if (!ReadFile(file, data, sizeof(data), &bytes, &read_op) &&
        GetLastError() != IO_PENDING) return 70;
    Entry entry;
    U32 count;
    if (!GetQueuedCompletionStatusEx(port, &entry, 1, &count, 5000, 0) ||
        count != 1 || entry.op != &read_op || entry.key != KEY || entry.status ||
        entry.bytes != sizeof(data) || read_op.status || read_op.transferred != sizeof(data))
        return 71;
    for (U32 i = 0; i < sizeof(data); ++i)
        if (data[i] != message[3 + i]) return 72;
    return empty(port) ? 42 : 73;
}

void mainCRTStartup(void) {
    Handle port = CreateIoCompletionPort((Handle)-1, 0, 0, 1);
    if (!port) ExitProcess(61);
    packets(port);
    static uint16_t path[] = L"C:\\test\\port-00000000.tmp";
    U32 pid = GetCurrentProcessId();
    for (U32 i = 0; i < 8; ++i) {
        path[sizeof("C:\\test\\port-") - 1 + i] = L"0123456789abcdef"[pid & 15];
        pid >>= 4;
    }
    // CREATE_NEW and FILE_FLAG_OVERLAPPED. Never overwrite an existing file.
    Handle file = CreateFileW(path, 0xc0000000, 0, 0, 1, 0x40000080, 0);
    if (!file || file == (Handle)-1) ExitProcess(66);
    extended(file, port);
    U32 status = transfer(port, file);
    int closed = CloseHandle(file);
    if (!DeleteFileW(path) || !closed || !CloseHandle(port)) ExitProcess(74);
    ExitProcess(status);
}
