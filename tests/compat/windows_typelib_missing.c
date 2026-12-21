// SPDX-License-Identifier: MIT
// Build with MinGW x64, -ffreestanding -nostdlib -Wl,-e,mainCRTStartup -lkernel32.
#include <windows.h>
#include <oleauto.h>

void mainCRTStartup(void) {
    HMODULE library = LoadLibraryW(L"oleaut32.dll");
    FARPROC named = GetProcAddress(library, "LoadRegTypeLib");
    if (!named || GetProcAddress(library, MAKEINTRESOURCEA(162)) != named) ExitProcess(1);
    HRESULT (WINAPI *lookup)(REFGUID, WORD, WORD, LCID, ITypeLib **) = (void *)named;
    static const GUID id = {0x728a5031,0x345f,0x4698,{0xab,0x9c,0x73,0x1d,0xc0,0x4f,0x41,0x24}};
    ITypeLib *result = (void*)1;
    if (lookup(&id, 1, 0, 0, &result) != TYPE_E_LIBNOTREGISTERED || result) ExitProcess(2);
    if (lookup(&id, 1, 0, 0, NULL) != E_INVALIDARG) ExitProcess(3);
    ExitProcess(0);
}
