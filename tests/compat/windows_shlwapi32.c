// SPDX-License-Identifier: MIT
// PE32 SHLWAPI wrapper imports and GetProcAddress must resolve identically.
#include <stdint.h>
typedef uint32_t U;
typedef uint16_t W;
#define API __declspec(dllimport) __stdcall
API __declspec(noreturn) void ExitProcess(U);
API U LoadLibraryA(const char *);
API void *GetProcAddress(U, const char *);
API int FreeLibrary(U);
API U FindResourceW(U, const W *, const W *);
API U SizeofResource(U, U);
API W *CharLowerWrapW(W *);
API int CompareStringWrapW(U, U, const W *, int, const W *, int);
API U CreateFileWrapW(const W *, U, U, void *, U, U, U);
API U FindResourceWrapW(U, const W *, const W *);
API void OutputDebugStringWrapW(const W *);
API int wvsprintfWrapW(W *, const W *, const U *);

static W text[1024];
void mainCRTStartup(void) {
    U sh = LoadLibraryA("shlwapi.dll");
    if (!sh) ExitProcess(10);
#define CHECK(id, target) if (GetProcAddress(sh, (const char *)(id)) != (void *)target) ExitProcess(id)
    CHECK(66, FindResourceWrapW);
    CHECK(38, CharLowerWrapW);
    CHECK(45, CompareStringWrapW);
    CHECK(52, CreateFileWrapW);
    CHECK(115, OutputDebugStringWrapW);
    CHECK(150, wvsprintfWrapW);
    if (GetProcAddress(sh, (const char *)0xffff)) ExitProcess(11);
    U resource = FindResourceWrapW(0, (const W *)101, (const W *)10);
    if (!resource || resource != FindResourceW(0, (const W *)101, (const W *)10) ||
        SizeofResource(0, resource) != 4) ExitProcess(12);
    if (FindResourceWrapW(0, (const W *)100, (const W *)10)) ExitProcess(13);
    char *(__stdcall *extension)(const char *) = GetProcAddress(sh, "PathFindExtensionA");
    const char *file = "C:\\a.b\\setup.v2.exe", *folder = "C:\\a.b\\setup";
    if (!extension || extension(file) != file + 15 || extension(folder) != folder + 12 || extension(0)) ExitProcess(16);
    char *(__stdcall *leaf)(const char *) = GetProcAddress(sh, "PathFindFileNameA");
    int (__stdcall *unc)(const char *) = GetProcAddress(sh, "PathIsUNCA");
    void (__stdcall *cut)(char *) = GetProcAddress(sh, "PathRemoveExtensionA");
    int (__stdcall *root)(char *) = GetProcAddress(sh, "PathStripToRootA");
    if (!leaf || !unc || !cut || !root) ExitProcess(17);
    const char *closed = "C:\\a\\b\\";
    if (leaf(file) != file + 7 || leaf(closed) != closed + 5 || leaf(0)) ExitProcess(18);
    if (!unc("\\\\server\\share") || unc(file) || unc(0)) ExitProcess(19);
    char path[] = "C:\\a.b\\setup.v2.exe", share[] = "\\\\server\\share\\file", loose[] = "a\\b";
    cut(path);
    if (path[15] || path[14] != '2') ExitProcess(20);
    if (!root(path) || path[3] || path[2] != '\\' || !root(share) || share[14] || share[13] != 'e' || root(loose)) ExitProcess(21);
    // Setup programs only write to the folders of 64-bit programs if 30 is true.
    int (__stdcall *is_os)(U) = GetProcAddress(sh, "IsOS");
    if (!is_os || (void *)is_os != GetProcAddress(sh, (const char *)437)) ExitProcess(22);
    if (!is_os(1) || !is_os(3) || !is_os(7) || !is_os(30) || is_os(0) || is_os(23) || is_os(28)) ExitProcess(23);
    W name[] = {'A', 'b', 0};
    if (CharLowerWrapW(name) != name || name[0] != 'a') ExitProcess(14);
    if (CompareStringWrapW(0x409, 0, name, -1, L"ab", -1) != 2) ExitProcess(15);
    U args[] = {42};
    if (wvsprintfWrapW(text, L"%u", args) != 2 || text[0] != '4' ||
        text[1] != '2' || text[2]) ExitProcess(16);
    OutputDebugStringWrapW(L"SHLWAPI wrappers OK\n");
    if (!FreeLibrary(sh)) ExitProcess(17);
    ExitProcess(0);
}
