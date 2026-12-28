// SPDX-License-Identifier: MIT
// A library of windows_console_events.c that sets a console handler and asks
// for other libraries while the loader calls its DllMain. PE32 and PE32+.
#include <stdint.h>
#define API __declspec(dllimport)
API int __stdcall SetConsoleCtrlHandler(int(__stdcall *)(unsigned), int);
API void __stdcall ExitProcess(unsigned);
API void *__stdcall GetModuleHandleW(const uint16_t *);
API void *__stdcall LoadLibraryW(const uint16_t *);
static int __stdcall on_event(unsigned event) {
    ExitProcess(10 + event);
    return 1;
}
int __stdcall start(void *self, unsigned reason, void *more) {
    (void)self, (void)more;
    if (reason != 1) return 1;
    return SetConsoleCtrlHandler(on_event, 1) && GetModuleHandleW(L"kernel32.dll") && LoadLibraryW(L"version.dll");
}
