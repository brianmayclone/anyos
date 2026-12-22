// SPDX-License-Identifier: MIT
// The PE32 client imports the wide entry point from SHFOLDER, not SHELL32.
// Resolve only the ANSI entry point at runtime, as legacy game DLLs do.
#include <stdint.h>
typedef uint32_t U;
typedef uint16_t W;
#define API __declspec(dllimport) __stdcall
API __declspec(noreturn) void ExitProcess(U);
API U LoadLibraryA(const char *);
API void *GetProcAddress(U, const char *);
API int FreeLibrary(U);
API U SHGetFolderPathW(U, U, U, U, W *);
typedef U (__stdcall *Ansi)(U, U, U, U, char *);

static U probe(void) {
    U module = LoadLibraryA("shfolder.dll");
    if (!module) return 1;
    Ansi ansi = GetProcAddress(module, "SHGetFolderPathA");
    if (!ansi) return 2;
    static const struct { U folder; const char *path; } cases[] = {
        {37, "C:\\Windows\\SysWOW64"},
        {38, "C:\\Program Files (x86)"},
        {5 | 0x4000, "C:\\Users\\Default\\Documents"}
    };
    W wide[260];
    char narrow[260];
    for (U i = 0; i < sizeof cases / sizeof *cases; ++i) {
        if (SHGetFolderPathW(0, cases[i].folder, 0, 0, wide)) return 10+i;
        if (ansi(0, cases[i].folder, 0, 0, narrow)) return 20+i;
        for (U j = 0;; ++j) {
            if (wide[j] != (W)cases[i].path[j] || narrow[j] != cases[i].path[j]) return 30+i;
            if (!cases[i].path[j]) break;
        }
    }
    if (SHGetFolderPathW(0, 0xff, 0, 0, wide) != 0x80070057 || wide[0]) return 40;
    if (ansi(0, 0xff, 0, 0, narrow) != 0x80070057 || narrow[0]) return 41;
    if (!FreeLibrary(module)) return 42;
    return SHGetFolderPathW(0, 37, 0, 0, wide) ? 43 : 0;
}
void mainCRTStartup(void) { ExitProcess(probe()); }
