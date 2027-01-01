// SPDX-License-Identifier: MIT
// Replacement for the Windows graphics service in the startup timeout test.
// Reaching ExitProcess would mean the watchdog did not stop us.
__declspec(dllimport) void __stdcall Sleep(unsigned);
__declspec(dllimport) void __stdcall ExitProcess(unsigned);
void mainCRTStartup(void) {
    Sleep(180000);
    ExitProcess(42);
}
