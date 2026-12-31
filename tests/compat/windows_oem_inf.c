// SPDX-License-Identifier: MIT
// An INF is stored as oemN.inf and removed again. One of its sections writes a
// value. Another brings a driver of the kernel, so it changes nothing. Exit code 0, or the failed line.
#include <stdint.h>
typedef unsigned U;
typedef unsigned short W;
#define API(t) __declspec(dllimport) t __stdcall
API(int) SetupCopyOEMInfW(const W *, const W *, U, U, W *, U, U *, W **);
API(int) SetupUninstallOEMInfW(const W *, U, void *);
API(int) SetupUninstallOEMInfA(const char *, U, void *);
API(uintptr_t) CreateFileW(const W *, U, U, void *, U, U, uintptr_t);
API(int) WriteFile(uintptr_t, const void *, U, U *, void *);
API(int) CloseHandle(uintptr_t);
API(int) DeleteFileW(const W *);
API(U) GetFileAttributesW(const W *);
API(U) GetLastError(void);
API(void) InstallHinfSectionW(uintptr_t, uintptr_t, const W *, int);
API(U) RegGetValueW(uintptr_t, const W *, const W *, U, U *, void *, U *);
API(U) RegDeleteKeyW(uintptr_t, const W *);
__declspec(dllimport) __declspec(noreturn) void __stdcall ExitProcess(U);
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
#define SOURCE L"C:\\Users\\Public\\wxe-oem.inf"

void start(void) {
    static const char text[] = "[Version]\r\nSignature=\"$WINDOWS NT$\"\r\nProvider=WXE\r\n"
        "[DefaultInstall]\r\nAddReg=Plain\r\n[Plain]\r\nHKLM,Software\\WXE.Hinf,Plain,,x\r\n"
        "[Driver.NTamd64]\r\nAddReg=Never\r\n[Never]\r\nHKLM,Software\\WXE.Hinf,Never,,x\r\n"
        "[Driver.NTamd64.Services]\r\nAddService=wxehinf,,Service\r\n[Service]\r\nServiceType=1\r\nStartType=3\r\n";
    uintptr_t file = CreateFileW(SOURCE, 0x40000000, 0, 0, 2, 0x80, 0);
    U done, need = 0;
    CHECK(file != UINTPTR_MAX && WriteFile(file, text, sizeof text - 1, &done, 0) && CloseHandle(file));
    W path[260], *name = 0;
    CHECK(SetupCopyOEMInfW(SOURCE, 0, 0, 0, path, 260, &need, &name));
    U n = 0;
    while (path[n]) ++n;
    CHECK(need == n + 1 && name > path && name < path + n);
    CHECK(name[-1] == '\\' && name[0] == 'o' && name[1] == 'e' && name[2] == 'm');
    CHECK(GetFileAttributesW(path) != ~0u);
    // The same file keeps its name, a small buffer is refused.
    W again[260];
    CHECK(SetupCopyOEMInfW(SOURCE, 0, 0, 0, again, 260, 0, 0));
    for (U i = 0; i <= n; ++i) CHECK(again[i] == path[i]);
    CHECK(!SetupCopyOEMInfW(SOURCE, 0, 0, 0, again, 4, &need, 0) && GetLastError() == 122 && need == n + 1);
    CHECK(!SetupCopyOEMInfW(0, 0, 0, 0, 0, 0, 0, 0) && GetLastError() == 87);
    // Only such copies can be removed.
    CHECK(!SetupUninstallOEMInfA("machine.inf", 0, 0) && GetLastError() == 0xe000023c);
    CHECK(!SetupUninstallOEMInfA("oem1.inf\\..\\x", 0, 0) && GetLastError() == 0xe000023c);
    CHECK(SetupUninstallOEMInfW(name, 1, 0));
    CHECK(GetFileAttributesW(path) == ~0u);
    CHECK(!SetupUninstallOEMInfW(name, 1, 0) && GetLastError() == 2);
    const uintptr_t machine = (uintptr_t)(intptr_t)(int)0x80000002;
    InstallHinfSectionW(0, 0, L"Driver 128 " SOURCE, 0);
    CHECK(RegGetValueW(machine, L"Software\\WXE.Hinf", L"Never", 0xffff, 0, 0, 0) == 2);
    InstallHinfSectionW(0, 0, L"DefaultInstall 128 " SOURCE, 0);
    CHECK(!RegGetValueW(machine, L"Software\\WXE.Hinf", L"Plain", 0xffff, 0, 0, 0));
    CHECK(!RegDeleteKeyW(machine, L"Software\\WXE.Hinf"));
    CHECK(DeleteFileW(SOURCE));
    ExitProcess(0);
}
