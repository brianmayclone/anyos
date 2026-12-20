// SPDX-License-Identifier: MIT
// Use a disposable guest. Supply windows_msi_payload.wxs compiled to C:\probe.msi.
#include <stdint.h>
typedef uint16_t Unit;
#define IMPORT __declspec(dllimport)
IMPORT unsigned MsiInstallProductW(const Unit *, const Unit *);
IMPORT unsigned MsiConfigureProductExW(const Unit *, int, int, const Unit *);
IMPORT unsigned MsiGetProductInfoW(const Unit *, const Unit *, Unit *, unsigned *);
IMPORT int MsiLocateComponentW(const Unit *, Unit *, unsigned *);
IMPORT int MsiQueryFeatureStateW(const Unit *, const Unit *);
IMPORT int MsiQueryProductStateW(const Unit *);
IMPORT unsigned MsiSetInternalUI(unsigned, uintptr_t *);
IMPORT unsigned MsiApplyPatchW(const Unit *, const Unit *, unsigned, const Unit *);
IMPORT unsigned MsiProvideAssemblyW(const Unit *, const Unit *, int, unsigned, Unit *, unsigned *);
IMPORT uintptr_t CreateFileW(const Unit *, unsigned, unsigned, void *, unsigned, unsigned, uintptr_t);
IMPORT int WriteFile(uintptr_t, const void *, unsigned, unsigned *, void *);
IMPORT int CloseHandle(uintptr_t);
IMPORT int DeleteFileW(const Unit *);
IMPORT unsigned GetFileAttributesW(const Unit *);
IMPORT __declspec(noreturn) void ExitProcess(unsigned);
#define PRODUCT L"{3BDB6920-8A74-46C9-BDE8-AB876113ADB1}"
#define FILE L"C:\\Program Files (x86)\\MsiDemo\\hello.txt"
#define MSI L"C:\\probe.msi"
#define ASSEMBLY L"Example, Version=1.0.0.0"
#define PUBLISHED L"C:\\Windows\\Installer\\wxe-assemblies.tsv"
static void check_patches_and_assemblies(void) {
    if (MsiApplyPatchW(L"C:\\missing.msp",0,0,0)!=1635 || MsiApplyPatchW(MSI,0,0,0)!=1636)
        ExitProcess(20);
    static const Unit entry[] = L"\ufeff" ASSEMBLY L"\t\t0\t" FILE;
    uintptr_t f=CreateFileW(PUBLISHED,0x40000000u,0,0,1,0,0);
    unsigned n;
    if (f==UINTPTR_MAX || !WriteFile(f,entry,sizeof(entry)-2,&n,0) || n!=sizeof(entry)-2 ||
        !CloseHandle(f)) ExitProcess(21);
    Unit value[256];
    n=256;
    if (MsiProvideAssemblyW(ASSEMBLY,0,-1,1,value,&n)!=2) ExitProcess(22);
    n=1;
    if (MsiProvideAssemblyW(ASSEMBLY,0,-1,0,value,&n)!=234 || n!=sizeof(FILE)/2-1)
        ExitProcess(23);
    n=256;
    if (MsiProvideAssemblyW(ASSEMBLY,0,-1,0,value,&n)) ExitProcess(24);
    for (unsigned i=0;i<sizeof(FILE)/2;++i) if(value[i]!=FILE[i]) ExitProcess(25);
    if (!DeleteFileW(PUBLISHED)) ExitProcess(26);
}
void mainCRTStartup(void) {
    uintptr_t owner = 42;
    if (MsiSetInternalUI(2, &owner) != 1 || owner != 0 ||
        MsiSetInternalUI(0, &owner) != 2 || owner != 42 || MsiSetInternalUI(1, 0) != 2)
        ExitProcess(11);
    if (MsiQueryProductStateW(PRODUCT) != -1) ExitProcess(12);
    if (MsiLocateComponentW(PRODUCT, 0, 0) != -1) ExitProcess(13);
    if (GetFileAttributesW(FILE) != UINT32_MAX) ExitProcess(1);
    if (MsiInstallProductW(MSI, L"TRANSFORMS=missing.mst") != 1639) ExitProcess(2);
    if (GetFileAttributesW(FILE) != UINT32_MAX) ExitProcess(3);
    if (MsiConfigureProductExW(PRODUCT, 0, 2, 0) != 1605) ExitProcess(4);
    if (MsiInstallProductW(MSI, L"ADDLOCAL=Absent") != 1606) ExitProcess(27);
    if (GetFileAttributesW(FILE) != UINT32_MAX) ExitProcess(28);
    unsigned result = MsiInstallProductW(MSI,
        L"PUBLIC_FLAG=1 REBOOT=ReallySuppress MSIRESTARTMANAGERCONTROL=Disable MSIFASTINSTALL=7 ADDLOCAL=\"Main\"");
    if (result) ExitProcess(result);
    if (GetFileAttributesW(FILE) == UINT32_MAX) ExitProcess(6);
    check_patches_and_assemblies();
    if (MsiQueryProductStateW(PRODUCT) != 5) ExitProcess(14);
    if (MsiQueryFeatureStateW(PRODUCT, L"Main") != 3 ||
        MsiQueryFeatureStateW(PRODUCT, L"NoSuchFeature") != -1) ExitProcess(15);
    Unit value[256];
    unsigned n = 256;
    if (MsiGetProductInfoW(PRODUCT, L"LocalPackage", value, &n) ||
        GetFileAttributesW(value) == UINT32_MAX) ExitProcess(16);
    n = 256;
    if (MsiGetProductInfoW(PRODUCT, L"InstalledProductName", value, &n) || n != 14)
        ExitProcess(17);
    for (unsigned i=0; i<=n; ++i) if (value[i] != L"anyOS MSI Demo"[i]) ExitProcess(18);
#ifdef WXE_INSTALLED_MSI_DEMO
    // Leave the product available for PE32/PE64 inventory probes.
    ExitProcess(0);
#endif
    if (MsiInstallProductW(MSI, 0) != 0) ExitProcess(7);
    if (MsiConfigureProductExW(PRODUCT, 0, 2, L"REMOVE=ALL")) ExitProcess(8);
    if (GetFileAttributesW(FILE) != UINT32_MAX) ExitProcess(9);
    if (MsiConfigureProductExW(PRODUCT, 0, 2, 0) != 1605) ExitProcess(10);
    if (MsiQueryProductStateW(PRODUCT) != -1) ExitProcess(19);
    ExitProcess(0);
}
