// SPDX-License-Identifier: MIT
// PE32 module check. Build with i686-w64-mingw32-gcc-posix -Os -static -s.
#include <windows.h>
#include <stdio.h>
int main(void) {
    HMODULE dx = LoadLibraryW(L"dxgi.dll");
    if (!dx || !GetProcAddress(dx,"CreateDXGIFactory1")) return 1;
    SetLastError(0);
    HMODULE wm = LoadLibraryW(L"WMVCore.dll");
    DWORD err = GetLastError();
    char msg[128];
    sprintf(msg,"MEDIA2377 control=1 loaded=%u error=%lu",wm != NULL,err);
    OutputDebugStringA(msg);
    if(wm) FreeLibrary(wm);
    FreeLibrary(dx);
    return wm ? 0 : 2;
}
