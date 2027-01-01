// SPDX-License-Identifier: MIT
// A program brings its own dbghelp.dll along. Loaded while the program runs, it
// wins over the library of the system, by both spellings of its name.
// IMPORTS: the program imports it, so it is there from the start.
// Built by build-pe-own-dbghelp.sh for 32 and 64 bit, status 0 is success.
typedef unsigned U;
typedef unsigned short W;
typedef void *P;
#ifdef LIBRARY
__declspec(dllexport) int __stdcall OwnHelp(void) { return 42; }
int __stdcall DllMain(P module, U reason, P reserved) {
    (void)module, (void)reason, (void)reserved;
    return 1;
}
#else
#define API __declspec(dllimport) __stdcall
P API LoadLibraryW(const W *);
P API LoadLibraryA(const char *);
P API LoadLibraryExW(const W *, P, U);
P API GetModuleHandleW(const W *);
P API GetProcAddress(P, const char *);
__declspec(noreturn) void API ExitProcess(U);
#ifdef IMPORTS
__declspec(dllimport) int __stdcall OwnHelp(void);
#endif
void mainCRTStartup(void) {
#ifdef IMPORTS
    if (OwnHelp() != 42) ExitProcess(6);
#endif
    P help = LoadLibraryW(L"DbgHelp.dll");
    if (!help) ExitProcess(1);
    int(__stdcall *own)(void) = (void *)GetProcAddress(help, "OwnHelp");
    if (!own || own() != 42) ExitProcess(2);
    if (LoadLibraryA("dbghelp") != help) ExitProcess(3);
    if (GetModuleHandleW(L"dbghelp.dll") != help) ExitProcess(4);
    // Only the system directory is searched: the call succeeds, whatever the last error was.
    if (!LoadLibraryExW(L"dbghelp.dll", 0, 0x800)) ExitProcess(5);
    ExitProcess(0);
}
#endif
