// SPDX-License-Identifier: MIT
#include <stdint.h>
#define API __declspec(dllimport) __stdcall
API uint32_t LoadLibraryW(const uint16_t *);
API uint32_t LoadLibraryA(const char *);
API uint32_t LoadLibraryExW(const uint16_t *, uint32_t, uint32_t);
API uint32_t GetModuleHandleW(const uint16_t *);
API uint32_t GetLastError(void);
API __declspec(noreturn) void ExitProcess(uint32_t);
API uint16_t *PathFindExtensionW(const uint16_t *);
API void PathRemoveExtensionW(uint16_t *);
typedef uint16_t W;
API W *StrPBrkW(const W *, const W *);
API W *PathFindFileNameW(const W *);
API void PathStripPathW(W *);
API int PathRemoveFileSpecW(W *);
API int PathIsRootW(const W *);
API int PathStripToRootW(W *);
API W *PathCombineW(W *, const W *, const W *);
API int PathAppendW(W *, const W *);
API int PathCanonicalizeW(W *, const W *);
API void PathQuoteSpacesW(W *);
API void PathRemoveArgsW(W *);
API int PathIsDirectoryW(const W *);
API int PathFileExistsW(const W *);

static int equal(const W *a, const W *b) {
    while (*a && *a == *b)
        ++a, ++b;
    return *a == *b;
}
#include "windows_path_prefix.h"
void mainCRTStartup(void) {
    if (!test_path_prefix()) ExitProcess(22);
    if (!test_url_unescape()) ExitProcess(23);
    const W *text = L"ab\u03b1/c";
    if (StrPBrkW(text, L"/\u03b1") != text + 2 || StrPBrkW(text, L"a") != text ||
        StrPBrkW(text, L"A") || StrPBrkW(text, L"") || StrPBrkW(L"", L"ab"))
        ExitProcess(21);
    uint32_t cab = LoadLibraryA("cabinet.dll");
    if (!cab || LoadLibraryW(L"C:\\Windows\\SysWOW64\\cabinet.dll") != cab ||
        LoadLibraryA("C:/Windows/System32/CABINET") != cab ||
        GetModuleHandleW(L"c:\\windows\\syswow64\\cabinet.dll") != cab)
        ExitProcess(1);
    if (LoadLibraryA("D:\\Windows\\SysWOW64\\cabinet.dll") || GetLastError() != 126 ||
        LoadLibraryA("C:\\Windows\\SysWOW64\\x\\cabinet.dll") ||
        LoadLibraryA("C:\\Windows\\System32a\\cabinet.dll") ||
        LoadLibraryExW(L"C:\\Windows\\SysWOW64\\cabinet.dll", 0, 0x200))
        ExitProcess(2);
    uint16_t archive[] = L"C:\\dir.v1\\\u03b1.tar.gz";
    uint16_t plain[] = L"C:\\dir.v1\\no.ext here";
    uint16_t *suffix = archive + sizeof archive / sizeof archive[0] - 4;
    if (PathFindExtensionW(archive) != suffix ||
        PathFindExtensionW(plain) != plain + sizeof plain / sizeof plain[0] - 1)
        ExitProcess(3);
    PathRemoveExtensionW(archive);
    PathRemoveExtensionW(plain);
    if (*suffix || suffix[-1] != 'r' || PathFindExtensionW(archive) != suffix - 4 ||
        plain[sizeof plain / sizeof plain[0] - 2] != 'e')
        ExitProcess(4);
    W path[260];
    static W unc[] = L"\\\\srv\\share\\dir\\file";
    if (PathFindFileNameW(unc) != unc + 16 || PathFindFileNameW(0) ||
        !PathStripToRootW(unc) || !PathIsRootW(unc) || !equal(unc, L"\\\\srv\\share") ||
        PathRemoveFileSpecW(unc))
        ExitProcess(5);
    if (PathCombineW(path, L"C:\\Program Files\\kit", L"..\\app") != path ||
        !equal(path, L"C:\\Program Files\\app") || !PathAppendW(path, L"\\file.txt") ||
        !equal(path, L"C:\\Program Files\\app\\file.txt"))
        ExitProcess(6);
    PathQuoteSpacesW(path);
    if (!equal(path, L"\"C:\\Program Files\\app\\file.txt\""))
        ExitProcess(7);
    static W line[] = L"\"a b\" /x";
    PathRemoveArgsW(line);
    if (!equal(line, L"\"a b\"") || !PathCanonicalizeW(path, L"C:\\..\\.\\example") ||
        !PathRemoveFileSpecW(path) || !equal(path, L"C:\\") || PathRemoveFileSpecW(path))
        ExitProcess(8);
    if (!PathFileExistsW(L"C:\\Windows") || !PathIsDirectoryW(L"C:\\Windows") ||
        PathIsDirectoryW(L"C:\\Windows\\no-such-folder-626"))
        ExitProcess(9);
    PathStripPathW(archive);
    if (!equal(archive, L"\u03b1.tar"))
        ExitProcess(10);
    for (unsigned i = 0; i < 259; ++i)
        path[i] = 'a';
    path[259] = 0;
    if (PathAppendW(path, L"x") || path[258] != 'a' || path[259])
        ExitProcess(11);
    ExitProcess(0);
}
