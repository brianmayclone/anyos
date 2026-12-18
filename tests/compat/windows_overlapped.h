// SPDX-License-Identifier: MIT
// Win64 inline completion with explicit byte offsets and native events.
IMPORT int GetOverlappedResult(uintptr_t, void *, unsigned *, int);
IMPORT int SetFilePointerEx(uintptr_t, int64_t, uint64_t *, unsigned);
typedef struct {
    uintptr_t status, transferred;
    uint64_t offset;
    uintptr_t event;
} TestOverlapped;
_Static_assert(sizeof(TestOverlapped) == 32, "Win64 OVERLAPPED");
IMPORT int FlushFileBuffers(uintptr_t);
IMPORT int LockFile(uintptr_t, unsigned, unsigned, unsigned, unsigned);
IMPORT int UnlockFile(uintptr_t, unsigned, unsigned, unsigned, unsigned);
IMPORT int LockFileEx(uintptr_t, unsigned, unsigned, unsigned, unsigned, void *);
IMPORT int UnlockFileEx(uintptr_t, unsigned, unsigned, unsigned, void *);

static void test_ranges(Unit *path) {
    uintptr_t a = CreateFileW(path, 0xc0000000, 3, NULL, 3, 0, 0);
    uintptr_t b = CreateFileW(path, 0xc0000000, 3, NULL, 3, 0, 0);
    TestOverlapped op = {0x103, 55, 0, 0};
    unsigned n;
    char data;
    if (a == UINTPTR_MAX || b == UINTPTR_MAX ||
        !LockFileEx(a, 1, 0, 2, 0, &op) || !LockFileEx(b, 1, 0, 2, 0, &op) ||
        WriteFile(a, "x", 1, &n, NULL) || GetLastError() != 33 ||
        !UnlockFileEx(b, 0, 2, 0, &op) || LockFile(b, 1, 0, 2, 0) || GetLastError() != 33 ||
        UnlockFile(a, 0, 0, 1, 0) || GetLastError() != 158 || !UnlockFile(a, 0, 0, 2, 0))
        ExitProcess(209);
    if (!LockFileEx(a, 3, 0, 1, 0, &op) || ReadFile(b, &data, 1, &n, NULL) ||
        GetLastError() != 33 || !LockFile(b, 1, 0, 1, 0) || !LockFile(b, 0, 1, 1, 0) ||
        !CloseHandle(a) || !LockFile(b, 0, 0, 1, 0) || !CloseHandle(b))
        ExitProcess(210);
    uintptr_t reader = CreateFileW(path, 0x80000000, 3, NULL, 3, 0, 0);
    if (reader == UINTPTR_MAX || FlushFileBuffers(reader) || GetLastError() != 5 ||
        !CloseHandle(reader) || FlushFileBuffers(reader) || GetLastError() != 6)
        ExitProcess(211);
}

static void test_disk_completion(void) {
    Unit dir[260], path[260];
    unsigned n = 123;
    if (!GetTempPathW(260, dir) || !GetTempFileNameW(dir, L"OVL", 0, path))
        ExitProcess(201);
    test_ranges(path);
    uintptr_t h = CreateFileW(path, 0xc0000000, 1, NULL, 2, 0x40100000, 0);
    uintptr_t event = CreateEventExW(NULL, NULL, 0, 0x1f0003);
    TestOverlapped op = {0x103, 55, 0, event};
    if (h == UINTPTR_MAX || !event ||
        GetOverlappedResult(h, &op, &n, 0) || GetLastError() != 996 ||
        !WriteFile(h, "AB", 2, NULL, &op) || !FlushFileBuffers(h) || op.status || op.transferred != 2 ||
        WaitForSingleObject(event, 0) || WaitForSingleObject(event, 0) != 258 ||
        !GetOverlappedResult(h, &op, &n, 1) || n != 2)
        ExitProcess(202);
    op.offset = 2;
    if (!WriteFile(h, "CD", 2, NULL, &op) || WaitForSingleObject(event, 0) ||
        op.offset != 2 || !GetOverlappedResult(h, &op, &n, 0) || n != 2)
        ExitProcess(203);
    op.offset = 1;
    if (!WriteFile(h, "x", 1, &n, &op) || n != 1 || WaitForSingleObject(event, 0))
        ExitProcess(204);
    op.offset = UINT64_MAX;
    uint64_t pos = 12;
    if (!WriteFile(h, "!", 1, NULL, &op) || WaitForSingleObject(event, 0) ||
        !SetFilePointerEx(h, 0, &pos, 1) || pos)
        ExitProcess(205);
    char data[8];
    op.offset = 0;
    if (!ReadFile(h, data, sizeof data, NULL, &op) || WaitForSingleObject(event, 0) ||
        !GetOverlappedResult(h, &op, &n, 0) || n != 5 || data[0] != 'A' || data[1] != 'x' ||
        data[2] != 'C' || data[3] != 'D' || data[4] != '!' || op.offset)
        ExitProcess(206);
    op.offset = 5;
    if (ReadFile(h, data, 1, &n, &op) || n || GetLastError() != 38 ||
        WaitForSingleObject(event, 0) || GetOverlappedResult(h, &op, &n, 0) ||
        GetLastError() != 38 || !CloseHandle(event))
        ExitProcess(207);
    if (WriteFile(h, "bad", 3, &n, &op) || n || GetLastError() != 6 ||
        !CloseHandle(h) || !DeleteFileW(path))
        ExitProcess(208);
}
