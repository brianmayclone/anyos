// SPDX-License-Identifier: MIT
// PE32: the directory of SetDllDirectory, processors as the service of a
// 32-bit program asks for them, and calls for traces and devices that fail
// with an error instead of ending the program.
#include <stdint.h>
typedef uint32_t u32;
typedef uint16_t u16;
#define API(ret, name, ...) __declspec(dllimport) ret __stdcall name(__VA_ARGS__)
API(void, ExitProcess, u32) __attribute__((noreturn));
API(u32, GetLastError, void);
API(int, SetDllDirectoryW, const u16 *);
API(int, SetDllDirectoryA, const char *);
API(u32, GetDllDirectoryW, u32, u16 *);
API(int, CreateDirectoryW, const u16 *, void *);
API(int, CopyFileW, const u16 *, const u16 *, int);
API(int, DeleteFileW, const u16 *);
API(u32, GetModuleFileNameW, u32, u16 *, u32);
API(u32, LoadLibraryW, const u16 *);
API(int, FreeLibrary, u32);
API(u32, GetCurrentProcess, void);
API(int, GetLogicalProcessorInformationEx, u32, void *, u32 *);
API(int, OpenProcessToken, u32, u32, u32 *);
API(int, GetTokenInformation, u32, u32, void *, u32, u32 *);
API(int, SetTokenInformation, u32, u32, const void *, u32);
API(u32, CertOpenSystemStoreW, u32, const u16 *);
API(int, CertCloseStore, u32, u32);
API(u32, GetModuleFileNameExW, u32, u32, u16 *, u32);
API(uint64_t, OpenTraceA, void *);
API(u32, CloseTrace, uint64_t);
API(u32, CM_Locate_DevNodeA, u32 *, const char *, u32);
#define CHECK(code, ok) do { if (!(ok)) ExitProcess(code); } while (0)

static int same(const u16 *a, const u16 *b) {
    while (*a && *a == *b) ++a, ++b;
    return *a == *b;
}
static _Alignas(8) unsigned char info[8192];

void entry(void) {
    u16 path[260];
    CHECK(1, GetDllDirectoryW(260, path) == 0 && !path[0]);
    CreateDirectoryW(L"C:\\wxe-dlls", 0);
    CHECK(2, CopyFileW(L"C:\\plugin32.dll", L"C:\\wxe-dlls\\wxeonly.dll", 0));
    CHECK(3, !LoadLibraryW(L"wxeonly.dll") && GetLastError() == 126);
    CHECK(4, SetDllDirectoryW(L"C:\\wxe-dlls"));
    CHECK(5, GetDllDirectoryW(0, 0) == 12 && GetDllDirectoryW(260, path) == 11 && same(path, L"C:\\wxe-dlls"));
    u32 module = LoadLibraryW(L"wxeonly.dll");
    CHECK(6, module && GetModuleFileNameW(module, path, 260) && same(path, L"C:\\wxe-dlls\\wxeonly.dll"));
    CHECK(7, GetModuleFileNameExW(GetCurrentProcess(), module, path, 260) == 23);
    CHECK(8, FreeLibrary(module) && SetDllDirectoryA(0) && GetDllDirectoryW(260, path) == 0);
    CHECK(9, !LoadLibraryW(L"wxeonly.dll"));
    DeleteFileW(L"C:\\wxe-dlls\\wxeonly.dll");

    u32 size = 0, cores = 0, at = 0;
    CHECK(10, !GetLogicalProcessorInformationEx(0xffff, 0, &size) && GetLastError() == 122 && size <= sizeof info);
    CHECK(11, GetLogicalProcessorInformationEx(0xffff, info, &size));
    while (at < size) {
        const u32 *row = (const u32 *)(info + at);
        CHECK(12, row[1] == (row[0] == 4 ? 76 : row[0] == 2 ? 52 : 44));
        cores += row[0] == 0;
        if (row[0] == 4) CHECK(13, info[at + 33] == cores && *(const u32 *)(info + at + 72));
        at += row[1];
    }
    CHECK(14, at == size && cores);

    u32 token, session = 99, used;
    CHECK(15, OpenProcessToken(GetCurrentProcess(), 0x188, &token) && GetTokenInformation(token, 12, &session, 4, &used));
    CHECK(16, SetTokenInformation(token, 12, &session, 4));
    ++session;
    CHECK(17, !SetTokenInformation(token, 12, &session, 4) && GetLastError() == 1314);
    u32 store = CertOpenSystemStoreW(0, L"Root");
    CHECK(18, store && CertCloseStore(store, 0));
    CHECK(19, OpenTraceA(info) == UINT64_MAX && GetLastError() == 50 && CloseTrace(UINT64_MAX) == 6);
    CHECK(20, CM_Locate_DevNodeA(&used, 0, 0) == 13);
    ExitProcess(0);
}
