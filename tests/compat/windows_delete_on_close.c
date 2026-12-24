// SPDX-License-Identifier: MIT
// FILE_FLAG_DELETE_ON_CLOSE. The program starts itself with an argument: that
// copy ends without closing its file. The exit code names the failed check.
typedef unsigned U;
typedef unsigned short W;
typedef void *H;
#define API __declspec(dllimport)
API H CreateFileW(const W *, U, U, void *, U, U, H);
API int WriteFile(H, const void *, U, U *, void *);
API int DuplicateHandle(H, H, H, H *, U, int, U);
API int CloseHandle(H);
API U GetFileAttributesW(const W *);
API U GetLastError(void);
API W *GetCommandLineW(void);
API U GetModuleFileNameW(H, W *, U);
API int CreateProcessW(const W *, W *, void *, void *, int, U, void *, const W *, void *, void *);
API U WaitForSingleObject(H, U);
API int GetExitCodeProcess(H, U *);
API _Noreturn void ExitProcess(U);
#define BAD ((H)-1)
#define CHECK(n, what) do { if (!(what)) ExitProcess(n); } while (0)
enum { READ = 0x80000000u, WRITE = 0x40000000, DOOMED = 0x04000000, HIDDEN = 2, NEW = 1, ALWAYS = 2, EXISTING = 3 };
static const W name[] = L"C:\\Users\\Public\\doomed.tmp", left[] = L"C:\\Users\\Public\\left.tmp";

void mainCRTStartup(void) {
    U done;
    W *line = GetCommandLineW();
    int n = 0;
    while (line[n]) ++n;
    if (n && line[n - 1] == '#') {
        H file = CreateFileW(left, WRITE, 1, 0, ALWAYS, DOOMED, 0);
        ExitProcess(file != BAD && WriteFile(file, "x", 1, &done, 0) ? 7 : 1);
    }
    H file = CreateFileW(name, READ | WRITE, 1, 0, ALWAYS, DOOMED | HIDDEN, 0);
    CHECK(1, file != BAD && WriteFile(file, "text", 4, &done, 0) && done == 4);
    CHECK(2, GetFileAttributesW(name) != ~0u);
    CHECK(3, CreateFileW(name, READ, 3, 0, EXISTING, 0, 0) == BAD && GetLastError() == 32); // does not share deletion
    H other = CreateFileW(name, READ, 7, 0, EXISTING, 0, 0);
    CHECK(4, other != BAD && CloseHandle(other) && GetFileAttributesW(name) != ~0u); // only its own handle counts
    H copy = 0;
    CHECK(5, DuplicateHandle(BAD, file, BAD, &copy, 0, 0, 2) && CloseHandle(file));
    CHECK(6, GetFileAttributesW(name) != ~0u); // the copy still holds it
    CHECK(7, CloseHandle(copy) && GetFileAttributesW(name) == ~0u && GetLastError() == 2);
    file = CreateFileW(name, WRITE, 0, 0, NEW, 0, 0);
    CHECK(8, file != BAD && CloseHandle(file) && GetFileAttributesW(name) != ~0u); // an ordinary file stays
    file = CreateFileW(name, READ, 7, 0, EXISTING, DOOMED, 0);
    CHECK(9, file != BAD && CloseHandle(file) && GetFileAttributesW(name) == ~0u);

    static W self[300], command[320];
    static U startup[26];
    H process[3];
    n = (int)GetModuleFileNameW(0, self, 300);
    CHECK(10, n > 0);
    command[0] = '"';
    for (int i = 0; i < n; ++i) command[i + 1] = self[i];
    command[n + 1] = '"', command[n + 2] = ' ', command[n + 3] = '#';
    startup[0] = sizeof startup;
    CHECK(11, CreateProcessW(self, command, 0, 0, 0, 0, 0, 0, startup, process));
    CHECK(12, !WaitForSingleObject(process[0], 30000) && GetExitCodeProcess(process[0], &done) && done == 7);
    CHECK(13, GetFileAttributesW(left) == ~0u);
    ExitProcess(0);
}
