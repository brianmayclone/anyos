// SPDX-License-Identifier: MIT
// ReadFileScatter, WriteFileGather and GetBinaryType, PE32 and PE32+.
// The exit code names the failed line.
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <stdlib.h>

#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
enum { PAGE = 4096, PAGES = 5, VIEW = 65536 };

static void check_view(const BYTE *view, const char *expected) {
    for (int i = 0; i < VIEW; ++i) {
        int page = (VIEW - 1 - i) / PAGE;
        BYTE want = page < 2 * PAGES && !(page & 1) ? (BYTE)expected[page / 2] : 0;
        CHECK(view[i] == want);
    }
}

static void finish(HANDLE file, BOOL ok, OVERLAPPED *ov, DWORD expected) {
    DWORD n = 0;
    CHECK(ok || GetLastError() == ERROR_IO_PENDING);
    CHECK(GetOverlappedResult(file, ov, &n, TRUE) && n == expected);
}

// An optional section size in MiB tests scatter I/O as the first writer.
// The two views cover the last allocation unit, including its final page.
static void scatter_into_section(HANDLE file, HANDLE event, DWORD size) {
    HANDLE mapping = CreateFileMappingW(INVALID_HANDLE_VALUE, NULL, PAGE_READWRITE, 0, size, NULL);
    CHECK(mapping);
    BYTE *dest = MapViewOfFile(mapping, FILE_MAP_WRITE, 0, size - VIEW, VIEW);
    const BYTE *alias = MapViewOfFile(mapping, FILE_MAP_READ, 0, size - VIEW, VIEW);
    CHECK(dest && alias && alias != dest);
    FILE_SEGMENT_ELEMENT list[PAGES + 1] = {0};
    for (int i = 0; i < PAGES; ++i)
        list[i].Buffer = PtrToPtr64(dest + VIEW - (2 * i + 1) * PAGE);
    OVERLAPPED ov = {.Offset = PAGE, .hEvent = event};
    CHECK(ResetEvent(event));
    finish(file, ReadFileScatter(file, list, PAGES * PAGE, NULL, &ov), &ov, PAGES * PAGE);
    CHECK(WaitForSingleObject(event, 0) == WAIT_OBJECT_0);
    check_view(dest, "abcde");
    // Only two file pages remain. The three unused destinations must keep
    // their previous contents, including after the writable view is gone.
    ov = (OVERLAPPED){.Offset = 4 * PAGE, .hEvent = event};
    CHECK(ResetEvent(event));
    finish(file, ReadFileScatter(file, list, PAGES * PAGE, NULL, &ov), &ov, 2 * PAGE);
    CHECK(WaitForSingleObject(event, 0) == WAIT_OBJECT_0);
    CHECK(UnmapViewOfFile(dest) && CloseHandle(mapping));
    check_view(alias, "decde");
    CHECK(UnmapViewOfFile(alias));
    OutputDebugStringA("Scatter into section passed\n");
}

int main(int argc, char **argv) {
    DWORD section = 0;
    if (argc > 1) {
        char *end;
        unsigned long mib = strtoul(argv[1], &end, 10);
        CHECK(argc == 2 && !*end && mib > 128 && mib <= 4095);
        section = (DWORD)mib << 20;
    }
    static const WCHAR name[] = L"C:\\scattered.tmp";
    BYTE *pages = VirtualAlloc(NULL, 2 * PAGES * PAGE, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    HANDLE file = CreateFileW(name, GENERIC_READ | GENERIC_WRITE, 0, NULL, CREATE_ALWAYS,
        FILE_FLAG_OVERLAPPED | FILE_FLAG_NO_BUFFERING, NULL);
    HANDLE event = CreateEventW(NULL, TRUE, FALSE, NULL);
    CHECK(pages && file != INVALID_HANDLE_VALUE && event);
    // Pages 0 and 1 follow each other, the others are in reverse order.
    static const int order[PAGES] = {0, 1, 8, 6, 4};
    FILE_SEGMENT_ELEMENT list[PAGES + 1] = {0};
    for (int i = 0; i < PAGES; ++i) {
        list[i].Buffer = PtrToPtr64(pages + order[i] * PAGE);
        memset(pages + order[i] * PAGE, 'a' + i, PAGE);
    }
    OVERLAPPED ov = {.Offset = PAGE, .hEvent = event};
    finish(file, WriteFileGather(file, list, PAGES * PAGE, NULL, &ov), &ov, PAGES * PAGE);
    if (section) scatter_into_section(file, event, section);
    memset(pages, 0, 2 * PAGES * PAGE);
    ov = (OVERLAPPED){.Offset = PAGE, .hEvent = event};
    finish(file, ReadFileScatter(file, list, PAGES * PAGE, NULL, &ov), &ov, PAGES * PAGE);
    CHECK(WaitForSingleObject(event, 0) == WAIT_OBJECT_0);
    for (int i = 0; i < PAGES; ++i)
        CHECK(pages[order[i] * PAGE] == 'a' + i && pages[order[i] * PAGE + PAGE - 1] == 'a' + i);
    CHECK(!pages[2 * PAGE] && !pages[5 * PAGE]);
    // A list that goes past the end gives what there is, then the end.
    ov = (OVERLAPPED){.Offset = 4 * PAGE, .hEvent = event};
    finish(file, ReadFileScatter(file, list, PAGES * PAGE, NULL, &ov), &ov, 2 * PAGE);
    CHECK(pages[0] == 'd' && pages[PAGE] == 'e');
    ov = (OVERLAPPED){.Offset = 6 * PAGE, .hEvent = event};
    DWORD n;
    if (!ReadFileScatter(file, list, PAGE, NULL, &ov) && GetLastError() == ERROR_IO_PENDING)
        CHECK(!GetOverlappedResult(file, &ov, &n, TRUE));
    CHECK(GetLastError() == ERROR_HANDLE_EOF);
    // A port gets one packet for the whole list.
    HANDLE port = CreateIoCompletionPort(file, NULL, 77, 1);
    CHECK(port);
    ov = (OVERLAPPED){.Offset = PAGE};
    CHECK(ReadFileScatter(file, list, PAGES * PAGE, NULL, &ov) || GetLastError() == ERROR_IO_PENDING);
    ULONG_PTR key = 0;
    OVERLAPPED *which = NULL;
    CHECK(GetQueuedCompletionStatus(port, &n, &key, &which, 5000));
    CHECK(n == PAGES * PAGE && key == 77 && which == &ov);
    CHECK(!GetQueuedCompletionStatus(port, &n, &key, &which, 50) && GetLastError() == WAIT_TIMEOUT);
    // An ordinary transfer arrives there too, unless its event is marked.
    ov = (OVERLAPPED){.Offset = PAGE};
    CHECK(ReadFile(file, pages, PAGE, NULL, &ov) || GetLastError() == ERROR_IO_PENDING);
    CHECK(GetQueuedCompletionStatus(port, &n, &key, &which, 5000) && n == PAGE && key == 77 && which == &ov);
    CHECK(ResetEvent(event));
    ov = (OVERLAPPED){.Offset = PAGE, .hEvent = (HANDLE)((ULONG_PTR)event | 1)};
    CHECK(ReadFileScatter(file, list, PAGE, NULL, &ov) || GetLastError() == ERROR_IO_PENDING);
    CHECK(WaitForSingleObject(event, 5000) == WAIT_OBJECT_0);
    CHECK(!GetQueuedCompletionStatus(port, &n, &key, &which, 50) && GetLastError() == WAIT_TIMEOUT);
    CHECK(CloseHandle(port) && CloseHandle(file));

    WCHAR self[MAX_PATH];
    char narrow[MAX_PATH];
    CHECK(GetModuleFileNameW(NULL, self, MAX_PATH) && GetModuleFileNameA(NULL, narrow, MAX_PATH));
    const DWORD mine = sizeof(void *) == 8 ? SCS_64BIT_BINARY : SCS_32BIT_BINARY;
    CHECK(GetBinaryTypeW(self, &n) && n == mine);
    n = 99;
    CHECK(GetBinaryTypeA(narrow, &n) && n == mine);
    CHECK(!GetBinaryTypeW(name, &n) && GetLastError() == ERROR_BAD_EXE_FORMAT);
    CHECK(!GetBinaryTypeW(L"C:\\not-there.exe", &n) && GetLastError() == ERROR_FILE_NOT_FOUND);
    CHECK(DeleteFileW(name));
    return 0;
}
