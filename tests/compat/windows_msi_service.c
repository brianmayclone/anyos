// SPDX-License-Identifier: MIT
// Use a clean test guest. Build windows_msi_payload.wxs as C:\service.msi.
#include <stdint.h>
typedef uint32_t U;
typedef uintptr_t H;
typedef uint16_t W;
#define API __declspec(dllimport) __stdcall
H API OpenSCManagerW(const W *, const W *, U);
H API OpenServiceW(H, const W *, U);
int API QueryServiceStatus(H, U *);
int API QueryServiceConfigW(H, void *, U, U *);
int API StartServiceW(H, U, const W **);
int API CloseServiceHandle(H);
U API GetLastError(void);
U API GetFileAttributesW(const W *);
void API Sleep(U);
__declspec(noreturn) void API ExitProcess(U);

// SERVICE_STOPPED can precede release of the dispatcher's process record.
// Retry only the explicit already-running status during that transition.
static int start(H service, U count, const W **args) {
    for (U i = 0; i < 50; ++i) {
        if (StartServiceW(service, count, args)) return 1;
        if (GetLastError() != 1056) break;
        Sleep(10);
    }
    return 0;
}
static int stopped(H service) {
    U status[7];
    for (U i = 0; i < 500; ++i) {
        if (!QueryServiceStatus(service, status) || status[0] != 16) return 0;
        if (status[1] == 1) return !status[3];
        Sleep(20);
    }
    return 0;
}
static void check(int ok, U code) { if (!ok) ExitProcess(code); }

void mainCRTStartup(void) {
    H manager = OpenSCManagerW(0, 0, 1);
    check(manager != 0, 1);
    H service = OpenServiceW(manager, L"MSIServer", 0x15);
    check(service != 0, 2);
    U cfg[256], needed;
    check(QueryServiceConfigW(service, cfg, sizeof cfg, &needed) &&
          cfg[0] == 16 && cfg[1] == 3 && stopped(service), 3);
    const W *file = L"C:\\Program Files (x86)\\MsiDemo\\hello.txt";
    check(GetFileAttributesW(file) == UINT32_MAX, 4);
    check(start(service, 0, 0) && stopped(service), 5);
    const W *install[] = {L"/i", L"C:\\service.msi"};
    check(start(service, 2, install), 6);
    check(stopped(service) && GetFileAttributesW(file) != UINT32_MAX, 7);
    const W *remove[] = {L"/x", L"{3BDB6920-8A74-46C9-BDE8-AB876113ADB1}"};
    check(start(service, 2, remove), 8);
    check(stopped(service) && GetFileAttributesW(file) == UINT32_MAX, 9);
    check(CloseServiceHandle(service) && CloseServiceHandle(manager), 10);
    ExitProcess(0);
}
