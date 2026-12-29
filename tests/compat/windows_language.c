// SPDX-License-Identifier: MIT
// Programs see the language of the desktop. Run in a profile without a choice
// of its own under Control Panel. The exit status is 100 plus the primary
// language of the texts (107 German, 109 English), or the step that failed.
#include <stdint.h>
typedef uintptr_t H;
typedef uint32_t U;
typedef uint16_t C;
#define API __declspec(dllimport) __stdcall
API U GetLastError(void);
API void SetLastError(U);
API U GetUserDefaultLCID(void);
API C GetUserDefaultLangID(void);
API C GetUserDefaultUILanguage(void);
API int GetLocaleInfoW(U, U, C *, int);
API int CompareStringW(U, U, const C *, int, const C *, int);
API U FormatMessageW(U, const void *, U, U, C *, U, void *);
API H FindResourceW(H, const C *, const C *);
API H LoadResource(H, H);
API void *LockResource(H);
API C *GetCommandLineW(void);
API U GetModuleFileNameW(H, C *, U);
API int CreateProcessW(const C *, C *, void *, void *, int, U, void *, const C *, void *, void *);
API U WaitForSingleObject(H, U);
API int GetExitCodeProcess(H, U *);
API __declspec(noreturn) void ExitProcess(U);

static C path[300];
static H info[4];
static uint64_t startup[13];

void mainCRTStartup(void) {
    U ui = GetUserDefaultUILanguage(), user = GetUserDefaultLCID(), status = 0;
    C text[64], *line = GetCommandLineW();
    if ((ui & 0x3ff) != 9 && (ui & 0x3ff) != 7) ExitProcess(1);
    if (user != ui || GetUserDefaultLangID() != ui) ExitProcess(2);
    if (GetLocaleInfoW(0x400, 0x0e, text, 64) != 2 || text[0] != (ui == 0x407 ? ',' : '.')) ExitProcess(3);
    if (CompareStringW(user, 1, L"Test", -1, L"tEST", -1) != 2 ||
        CompareStringW(0x40c, 0, L"a", -1, L"b", -1) != 1 || CompareStringW(0xffff, 0, L"a", -1, L"b", -1))
        ExitProcess(4);
    if (CompareStringW(0x400, 1, L"Test", -1, L"tEST", -1) != 2 ||
        CompareStringW(0x800, 0, L"a", -1, L"b", -1) != 1 ||
        CompareStringW(0x10400, 0, L"Z", 1, L"a", 1) != 3) ExitProcess(11);
    SetLastError(0);
    if (CompareStringW(0x400, 0x80000000, L"a", 1, L"a", 1) || GetLastError() != 1004)
        ExitProcess(12);
    SetLastError(0);
    if (CompareStringW(0x1ffff, 0, L"a", 1, L"a", 1) || GetLastError() != 87)
        ExitProcess(13);
    if (!FormatMessageW(0x1200, 0, 5, ui, text, 64, 0)) ExitProcess(5);
    H found = FindResourceW(0, (const C *)7, (const C *)10);
    const char *data = found ? LockResource(LoadResource(0, found)) : 0;
    if (!data) ExitProcess(6);
    if (data[0] != (ui == 0x407 ? 'd' : 'e')) ExitProcess(7);
    int child = 0;
    for (; *line; ++line) child |= *line == '!';
    if (!child) { // The next program sees the same language.
        C command[] = L"language !";
        startup[0] = sizeof(H) == 8 ? 104 : 68;
        if (!GetModuleFileNameW(0, path, 300) ||
            !CreateProcessW(path, command, 0, 0, 0, 0, 0, 0, startup, info)) ExitProcess(8);
        if (WaitForSingleObject(info[0], 20000) || !GetExitCodeProcess(info[0], &status)) ExitProcess(9);
        if (status != 100 + (ui & 0x3ff)) ExitProcess(10);
    }
    ExitProcess(100 + (ui & 0x3ff));
}
