// SPDX-License-Identifier: MIT
// Use a disposable guest. Supply windows_msi_payload.wxs compiled to C:\probe.msi.
#include <stdint.h>
typedef uint16_t Unit;
#define IMPORT __declspec(dllimport)
IMPORT unsigned MsiInstallProductW(const Unit *, const Unit *);
IMPORT unsigned MsiConfigureProductExW(const Unit *, int, int, const Unit *);
IMPORT unsigned GetFileAttributesW(const Unit *);
IMPORT __declspec(noreturn) void ExitProcess(unsigned);
#define PRODUCT L"{3BDB6920-8A74-46C9-BDE8-AB876113ADB1}"
#define FILE L"C:\\Program Files (x86)\\MsiDemo\\hello.txt"
#define MSI L"C:\\probe.msi"
void mainCRTStartup(void) {
    if (GetFileAttributesW(FILE) != UINT32_MAX) ExitProcess(1);
    if (MsiInstallProductW(MSI, L"UNSUPPORTED=1") != 1639) ExitProcess(2);
    if (GetFileAttributesW(FILE) != UINT32_MAX) ExitProcess(3);
    if (MsiConfigureProductExW(PRODUCT, 0, 2, 0) != 1605) ExitProcess(4);
    unsigned result = MsiInstallProductW(MSI, 0);
    if (result) ExitProcess(result);
    if (GetFileAttributesW(FILE) == UINT32_MAX) ExitProcess(6);
    if (MsiInstallProductW(MSI, 0) != 1638) ExitProcess(7);
    if (MsiConfigureProductExW(PRODUCT, 0, 2, L"REMOVE=ALL")) ExitProcess(8);
    if (GetFileAttributesW(FILE) != UINT32_MAX) ExitProcess(9);
    if (MsiConfigureProductExW(PRODUCT, 0, 2, 0) != 1605) ExitProcess(10);
    ExitProcess(0);
}
