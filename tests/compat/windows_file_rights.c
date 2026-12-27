// SPDX-License-Identifier: MIT
// Copies of file handles with fewer rights, and copies through a real handle
// to the calling process. Sharing only concerns reading, writing and deleting.
// Exit code 0 or the number of the first failed check.
#include <stdint.h>
typedef uint32_t U;
typedef uintptr_t H;
typedef uint16_t W;
#define API __declspec(dllimport)
#define CALL __stdcall
#define CHECK(n, e) do { if (!(e)) ExitProcess(n); } while (0)
API void CALL ExitProcess(U);
API U CALL GetLastError(void);
API U CALL GetCurrentProcessId(void);
API H CALL OpenProcess(U, int, U);
API int CALL DuplicateHandle(H, H, H, H *, U, int, U);
API int CALL CloseHandle(H);
API H CALL CreateFileW(const W *, U, U, void *, U, U, H);
API int CALL DeleteFileW(const W *);
API int CALL ReadFile(H, void *, U, U *, void *);
API int CALL WriteFile(H, const void *, U, U *, void *);
API int CALL SetEndOfFile(H);
API U CALL SetFilePointer(H, int, int *, U);
API int CALL GetFileInformationByHandle(H, U *);
#define SELF ((H)-1)
#define BAD ((H)-1)
#define NAME L"C:\\file-rights.tmp"
enum { READ = 0x80000000u, WRITE = 0x40000000u, SAME = 2, CLOSE = 1 };

static int same_file(H a, H b) {
    U x[13], y[13];
    return GetFileInformationByHandle(a, x) && GetFileInformationByHandle(b, y) && x[7] && x[7] == y[7] &&
           x[11] == y[11] && x[12] == y[12] && (x[11] | x[12]);
}

void start(void) {
    char data[4] = {0};
    U n = 0;
    H copy = 0, again = 0;
    DeleteFileW(NAME);
    H file = CreateFileW(NAME, READ | WRITE, 1, 0, 1, 0x80, 0);
    CHECK(1, file != BAD);
    // An empty file has an identity as well
    CHECK(2, same_file(file, file));
    CHECK(3, WriteFile(file, "data", 4, &n, 0) && n == 4);
    // Attributes take no part in sharing, in both directions
    CHECK(5, CreateFileW(NAME, READ | WRITE, 1, 0, 3, 0x80, 0) == BAD && GetLastError() == 32);
    H info = CreateFileW(NAME, 0x80, 0, 0, 3, 0x80, 0);
    CHECK(6, info != BAD && same_file(file, info));
    H reader = CreateFileW(NAME, READ, 3, 0, 3, 0x80, 0);
    CHECK(7, reader != BAD && same_file(file, reader) && CloseHandle(reader) && CloseHandle(info));

    H self = OpenProcess(0x40, 0, GetCurrentProcessId()); // PROCESS_DUP_HANDLE
    CHECK(8, self && self != SELF);
    CHECK(9, DuplicateHandle(self, file, SELF, &copy, 0, 0, SAME) && copy != file && same_file(file, copy));
    CHECK(10, DuplicateHandle(SELF, copy, SELF, &again, WRITE, 0, 0) && again != copy);
    CHECK(11, !ReadFile(again, data, 4, &n, 0) && GetLastError() == 5);
    CHECK(12, WriteFile(again, "more", 4, &n, 0) && n == 4);
    CHECK(13, !DuplicateHandle(SELF, again, SELF, &info, READ, 0, 0) && GetLastError() == 5);
    CHECK(14, DuplicateHandle(SELF, again, self, &info, 0, 0, SAME | CLOSE) && !CloseHandle(again));
    CHECK(15, !ReadFile(info, data, 4, &n, 0) && GetLastError() == 5 && CloseHandle(info));
    CHECK(16, DuplicateHandle(SELF, copy, SELF, &again, READ, 0, 0));
    CHECK(17, !SetFilePointer(again, 0, 0, 0) && ReadFile(again, data, 4, &n, 0) && n == 4 && data[0] == 'd');
    CHECK(18, !WriteFile(again, "x", 1, &n, 0) && GetLastError() == 5 && !SetEndOfFile(again) && GetLastError() == 5);
    // The rights of the others stay, also after the first handle closed
    CHECK(19, CloseHandle(file) && WriteFile(copy, "x", 1, &n, 0) && !WriteFile(again, "x", 1, &n, 0));
    CHECK(20, CloseHandle(copy) && !WriteFile(again, "x", 1, &n, 0) && GetLastError() == 5 && CloseHandle(again));
    CHECK(21, CloseHandle(self) && DeleteFileW(NAME));
    // GENERIC_ALL includes writing
    file = CreateFileW(NAME, 0x10000000, 0, 0, 1, 0x04000100, 0);
    CHECK(22, file != BAD && WriteFile(file, "all", 3, &n, 0) && n == 3 && !SetFilePointer(file, 0, 0, 0));
    CHECK(23, ReadFile(file, data, 3, &n, 0) && n == 3 && data[2] == 'l' && CloseHandle(file));
    CHECK(24, CreateFileW(NAME, READ, 0, 0, 3, 0x80, 0) == BAD); // it was deleted with its handle
    ExitProcess(0);
}
