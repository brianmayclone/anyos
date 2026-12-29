// SPDX-License-Identifier: MIT
// Capture the first guest tick before any file I/O in the installed process.
typedef unsigned int U;
#define API __declspec(dllimport) __stdcall
API U GetTickCount(void);
API U CreateFileW(const unsigned short *, U, U, void *, U, U, U);
API int WriteFile(U, const void *, U, U *, void *);
API int CloseHandle(U);
API __declspec(noreturn) void ExitProcess(U);

#ifdef SHOW_DIALOG
API int MessageBoxW(U, const unsigned short *, const unsigned short *, U);
#endif

void mainCRTStartup(void) {
    U tick = GetTickCount();
    U file = CreateFileW(L"C:\\ns-entry.bin", 0x40000000, 0, 0, 1, 0x80, 0);
    if (file == ~0u) ExitProcess(21);
    U written = 0;
    int ok = WriteFile(file, &tick, sizeof tick, &written, 0);
    if (!CloseHandle(file) || !ok || written != sizeof tick) ExitProcess(22);
#ifdef SHOW_DIALOG
    if (MessageBoxW(0, L"Installed test program is running.", L"anyOS NSIS test", 0) != 1)
        ExitProcess(23);
#endif
    ExitProcess(0);
}
