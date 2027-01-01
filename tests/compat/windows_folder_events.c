// SPDX-License-Identifier: MIT
// ReadDirectoryChangesW without a completion port: with an event, with a
// routine and as a call that blocks. C:\folderev is made and removed.
// Exit 0, or the line.
#include <stdint.h>
typedef uint32_t U;
typedef uint16_t W;
typedef void *H;
typedef struct { uintptr_t status, bytes; U offset, high; H event; } Overlapped;
typedef struct { U next, action, length; W name[300]; } Change;
#define API(type) __declspec(dllimport) type __stdcall
API(H) CreateFileW(const W *, U, U, void *, U, U, H);
API(int) CloseHandle(H);
API(int) CreateDirectoryW(const W *, void *);
API(int) RemoveDirectoryW(const W *);
API(int) DeleteFileW(const W *);
API(U) GetLastError(void);
API(int) ReadDirectoryChangesW(H, void *, U, int, U, U *, Overlapped *, void *);
API(int) GetOverlappedResult(H, Overlapped *, U *, int);
API(int) CancelIoEx(H, Overlapped *);
API(H) CreateEventW(void *, int, int, const W *);
API(H) CreateThread(void *, uintptr_t, U(__stdcall *)(void *), void *, U, U *);
API(U) WaitForSingleObject(H, U);
API(int) GetExitCodeThread(H, U *);
API(H) CreateIoCompletionPort(H, H, uintptr_t, U);
API(int) GetQueuedCompletionStatus(H, U *, uintptr_t *, Overlapped **, U);
API(void) Sleep(U);
API(U) SleepEx(U, int);
__declspec(dllimport) __declspec(noreturn) void __stdcall ExitProcess(U);
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
#define ROOT L"C:\\folderev"
enum { NAMES = 3, INCOMPLETE = 996, ABORTED = 995 };
#define NONE ((H)~(uintptr_t)0)
static Overlapped op;
static _Alignas(8) union { Change change; char bytes[2048]; } buffer;
static U routine_error = 77, routine_bytes;

static void put(const W *path) {
    H file = CreateFileW(path, 0x40000000, 0, 0, 2, 0, 0);
    CHECK(file != NONE && CloseHandle(file));
}
static int is(U action, const W *name) {
    U i = 0;
    while (i < buffer.change.length / 2 && name[i] && buffer.change.name[i] == name[i]) ++i;
    return buffer.change.action == action && i == buffer.change.length / 2 && !name[i];
}
static H folder(U flags) {
    H h = CreateFileW(ROOT, 1, 7, 0, 3, 0x02000000 | flags, 0);
    CHECK(h != NONE);
    return h;
}
static void __stdcall routine(U error, U bytes, Overlapped *done) {
    CHECK(done == &op);
    routine_error = error;
    routine_bytes = bytes;
}
// Returns the length, or the error with the top bit.
static U __stdcall blocked(void *handle) {
    U bytes = 0;
    int ok = ReadDirectoryChangesW(handle, &buffer, sizeof buffer, 0, NAMES, &bytes, 0, 0);
    return ok ? bytes : GetLastError() | 0x80000000u;
}
static U result(H thread) {
    U code;
    CHECK(!WaitForSingleObject(thread, 5000) && GetExitCodeThread(thread, &code) && CloseHandle(thread));
    return code;
}

void start(void) {
    DeleteFileW(ROOT L"\\one.txt");
    DeleteFileW(ROOT L"\\two.txt");
    CreateDirectoryW(ROOT, 0);
    U bytes = 0;

    // An event
    H h = folder(0x40000000);
    op.event = CreateEventW(0, 1, 1, 0);
    CHECK(op.event && ReadDirectoryChangesW(h, &buffer, sizeof buffer, 0, NAMES, 0, &op, 0));
    CHECK(WaitForSingleObject(op.event, 300) == 258);
    CHECK(!GetOverlappedResult(h, &op, &bytes, 0) && GetLastError() == INCOMPLETE);
    put(ROOT L"\\one.txt");
    CHECK(!WaitForSingleObject(op.event, 5000));
    CHECK(GetOverlappedResult(h, &op, &bytes, 0) && bytes >= 26 && is(1, L"one.txt"));

    // What happens before the next call belongs to it.
    put(ROOT L"\\two.txt");
    CHECK(ReadDirectoryChangesW(h, &buffer, sizeof buffer, 0, NAMES, 0, &op, 0));
    CHECK(GetOverlappedResult(h, &op, &bytes, 1) && bytes >= 26 && is(1, L"two.txt"));

    // No event: the folder itself is waited for.
    H event = op.event;
    op.event = 0;
    CHECK(ReadDirectoryChangesW(h, &buffer, sizeof buffer, 0, NAMES, 0, &op, 0));
    CHECK(DeleteFileW(ROOT L"\\two.txt"));
    CHECK(GetOverlappedResult(h, &op, &bytes, 1) && is(2, L"two.txt"));

    op.event = event;
    CHECK(ReadDirectoryChangesW(h, &buffer, sizeof buffer, 0, NAMES, 0, &op, 0));
    CHECK(CancelIoEx(h, &op) && !WaitForSingleObject(event, 5000));
    CHECK(!GetOverlappedResult(h, &op, &bytes, 1) && GetLastError() == ABORTED);

    // A routine, which runs only in an alertable wait
    op.event = (H)(uintptr_t)1234; // belongs to the program
    CHECK(ReadDirectoryChangesW(h, &buffer, sizeof buffer, 0, NAMES, 0, &op, routine));
    put(ROOT L"\\two.txt");
    Sleep(500);
    CHECK(routine_error == 77 && SleepEx(5000, 1) == 0xc0 && !routine_error && routine_bytes >= 26 && is(1, L"two.txt"));
    CHECK(CloseHandle(h));

    // Calls that block, on a handle for overlapped calls and on another one
    for (U flags = 0;; flags = 0x40000000) {
        h = folder(flags);
        H thread = CreateThread(0, 0, blocked, h, 0, 0);
        CHECK(thread && WaitForSingleObject(thread, 300) == 258 && DeleteFileW(ROOT L"\\two.txt"));
        CHECK(result(thread) < 2048 && is(2, L"two.txt"));
        thread = CreateThread(0, 0, blocked, h, 0, 0);
        CHECK(thread && WaitForSingleObject(thread, 300) == 258 && CancelIoEx(h, 0));
        CHECK(result(thread) == (ABORTED | 0x80000000u) && CloseHandle(h));
        put(ROOT L"\\two.txt");
        if (flags) break;
    }

    // A call that blocks reports nothing at the port of its folder.
    h = folder(0x40000000);
    H port = CreateIoCompletionPort(h, 0, 7, 1);
    CHECK(port);
    H thread = CreateThread(0, 0, blocked, h, 0, 0);
    CHECK(thread && WaitForSingleObject(thread, 300) == 258 && DeleteFileW(ROOT L"\\two.txt"));
    CHECK(result(thread) < 2048 && is(2, L"two.txt"));
    uintptr_t key;
    Overlapped *done = &op;
    CHECK(!GetQueuedCompletionStatus(port, &bytes, &key, &done, 300) && !done && GetLastError() == 258);
    CHECK(CloseHandle(h) && CloseHandle(port));
    put(ROOT L"\\two.txt");

    CHECK(DeleteFileW(ROOT L"\\one.txt") && DeleteFileW(ROOT L"\\two.txt") && RemoveDirectoryW(ROOT));
    ExitProcess(0);
}
