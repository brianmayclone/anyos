// SPDX-License-Identifier: MIT
// What .NET does with an open directory: list its entries with
// NtQueryDirectoryFile and wait for changes at a completion port. Works in
// C:\opendir. Exit code 0, or the failed line.
#include <stdint.h>
typedef unsigned U;
typedef unsigned short W;
typedef uintptr_t H;
typedef struct { uintptr_t status, bytes; U offset[2]; H event; } Overlapped;
typedef struct { uintptr_t status, information; } Io;
typedef struct { U next, index; int64_t times[4], size, allocated; U attributes, length, ea; W name[1]; } Full;
_Static_assert(__builtin_offsetof(Full, name) == 68, "FILE_FULL_DIR_INFORMATION");
typedef struct { U next, action, length; W name[62]; } Change;
#define API(t) __declspec(dllimport) t __stdcall
API(H) CreateFileW(const W *, U, U, void *, U, U, H);
API(int) CloseHandle(H);
API(int) CreateDirectoryW(const W *, void *);
API(int) RemoveDirectoryW(const W *);
API(int) DeleteFileW(const W *);
API(U) GetLastError(void);
API(H) CreateIoCompletionPort(H, H, uintptr_t, U);
API(int) GetQueuedCompletionStatus(H, U *, uintptr_t *, Overlapped **, U);
API(int) ReadDirectoryChangesW(H, void *, U, int, U, U *, Overlapped *, void *);
API(int) CancelIoEx(H, Overlapped *);
API(H) CreateThread(void *, uintptr_t, U(__stdcall *)(void *), void *, U, U *);
API(U) WaitForSingleObject(H, U);
API(int) GetExitCodeThread(H, U *);
API(void) Sleep(U);
API(int) GetFileInformationByHandleEx(H, U, void *, U);
API(U) NtQueryDirectoryFile(H, H, void *, void *, Io *, void *, U, U, uint8_t, void *, uint8_t);
__declspec(dllimport) __declspec(noreturn) void __stdcall ExitProcess(U);
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
#define ROOT L"C:\\opendir"
enum { FULL = 2, NAMES = 3, ENDED = 995 };
static const H NONE = ~(H)0;
static H port;
static Overlapped op;
static _Alignas(8) union { Full full; Change change; char bytes[2048]; } buffer;

static void put(const W *path) {
    H file = CreateFileW(path, 0x40000000, 0, 0, 2, 0, 0);
    CHECK(file != NONE && CloseHandle(file));
}
static int same(const W *a, const W *b, U units) {
    U i = 0;
    while (i < units && b[i] && a[i] == b[i]) ++i;
    return i == units && !b[i];
}
// The next packet: 0 or its error
static U take(U *bytes) {
    uintptr_t key = 0;
    Overlapped *done = 0;
    int ok = GetQueuedCompletionStatus(port, bytes, &key, &done, 5000);
    U error = ok ? 0 : GetLastError();
    CHECK(done == &op && key == 77);
    return error;
}
static U __stdcall consumer(void *arg) {
    U bytes = 0;
    (void)arg;
    CHECK(!take(&bytes));
    return bytes;
}
static void watch(H folder, int below) {
    CHECK(ReadDirectoryChangesW(folder, &buffer, sizeof buffer, below, NAMES, 0, &op, 0));
    CHECK(op.status == 0x103);
}

void start(void) {
    DeleteFileW(ROOT L"\\one.txt");
    DeleteFileW(ROOT L"\\two.txt");
    DeleteFileW(ROOT L"\\sub\\deep.txt");
    CreateDirectoryW(ROOT, 0);
    CreateDirectoryW(ROOT L"\\sub", 0);
    put(ROOT L"\\one.txt");
    // List directory, shared, with FILE_FLAG_BACKUP_SEMANTICS and OVERLAPPED
    H folder = CreateFileW(ROOT, 1, 7, 0, 3, 0x42000000, 0);
    CHECK(folder != NONE);

    Io io;
    U found = 0, status;
    int first = 1;
    while (!(status = NtQueryDirectoryFile(folder, 0, 0, 0, &io, &buffer, sizeof buffer, FULL, 0, 0, (uint8_t)first))) {
        CHECK(io.information >= 70);
        for (Full *entry = &buffer.full;; entry = (Full *)((char *)entry + entry->next)) {
            if (same(entry->name, L"one.txt", entry->length / 2)) found |= entry->attributes & 16 ? 8 : 1;
            if (same(entry->name, L"sub", entry->length / 2)) found |= entry->attributes & 16 ? 2 : 8;
            if (!entry->next) break;
        }
        first = 0;
    }
    CHECK(status == 0x80000006 && found == 3);
    CHECK(GetFileInformationByHandleEx(folder, 15, &buffer, sizeof buffer)); // FileFullDirectoryRestartInfo
    CHECK(buffer.full.name[0] == '.' && !GetFileInformationByHandleEx(folder, 14, &buffer, sizeof buffer));
    CHECK(GetLastError() == 18);

    // The consumer sleeps before anybody asks for a change.
    port = CreateIoCompletionPort(NONE, 0, 0, 0);
    CHECK(port && CreateIoCompletionPort(folder, port, 77, 0) == port);
    H thread = CreateThread(0, 0, consumer, 0, 0, 0);
    CHECK(thread);
    Sleep(200);
    watch(folder, 0);
    put(ROOT L"\\two.txt");
    CHECK(!WaitForSingleObject(thread, 5000));
    U bytes = 0;
    CHECK(GetExitCodeThread(thread, &bytes) && bytes >= 26 && op.bytes == bytes && !op.status);
    CHECK(buffer.change.action == 1 && same(buffer.change.name, L"two.txt", buffer.change.length / 2));

    watch(folder, 1);
    put(ROOT L"\\sub\\deep.txt");
    CHECK(!take(&bytes) && same(buffer.change.name, L"sub\\deep.txt", buffer.change.length / 2));

    watch(folder, 0);
    CHECK(CancelIoEx(folder, &op) && take(&bytes) == ENDED && !bytes);
    CHECK(!CancelIoEx(folder, &op) && GetLastError() == 1168);
    watch(folder, 0);
    CHECK(CloseHandle(folder) && take(&bytes) == ENDED);

    CHECK(DeleteFileW(ROOT L"\\sub\\deep.txt") && RemoveDirectoryW(ROOT L"\\sub"));
    CHECK(DeleteFileW(ROOT L"\\one.txt") && DeleteFileW(ROOT L"\\two.txt") && RemoveDirectoryW(ROOT));
    ExitProcess(0);
}
