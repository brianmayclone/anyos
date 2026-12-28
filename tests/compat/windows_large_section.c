// SPDX-License-Identifier: MIT
// Shared memory that is much larger than what a program touches: pages come
// with their first use, all views see the same ones, and the room is free
// again afterwards. PE32 and PE32+. The exit code names the failed line.
#define WIN32_LEAN_AND_MEAN
#include <windows.h>

#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
enum { MB = 1 << 20, PIECE = 1 << 16 };

static void round_trip(DWORD size) {
    HANDLE h = CreateFileMappingW(INVALID_HANDLE_VALUE, NULL, PAGE_READWRITE, 0, size, NULL);
    CHECK(h);
    volatile BYTE *first = MapViewOfFile(h, FILE_MAP_WRITE, 0, 0, PIECE);
    volatile BYTE *last = MapViewOfFile(h, FILE_MAP_WRITE, 0, size - PIECE, PIECE);
    const volatile BYTE *again = MapViewOfFile(h, FILE_MAP_READ, 0, size - PIECE, PIECE);
    CHECK(first && last && again && last != again);
    MEMORY_BASIC_INFORMATION m;
    CHECK(VirtualQuery((const void *)last, &m, sizeof m) == sizeof m);
    CHECK(m.State == MEM_COMMIT && m.Type == MEM_MAPPED && m.Protect == PAGE_READWRITE);
    for (int i = 0; i < PIECE; i += 1021) CHECK(!first[i] && !again[i]);
    for (int i = 0; i < PIECE; i += 1021) last[i] = (BYTE)(i * 7 + 1);
    for (int i = 0; i < PIECE; i += 1021) CHECK(again[i] == (BYTE)(i * 7 + 1) && !first[i]);
    // The pages outlive the view that wrote them and the handle.
    CHECK(UnmapViewOfFile((const void *)last));
    last = MapViewOfFile(h, FILE_MAP_WRITE, 0, size - PIECE, PIECE);
    CHECK(last && last[1021] == (BYTE)(1021 * 7 + 1));
    CHECK(CloseHandle(h));
    CHECK(again[2042] == (BYTE)(2042 * 7 + 1));
    CHECK(UnmapViewOfFile((const void *)first) && UnmapViewOfFile((const void *)last));
    CHECK(UnmapViewOfFile((const void *)again));
}

// The system itself is the first one to touch the pages of a view.
static void read_into_view(DWORD size) {
    WCHAR name[MAX_PATH];
    CHECK(GetModuleFileNameW(NULL, name, MAX_PATH));
    HANDLE file = CreateFileW(name, GENERIC_READ, FILE_SHARE_READ, NULL, OPEN_EXISTING, 0, NULL);
    CHECK(file != INVALID_HANDLE_VALUE);
    HANDLE h = CreateFileMappingW(INVALID_HANDLE_VALUE, NULL, PAGE_READWRITE, 0, size, NULL);
    CHECK(h);
    BYTE *view = MapViewOfFile(h, FILE_MAP_WRITE, 0, size - PIECE, PIECE);
    const BYTE *again = MapViewOfFile(h, FILE_MAP_READ, 0, size - PIECE, PIECE);
    DWORD done = 0;
    CHECK(view && again && ReadFile(file, view + 100, 8192, &done, NULL) && done == 8192);
    CHECK(again[100] == 'M' && again[101] == 'Z' && !again[99]);
    CHECK(UnmapViewOfFile(view) && UnmapViewOfFile(again) && CloseHandle(h) && CloseHandle(file));
}

int main(void) {
    MEMORYSTATUSEX state = {.dwLength = sizeof state};
    CHECK(GlobalMemoryStatusEx(&state));
    // Together the rounds need far more room than there is.
    ULONGLONG quarter = state.ullAvailPhys / 4 / MB * MB;
    DWORD size = quarter > 1700u * MB ? 1700u * MB : (DWORD)quarter;
    CHECK(size > 128u * MB);
    for (int i = 0; i < 12; ++i) round_trip(size);
    read_into_view(size);
    // More than the computer has is refused, not promised.
    ULONGLONG huge = state.ullTotalPhys * 4;
    CHECK(!CreateFileMappingW(INVALID_HANDLE_VALUE, NULL, PAGE_READWRITE, (DWORD)(huge >> 32), (DWORD)huge, NULL));
    DWORD error = GetLastError();
    CHECK(error == ERROR_NOT_ENOUGH_MEMORY || error == ERROR_COMMITMENT_LIMIT);
    return 0;
}
