// SPDX-License-Identifier: MIT
// A program of an App-V package finds the files that the package keeps for the
// folders of Windows. Files that are really there come first, and a program
// outside the package sees none of them.
typedef unsigned U;
typedef unsigned short W;
typedef void *H;
#define API __declspec(dllimport)
API void __stdcall ExitProcess(U);
API U __stdcall GetLastError(void);
API U __stdcall GetModuleFileNameW(H, W *, U);
API int __stdcall CopyFileW(const W *, const W *, int);
API int __stdcall DeleteFileW(const W *);
API int __stdcall CreateDirectoryW(const W *, const void *);
API int __stdcall RemoveDirectoryW(const W *);
API U __stdcall GetFileAttributesW(const W *);
API U __stdcall GetFullPathNameW(const W *, U, W *, W **);
API H __stdcall CreateFileW(const W *, U, U, const void *, U, U, H);
API int __stdcall ReadFile(H, void *, U, U *, void *);
API int __stdcall WriteFile(H, const void *, U, U *, void *);
API int __stdcall CloseHandle(H);
API int __stdcall CreateProcessW(const W *, W *, const void *, const void *, int, U, const void *, const W *, void *, void *);
API U __stdcall WaitForSingleObject(H, U);
API int __stdcall GetExitCodeProcess(H, U *);

#define PACKAGE L"C:\\Program Files\\WXE Package Test"
#define REAL L"C:\\Program Files\\Common Files\\WXE Test Shared"
static const W *const folders[] = {
    PACKAGE, PACKAGE L"\\root", PACKAGE L"\\root\\App", PACKAGE L"\\root\\vfs",
    PACKAGE L"\\root\\vfs\\ProgramFilesCommonX64", PACKAGE L"\\root\\vfs\\ProgramFilesCommonX64\\WXE Test Shared", REAL
};
#define INSIDE PACKAGE L"\\root\\vfs\\ProgramFilesCommonX64\\WXE Test Shared\\"
static const W *const files[] = {
    PACKAGE L"\\AppXManifest.xml", PACKAGE L"\\root\\App\\test.exe", INSIDE L"only.txt", INSIDE L"both.txt", REAL L"\\both.txt"
};
static int put(const W *path, const char *text) {
    U n = 0, done;
    while (text[n]) ++n;
    H f = CreateFileW(path, 0x40000000, 0, 0, 2, 0, 0);
    return f != (H)-1 && WriteFile(f, text, n, &done, 0) && done == n && CloseHandle(f);
}
static char first(const W *path) {
    char c = 0;
    U done;
    H f = CreateFileW(path, 0x80000000u, 1, 0, 3, 0, 0);
    if (f == (H)-1) return 0;
    ReadFile(f, &c, 1, &done, 0);
    CloseHandle(f);
    return c;
}
static void inside(void) {
    W full[300];
    if (first(REAL L"\\only.txt") != 'p') ExitProcess(2);
    if (GetFileAttributesW(REAL L"\\only.txt") == ~0u) ExitProcess(3);
    if (first(REAL L"\\both.txt") != 'r') ExitProcess(4);
    if (first(REAL L"\\none.txt") || GetLastError() != 2) ExitProcess(5);
    // The text of a path does not depend on files.
    U n = GetFullPathNameW(REAL L"\\only.txt", 300, full, 0);
    if (n != sizeof REAL / 2 - 1 + 9 || full[17] != 'C' || full[n]) ExitProcess(6);
    ExitProcess(0);
}
static void clean(void) {
    for (U i = 0; i < sizeof files / sizeof *files; ++i) DeleteFileW(files[i]);
    for (U i = sizeof folders / sizeof *folders; i--;) RemoveDirectoryW(folders[i]);
}
void mainCRTStartup(void) {
    W self[300];
    U n = GetModuleFileNameW(0, self, 300), code = 99;
    if (n > 8 && self[n - 8] == 't' && self[n - 9] == '\\' && self[n - 10] == 'p') inside();
    clean();
    for (U i = 0; i < sizeof folders / sizeof *folders; ++i) CreateDirectoryW(folders[i], 0);
    if (!put(files[0], "<Package xmlns:appv=\"http://schemas.microsoft.com/appv/2010/manifest\">\n"
                       "<appv:ApplicationPath>[{AppVPackageRoot}]\\App\\test.exe</appv:ApplicationPath>\n</Package>\n") ||
        !CopyFileW(self, files[1], 0) || !put(files[2], "package") || !put(files[3], "package") || !put(files[4], "real"))
        ExitProcess(10);
    if (first(REAL L"\\only.txt")) ExitProcess(11); // This program does not belong to it.
    U startup[26] = {104};
    struct { H process, thread; U ids[2]; } made;
    if (!CreateProcessW(files[1], 0, 0, 0, 0, 0, 0, 0, startup, &made)) ExitProcess(12);
    WaitForSingleObject(made.process, 20000);
    GetExitCodeProcess(made.process, &code);
    clean();
    ExitProcess(code);
}
