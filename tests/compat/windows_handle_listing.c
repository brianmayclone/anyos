// SPDX-License-Identifier: MIT
// GetFileInformationByHandleEx lists an open folder, and
// GetVolumeInformationByHandleW names its volume. The exit code is the line
// of the first failed check.
typedef unsigned U;
typedef unsigned short W;
typedef unsigned long long P;
#define API __declspec(dllimport)
API P CreateFileW(const W *, U, U, void *, U, U, P);
API int CloseHandle(P);
API int CreateDirectoryW(const W *, void *);
API int RemoveDirectoryW(const W *);
API int DeleteFileW(const W *);
API int CreatePipe(P *, P *, void *, U);
API U GetLastError(void);
API int GetFileInformationByHandleEx(P, U, void *, U);
API int GetVolumeInformationByHandleW(P, W *, U, U *, U *, U *, W *, U);
API int GetVolumeInformationW(const W *, W *, U, U *, U *, U *, W *, U);
API __declspec(noreturn) void ExitProcess(U);
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
#define FOLDER L"C:\\Users\\Public\\handle-listing"
enum { BOTH = 10, BOTH_RESTART, FULL = 14, FULL_RESTART };

static __declspec(align(8)) unsigned char buffer[4096];
static U word(U at) { return *(U *)(buffer + at); }

// Which of a.txt (1), folder (2) and other names (4) the list has
static U found(U name) {
    U seen = 0;
    for (U at = 0;; at += word(at)) {
        const W *text = (const W *)(buffer + at + name);
        const U units = word(at + 60) / 2;
        if (units == 5 && text[0] == 'a' && text[4] == 't') {
            CHECK(word(at + 40) == 3 && !(word(at + 56) & 16));
            seen |= 1;
        } else if (units == 6 && text[0] == 'f' && text[5] == 'r') {
            CHECK(word(at + 56) & 16);
            seen |= 2;
        } else if (text[0] != '.') {
            seen |= 4;
        }
        if (!word(at)) return seen;
    }
}
API int WriteFile(P, const void *, U, U *, void *);
void start(void) {
    U done, serial[2], longest[2], flags[2];
    W kind[2][16];
    CreateDirectoryW(FOLDER, 0);
    CreateDirectoryW(FOLDER L"\\folder", 0);
    P file = CreateFileW(FOLDER L"\\a.txt", 0x40000000, 7, 0, 2, 0x80, 0);
    CHECK(file != ~0ull && WriteFile(file, "abc", 3, &done, 0) && done == 3);
    CHECK(!GetFileInformationByHandleEx(file, FULL, buffer, sizeof buffer));
    CloseHandle(file);
    P folder = CreateFileW(FOLDER, 0x80000000, 7, 0, 3, 0x02000000, 0);
    CHECK(folder != ~0ull);
    CHECK(GetFileInformationByHandleEx(folder, FULL_RESTART, buffer, sizeof buffer) && found(68) == 3);
    CHECK(!GetFileInformationByHandleEx(folder, FULL, buffer, sizeof buffer) && GetLastError() == 18);
    CHECK(GetFileInformationByHandleEx(folder, BOTH_RESTART, buffer, sizeof buffer) && found(104) == 3);
    CHECK(!GetFileInformationByHandleEx(folder, BOTH, buffer, sizeof buffer) && GetLastError() == 18);
    CHECK(!GetFileInformationByHandleEx(folder, FULL_RESTART, buffer, 8) && GetLastError() == 24);
    CHECK(GetFileInformationByHandleEx(folder, 1, buffer, 24) && buffer[21] == 1); // the kernel's own classes

    CHECK(GetVolumeInformationByHandleW(folder, 0, 0, &serial[0], &longest[0], &flags[0], kind[0], 16));
    CHECK(GetVolumeInformationW(L"C:\\", 0, 0, &serial[1], &longest[1], &flags[1], kind[1], 16));
    CHECK(serial[0] == serial[1] && longest[0] == longest[1] && flags[0] == flags[1] && kind[0][0] == kind[1][0]);
    CloseHandle(folder);
    P pipe[2];
    CHECK(CreatePipe(&pipe[0], &pipe[1], 0, 0) && !GetVolumeInformationByHandleW(pipe[0], 0, 0, 0, 0, 0, 0, 0));
    CHECK(!GetVolumeInformationByHandleW(0x12345, 0, 0, 0, 0, 0, 0, 0) && GetLastError() == 6);
    CHECK(DeleteFileW(FOLDER L"\\a.txt") && RemoveDirectoryW(FOLDER L"\\folder") && RemoveDirectoryW(FOLDER));
    ExitProcess(0);
}
