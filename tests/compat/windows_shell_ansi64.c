// SPDX-License-Identifier: MIT
// SHELL32 with ANSI strings, and which program opens a file. Exit 0: all right.
typedef unsigned U;
typedef unsigned short W;
typedef unsigned long long P;
#define API __declspec(dllimport)
API void ExitProcess(U);
API P CreateFileW(const W *, U, U, const void *, U, U, P);
API int CloseHandle(P);
API int DeleteFileW(const W *);
API int RemoveDirectoryW(const W *);
API U GetFileAttributesW(const W *);
API U GetTempPathW(U, W *);
API U GetModuleFileNameA(P, char *, U);
API int SetCurrentDirectoryW(const W *);
API U RegCreateKeyExW(P, const W *, U, W *, U, U, void *, P *, U *);
API U RegSetValueExW(P, const W *, U, U, const void *, U);
API U RegCloseKey(P);
API U RegDeleteTreeW(P, const W *);
API P FindExecutableW(const W *, const W *, W *);
API P FindExecutableA(const char *, const char *, char *);
API P SHGetFileInfoA(const char *, U, void *, U, U);
API P ExtractIconA(P, const char *, U);
API int SHCreateDirectoryExA(P, const char *, const void *);
API U SHIsFileAvailableOffline(const W *, U *);
#define CHECK(code, ok) do { if (!(ok)) ExitProcess(code); } while (0)
#define USER_CLASSES 0xffffffff80000001ull

static int equal(const W *a, const W *b) { while (*a && *a == *b) ++a, ++b; return *a == *b; }
static int narrow(const char *a, const char *b) { while (*a && *a == *b) ++a, ++b; return *a == *b; }
static void value(const W *key, const W *text) {
    P h;
    U n = 0;
    while (text[n++]) {}
    CHECK(90, !RegCreateKeyExW(USER_CLASSES, key, 0, 0, 0, 0xf003f, 0, &h, 0));
    CHECK(91, !RegSetValueExW(h, 0, 0, 1, text, n * 2));
    RegCloseKey(h);
}

void start(void) {
    static W out[260], temp[260];
    static char self[260], text[260];
    static struct { P icon; U index, attributes; char name[260], type[80]; } info;
    CHECK(1, GetTempPathW(260, temp) && SetCurrentDirectoryW(temp));
    P h = CreateFileW(L"wxe find.wxetest", 0x40000000, 0, 0, 2, 0x80, 0);
    CHECK(2, h != ~0ull && CloseHandle(h));
    // Missing, without a program, and with one.
    CHECK(3, FindExecutableW(L"wxe missing.wxetest", 0, out) == 2 && !*out);
    RegDeleteTreeW(USER_CLASSES, L"Software\\Classes\\.wxetest");
    CHECK(4, FindExecutableW(L"wxe find.wxetest", temp, out) == 31 && !*out);
    value(L"Software\\Classes\\.wxetest", L"wxetest.file");
    value(L"Software\\Classes\\wxetest.file\\shell\\open\\command", L"\"C:\\Some Folder\\viewer.exe\" /x \"%1\"");
    CHECK(5, FindExecutableW(L"wxe find.wxetest", 0, out) > 32 && equal(out, L"C:\\Some Folder\\viewer.exe"));
    CHECK(6, FindExecutableA("wxe find.wxetest", 0, text) > 32 && narrow(text, "C:\\Some Folder\\viewer.exe"));
    RegDeleteTreeW(USER_CLASSES, L"Software\\Classes\\.wxetest");
    RegDeleteTreeW(USER_CLASSES, L"Software\\Classes\\wxetest.file");
    // A program is its own answer.
    CHECK(7, GetModuleFileNameA(0, self, 260) && FindExecutableA(self, 0, text) > 32 && narrow(text, self));
    // Name and attributes. The structure is exactly as long as on Windows.
    CHECK(8, sizeof info == 360 && !SHGetFileInfoA(self, 0, &info, 359, 0x200));
    CHECK(9, SHGetFileInfoA("C:\\none\\report.txt", 0x80, &info, sizeof info, 0x200 | 0x10) == 1 && narrow(info.name, "report.txt"));
    CHECK(10, SHGetFileInfoA("C:\\Windows", 0, &info, sizeof info, 0x800) && info.attributes & 0x20000000);
    CHECK(11, !SHGetFileInfoA("C:\\none\\missing.txt", 0, &info, sizeof info, 0x200));
    CHECK(12, !ExtractIconA(0, 0, 0) && !ExtractIconA(0, self, ~0u)); // no icon in this file
    // Several folders at once.
    CHECK(13, SHCreateDirectoryExA(0, "C:\\wxeansi\\one\\two", 0) == 0 && GetFileAttributesW(L"C:\\wxeansi\\one\\two") & 16);
    CHECK(14, SHCreateDirectoryExA(0, "C:\\wxeansi\\one\\two", 0) == 183);
    CHECK(15, RemoveDirectoryW(L"C:\\wxeansi\\one\\two") && RemoveDirectoryW(L"C:\\wxeansi\\one") && RemoveDirectoryW(L"C:\\wxeansi"));
    U status = 7;
    CHECK(16, SHIsFileAvailableOffline(L"C:\\Windows", &status) >> 31 && !status);
    DeleteFileW(L"wxe find.wxetest");
    ExitProcess(0);
}
