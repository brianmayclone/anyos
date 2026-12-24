// SPDX-License-Identifier: MIT
// OpenFile, _lopen and the calls that go with them. The exit code names the
// first check that failed.
typedef unsigned U;
typedef unsigned short W;
#define API __declspec(dllimport)
typedef struct { unsigned char bytes, fixed; W error, reserved[2]; char path[128]; } Opened;
API int OpenFile(const char *, Opened *, U);
API int _lopen(const char *, int);
API int _lcreat(const char *, int);
API U _lread(int, void *, U);
API U _lwrite(int, const char *, U);
API long _hread(int, void *, long);
API long _hwrite(int, const char *, long);
API int _llseek(int, int, int);
API int _lclose(int);
API int GetVolumeInformationA(const char *, char *, U, U *, U *, U *, char *, U);
API int IsBadCodePtr(const void *);
API U GetLastError(void);
API U WinExec(const char *, U);
API U GetFileAttributesA(const char *);
API __declspec(noreturn) void ExitProcess(U);
#define CHECK(n, x) do { if (!(x)) ExitProcess(n); } while (0)
#define NAME "C:\\Users\\Public\\old-files.txt"
static int same(const char *a, const char *b) {
    while (*a && *a == *b) ++a, ++b;
    return *a == *b;
}

void mainCRTStartup(void) {
    static char data[16], kind[32];
    static Opened o;
    int f = _lcreat(NAME, 0);
    CHECK(1, f > 0);
    CHECK(2, _lwrite(f, "0123456789", 10) == 10 && _hwrite(f, "ab", 2) == 2);
    CHECK(3, _llseek(f, 4, 0) == 4 && _lread(f, data, 3) == 3 && same(data, "456"));
    CHECK(4, _llseek(f, 5, 0) == 5 && !_lwrite(f, data, 0)); // cuts the file here
    CHECK(5, _llseek(f, 0, 2) == 5 && !_lclose(f));
    CHECK(6, OpenFile(NAME, &o, 0x4000) != -1 && o.bytes == sizeof o && !o.error && same(o.path, NAME));
    f = OpenFile(NAME, &o, 0); // OF_READ
    CHECK(7, f > 0 && _hread(f, data, 16) == 5 && !_lclose(f));
    f = OpenFile(0, &o, 0x8000 | 0x400 | 2); // the same file again, unchanged, for writing
    CHECK(8, f > 0 && _lwrite(f, "x", 1) == 1 && !_lclose(f));
    CHECK(9, !OpenFile("C:\\none\\..\\a.txt", &o, 0x100) && same(o.path, "C:\\a.txt"));
    CHECK(10, OpenFile("C:\\none.txt", &o, 0) == -1 && o.error == 2 && GetLastError() == 2);
    f = OpenFile("kernel32.dll", &o, 0x20); // found in the system directory
    CHECK(11, f > 0 && !_lclose(f));
    CHECK(12, _lopen("C:\\none.txt", 0) == -1 && _lopen(0, 0) == -1);
    CHECK(13, OpenFile(NAME, &o, 0x200) != -1 && GetFileAttributesA(NAME) == ~0u);
    CHECK(14, GetVolumeInformationA("C:\\", data, 16, 0, 0, 0, kind, 32) && kind[0]);
    CHECK(15, !IsBadCodePtr((void *)mainCRTStartup) && IsBadCodePtr((void *)16));
    CHECK(16, WinExec("C:\\none.exe", 1) < 32);
    ExitProcess(0);
}
