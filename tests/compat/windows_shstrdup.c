// SPDX-License-Identifier: MIT
// MinGW -ffreestanding -nostdlib -Wl,-e,mainCRTStartup -lshlwapi -lole32 -lkernel32
#include <windows.h>
#include <shlwapi.h>

void mainCRTStartup(void) {
    WCHAR src[] = {L'A', 0x00fc, 0xd83c, 0xdf0d, 0};
    WCHAR *copy = NULL;
    if (SHStrDupW(src, &copy) != S_OK || !copy || copy == src) ExitProcess(1);
    for (unsigned i = 0; i < sizeof src / sizeof src[0]; i++)
        if (copy[i] != src[i]) ExitProcess(2);
    copy[0] = L'B';
    if (src[0] != L'A') ExitProcess(3);
    CoTaskMemFree(copy);
    copy = NULL;
    if (SHStrDupW(L"", &copy) != S_OK || !copy || *copy) ExitProcess(4);
    CoTaskMemFree(copy);
    ExitProcess(0);
}
