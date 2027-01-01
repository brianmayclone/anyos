// SPDX-License-Identifier: MIT
// ReOpenFile, used as the setup of paint.net does: lock and map a file that
// was just written, close the first handle and read it through another one.
// Exit 0, or the line.
#include <stdint.h>
typedef uint32_t U;
typedef uint16_t W;
typedef void *H;
typedef struct { uintptr_t status, bytes; U offset, high; H event; } Overlapped;
#define API(type) __declspec(dllimport) type __stdcall
API(H) CreateFileW(const W *, U, U, void *, U, U, H);
API(H) ReOpenFile(H, U, U, U);
API(int) ReadFile(H, void *, U, U *, void *);
API(int) WriteFile(H, const void *, U, U *, void *);
API(int) LockFileEx(H, U, U, U, U, Overlapped *);
API(int) UnlockFileEx(H, U, U, U, Overlapped *);
API(H) CreateFileMappingW(H, void *, U, U, U, const W *);
API(int) SetHandleInformation(H, U, U);
API(int) CloseHandle(H);
API(int) DeleteFileW(const W *);
API(int) MoveFileExW(const W *, const W *, U);
API(U) GetLastError(void);
__declspec(dllimport) __declspec(noreturn) void __stdcall ExitProcess(U);
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
#define NONE ((H)~(uintptr_t)0)
#define PATH L"C:\\reopen.tmp"
#define MOVED L"C:\\reopen2.tmp"

void start(void) {
    enum { READ = 0x80000000u, WRITE = 0x40000000, ALL = 0xffffffffu };
    U n;
    char text[8];
    DeleteFileW(PATH);
    DeleteFileW(MOVED);
    H written = CreateFileW(PATH, WRITE, 3, 0, 2, 0, 0);
    CHECK(written != NONE && WriteFile(written, "content", 7, &n, 0) && n == 7);

    H locked = ReOpenFile(written, READ, 3, 0);
    CHECK(locked != NONE && locked != written);
    Overlapped whole = {0};
    CHECK(LockFileEx(locked, 3, 0, ALL, ALL, &whole));
    H section = CreateFileMappingW(locked, 0, 2, 0, 0, 0);
    CHECK(section);
    // The setup does not look at the answer, and we have no protection from closing.
    SetHandleInformation(locked, 2, 2);
    SetHandleInformation(section, 2, 2);
    CHECK(CloseHandle(written));

    // The new handle starts at the beginning and keeps others from writing.
    H reader = ReOpenFile(locked, 1, 1, 0);
    CHECK(reader != NONE && !ReadFile(reader, text, 7, &n, 0) && GetLastError() == 33);
    SetHandleInformation(section, 2, 0);
    SetHandleInformation(locked, 2, 0);
    CHECK(CloseHandle(section));
    CHECK(UnlockFileEx(locked, 0, ALL, ALL, &whole) && CloseHandle(locked));
    CHECK(ReadFile(reader, text, 8, &n, 0) && n == 7 && text[0] == 'c' && text[6] == 't');
    CHECK(ReOpenFile(reader, WRITE, 3, 0) == NONE && GetLastError() == 32);
    CHECK(ReOpenFile(reader, READ, 3, 1) == NONE && GetLastError() == 87);
    CHECK(ReOpenFile(reader, 0x10000, 7, 0x04000000) == NONE && GetLastError() == 50);
    CHECK(CloseHandle(reader));

    // It is the same file under its new name.
    reader = CreateFileW(PATH, READ, 7, 0, 3, 0, 0);
    CHECK(reader != NONE && MoveFileExW(PATH, MOVED, 0));
    H other = CreateFileW(PATH, WRITE, 3, 0, 2, 0, 0);
    CHECK(other != NONE && CloseHandle(other));
    H again = ReOpenFile(reader, READ, 7, 0);
    CHECK(again != NONE && ReadFile(again, text, 8, &n, 0) && n == 7);
    CHECK(CloseHandle(again) && CloseHandle(reader));

    // A deleted file has no name any more. Another one in its place is not it.
    reader = CreateFileW(MOVED, READ, 7, 0, 3, 0, 0);
    CHECK(reader != NONE && DeleteFileW(MOVED) && MoveFileExW(PATH, MOVED, 0));
    CHECK(ReOpenFile(reader, READ, 7, 0) == NONE && CloseHandle(reader) && DeleteFileW(MOVED));
    CHECK(ReOpenFile((H)(uintptr_t)0x7ffc, READ, 3, 0) == NONE && GetLastError() == 6);
    ExitProcess(0);
}
