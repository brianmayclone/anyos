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
IMPORT int SetEndOfFile(uintptr_t);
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
    // A WAL writer holds a separate exclusive lock while extending the
    // index through a shared lock. Neither lock may be lost on growth.
    TestOverlapped beyond = {0, 0, 128, 0};
    if (!LockFileEx(a, 1, 0, 1, 0, &beyond) ||
        !LockFile(b, 120, 0, 1, 0) ||
        !SetFilePointerEx(a, 32768, NULL, 0) || !SetEndOfFile(a) ||
        !SetFilePointerEx(a, 120, NULL, 0) || ReadFile(a, &data, 1, &n, NULL) ||
        GetLastError() != 33 || !UnlockFile(b, 120, 0, 1, 0) ||
        !SetFilePointerEx(b, 128, NULL, 0) || WriteFile(b, "x", 1, &n, NULL) ||
        GetLastError() != 33 || !SetFilePointerEx(a, 128, NULL, 0) ||
        WriteFile(a, "x", 1, &n, NULL) || GetLastError() != 33 ||
        SetEndOfFile(a) || GetLastError() != 33 ||
        !UnlockFileEx(a, 0, 1, 0, &beyond) || !SetFilePointerEx(b, 0, NULL, 0))
        ExitProcess(2954);
    if (!LockFileEx(a, 3, 0, 1, 0, &op) || ReadFile(b, &data, 1, &n, NULL) ||
        GetLastError() != 33 || !LockFile(b, 1, 0, 1, 0) || !LockFile(b, 0, 1, 1, 0) ||
        !CloseHandle(a) || !LockFile(b, 0, 0, 1, 0) || !CloseHandle(b))
        ExitProcess(210);
    uintptr_t reader = CreateFileW(path, 0x80000000, 3, NULL, 3, 0, 0);
    if (reader == UINTPTR_MAX || FlushFileBuffers(reader) || GetLastError() != 5 ||
        !CloseHandle(reader) || FlushFileBuffers(reader) || GetLastError() != 6)
        ExitProcess(211);
}

IMPORT void SetLastError(unsigned);
static void test_file_dispositions(Unit *path) {
    for (unsigned mode = 2; mode <= 4; mode += 2) {
        if (!DeleteFileW(path)) ExitProcess(212);
        for (unsigned pass = 0; pass < 2; ++pass) {
            SetLastError(999);
            uintptr_t h = CreateFileW(path, 0xc0000000, 3, NULL, mode, 0, 0);
            if (h == UINTPTR_MAX || GetLastError() != (pass ? 183u : 0u) || !CloseHandle(h))
                ExitProcess(213);
        }
    }
    if (CreateFileW(path, 0xc0000000, 3, NULL, 1, 0, 0) != UINTPTR_MAX ||
        GetLastError() != 80) ExitProcess(214);

    unsigned (*create)(uintptr_t *, unsigned, void *, uintptr_t *, void *, unsigned,
                       unsigned, unsigned, unsigned, void *, unsigned) =
        GetProcAddress(GetModuleHandleA("ntdll.dll"), "NtCreateFile");
    unsigned n = 0;
    while (path[n]) ++n;
    struct { uint16_t len, cap; Unit *ptr; } name = {n*2, n*2+2, path};
    volatile uintptr_t attr[6];
    attr[0] = sizeof attr; attr[2] = (uintptr_t)&name;
    attr[1] = attr[3] = attr[4] = attr[5] = 0;
    if (!create || !DeleteFileW(path)) ExitProcess(215);
    for (unsigned i = 0; i < 3; ++i) {
        uintptr_t h, io[2];
        unsigned expected[] = {2,1,3};
        if (create(&h,0xc0000000,(void *)attr,io,NULL,0,3,i == 2 ? 5 : 3,0,NULL,0) ||
            io[0] || io[1] != expected[i] || !CloseHandle(h)) ExitProcess(216+i);
    }
}

IMPORT int CancelIo(uintptr_t);
IMPORT int CancelIoEx(uintptr_t, void *);
IMPORT int ReadDirectoryChangesW(uintptr_t, void *, unsigned, int, unsigned, unsigned *, void *, void *);

static void test_directory_completion(void) {
    Unit *dir = L"wxe-watch.tmp", *file = L"wxe-watch.tmp\\test";
    if (!CreateDirectoryW(dir, NULL))
        ExitProcess(222);
    uintptr_t h = CreateFileW(dir, 1, 7, NULL, 3, 0x42000000, 0);
    uintptr_t port = CreateIoCompletionPort(UINTPTR_MAX, 0, 0, 0), key, address;
    static TestOverlapped op;
    unsigned bytes, buf[128];
    op.event = CreateEventExW(NULL, NULL, 3, 0x1f0003);
    if (h == UINTPTR_MAX || !port || !op.event || CreateIoCompletionPort(h, port, test_key, 0) != port ||
        // Access times and permissions are never reported. libuv asks for them with the rest.
        ReadDirectoryChangesW(h, buf, sizeof buf, 1, 0x120, NULL, &op, NULL) ||
        !ReadDirectoryChangesW(h, buf, sizeof buf, 1, 0x17b, NULL, &op, NULL) ||
        op.status != 0x103 || WaitForSingleObject(op.event, 0) != 258 ||
        GetQueuedCompletionStatus(port, &bytes, &key, &address, 0))
        ExitProcess(223);
    uintptr_t f = CreateFileW(file, 0x40000000, 1, NULL, 1, 0, 0);
    if (f == UINTPTR_MAX || !CloseHandle(f) ||
        !GetQueuedCompletionStatus(port, &bytes, &key, &address, 3000) ||
        bytes != 20 || address != (uintptr_t)&op || key != test_key || op.transferred != bytes ||
        op.status || WaitForSingleObject(op.event, 0) || buf[0] || buf[1] != 1 || buf[2] != 8 || buf[3] != 0x650074 || buf[4] != 0x740073)
        ExitProcess(224);
    if (!ReadDirectoryChangesW(h, buf, sizeof buf, 0, 1, NULL, &op, NULL) ||
        !DeleteFileW(file) || !GetQueuedCompletionStatus(port, &bytes, &key, &address, 3000) ||
        bytes != 20 || buf[1] != 2 || address != (uintptr_t)&op || key != test_key)
        ExitProcess(225);
    unsigned (*nt_cancel)(uintptr_t, void *, uintptr_t *) =
        GetProcAddress(GetModuleHandleA("ntdll.dll"), "NtCancelIoFileEx");
    uintptr_t result[2] = {77, 42};
    if (!nt_cancel || nt_cancel(UINTPTR_MAX, NULL, result) != 0xc0000008u ||
        result[0] != 0xc0000008u || result[1] ||
        nt_cancel(h, NULL, NULL) != 0xc000000du)
        ExitProcess(640);
    for (unsigned i = 0; i < 2; ++i) {
        if (!ReadDirectoryChangesW(h, buf, sizeof buf, 0, 1, NULL, &op, NULL) ||
            nt_cancel(h, result, result) != 0xc0000225u || op.status != 0x103)
            ExitProcess(641);
        SetLastError(123);
        if (nt_cancel(h, i ? NULL : &op, result) || GetLastError() != 123 ||
            result[0] || result[1] || op.status != 0xc0000120u ||
            WaitForSingleObject(op.event, 0) ||
            GetQueuedCompletionStatus(port, &bytes, &key, &address, 3000) ||
            GetLastError() != 995 || address != (uintptr_t)&op || key != test_key || bytes ||
            nt_cancel(h, &op, result) != 0xc0000225u)
            ExitProcess(642);
    }
    for (unsigned i = 0; i < 2; ++i) {
        if (!ReadDirectoryChangesW(h, buf, sizeof buf, 0, 1, NULL, &op, NULL) ||
            !(i ? CancelIo(h) : CancelIoEx(h, &op)) || WaitForSingleObject(op.event, 0) ||
            GetQueuedCompletionStatus(port, &bytes, &key, &address, 3000) ||
            GetLastError() != 995 || address != (uintptr_t)&op || key != test_key || bytes ||
            CancelIoEx(h, &op) || GetLastError() != 1168 || !CancelIo(h))
            ExitProcess(227);
    }
    if (!ReadDirectoryChangesW(h, buf, sizeof buf, 0, 1, NULL, &op, NULL) ||
        !CloseHandle(h) || GetQueuedCompletionStatus(port, &bytes, &key, &address, 3000) ||
        GetLastError() != 995 || address != (uintptr_t)&op || key != test_key || bytes ||
        !CloseHandle(op.event) || !CloseHandle(port) || !RemoveDirectoryW(dir))
        ExitProcess(226);
}

static void test_disk_completion(void) {
    test_directory_completion();
    Unit dir[260], path[260];
    unsigned n = 123;
    if (!GetTempPathW(260, dir) || !GetTempFileNameW(dir, L"OVL", 0, path))
        ExitProcess(201);
    test_file_dispositions(path);
    test_ranges(path);
    uintptr_t h = CreateFileW(path, 0xc0000000, 1, NULL, 2, 0x40100000, 0);
    uintptr_t event = CreateEventExW(NULL, NULL, 0, 0x1f0003);
    TestOverlapped op = {0x103, 55, 0, event};
    uintptr_t port = CreateIoCompletionPort(h, 0, test_key, 0), key, address;
    if (!port || CreateIoCompletionPort(h, port, 12, 0) || GetLastError() != 87)
        ExitProcess(219);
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
    const unsigned expected[] = {2, 2, 1, 1, 5};
    for (unsigned i = 0; i < 5; ++i) {
        if (!GetQueuedCompletionStatus(port, &n, &key, &address, 0) || n != expected[i] ||
            key != test_key || address != (uintptr_t)&op)
            ExitProcess(220);
    }
    op.offset = 5;
    if (ReadFile(h, data, 1, &n, &op) || n || GetLastError() != 38 ||
        WaitForSingleObject(event, 0) || GetOverlappedResult(h, &op, &n, 0) ||
        GetLastError() != 38 || !CloseHandle(event))
        ExitProcess(207);
    if (WriteFile(h, "bad", 3, &n, &op) || n || GetLastError() != 6 ||
        !CloseHandle(h))
        ExitProcess(208);
    h = CreateFileW(path, 0x80000000, 1, NULL, 3, 0x40000000, 0);
    op.event = op.offset = 0;
    if (h == UINTPTR_MAX || !ReadFile(h, data, 1, &n, &op) || n != 1 ||
        GetQueuedCompletionStatus(port, &n, &key, &address, 0) || GetLastError() != 258 ||
        !CloseHandle(h) || !CloseHandle(port) || !DeleteFileW(path))
        ExitProcess(221);
}
