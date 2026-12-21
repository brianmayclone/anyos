// SPDX-License-Identifier: MIT
#include <windows.h>
#include "windows_display_config.h"

void mainCRTStartup(void) {
    test_display_config(NULL);
    DEVMODEW mode = {.dmSize = sizeof(DEVMODEW)};
    if (!EnumDisplaySettingsW(NULL, ENUM_CURRENT_SETTINGS, &mode) ||
        !(mode.dmFields & DM_DISPLAYFREQUENCY) || mode.dmDisplayFrequency <= 1)
        ExitProcess(80);
    HMODULE gdi = LoadLibraryA("gdi32.dll");
    int (WINAPI *caps)(HDC, int) = (void *)GetProcAddress(gdi, "GetDeviceCaps");
    HDC dc = GetDC(NULL);
    if (!dc || !caps || (DWORD)caps(dc, VREFRESH) != mode.dmDisplayFrequency)
        ExitProcess(81);
    ReleaseDC(NULL, dc);
    ExitProcess(0);
}
