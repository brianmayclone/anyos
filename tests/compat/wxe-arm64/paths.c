// SPDX-License-Identifier: MIT
// DOS paths are normalized before translating them to guest paths.
typedef unsigned short WCHAR;
#define IMPORT __declspec(dllimport)
IMPORT WCHAR *PathCombineW(WCHAR *, const WCHAR *, const WCHAR *);
IMPORT int PathAppendW(WCHAR *, const WCHAR *);
IMPORT WCHAR *PathFindFileNameW(const WCHAR *);
IMPORT WCHAR *PathFindExtensionW(const WCHAR *);
IMPORT int PathRemoveFileSpecW(WCHAR *);
IMPORT int PathIsRelativeW(const WCHAR *);
IMPORT int PathMatchSpecW(const WCHAR *, const WCHAR *);
IMPORT int PathFileExistsW(const WCHAR *);
IMPORT int PathIsDirectoryW(const WCHAR *);
IMPORT char *PathCombineA(char *, const char *, const char *);
IMPORT int PathMatchSpecA(const char *, const char *);
IMPORT __declspec(noreturn) void ExitProcess(unsigned);

static int same(const WCHAR *a, const WCHAR *b) {
    while (*a && *a == *b) { a++; b++; }
    return *a == *b;
}

void mainCRTStartup(void) {
    WCHAR path[260];
    if (PathCombineW(path, L"C:\\Windows\\Temp", L"..\\System32") != path ||
        !same(path, L"C:\\Windows\\System32") || PathIsRelativeW(path)) ExitProcess(61);
    if (!PathIsDirectoryW(path) || !PathAppendW(path, L"kernel32.dll") ||
        !PathFileExistsW(path) || PathIsDirectoryW(path)) ExitProcess(62);
    const WCHAR *leaf = PathFindFileNameW(path);
    if (!same(leaf, L"kernel32.dll") || !same(PathFindExtensionW(path), L".dll") ||
        !PathMatchSpecW(leaf, L"*.DLL") || PathMatchSpecW(leaf, L"*.exe")) ExitProcess(63);
    if (!PathRemoveFileSpecW(path) || !same(path, L"C:\\Windows\\System32"))
        ExitProcess(64);
    char narrow[260];
    if (PathCombineA(narrow, "C:\\one", "..\\two.txt") != narrow ||
        !PathMatchSpecA(narrow, "C:\\TWO.TXT")) ExitProcess(65);
    ExitProcess(42);
}
