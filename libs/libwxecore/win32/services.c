// SPDX-License-Identifier: MIT
// services.exe. Starts the automatic services of the WXE prefix once per
// boot, as Windows does. Each service keeps running on its own afterwards.
#include <stdint.h>
typedef uint16_t W;
typedef unsigned U;
typedef uintptr_t H;
#define API __declspec(dllimport)
API long RegOpenKeyExW(H, const W *, U, U, H *);
API long RegEnumKeyExW(H, U, W *, U *, U *, W *, U *, void *);
API long RegQueryValueExW(H, const W *, U *, U *, void *, U *);
API long RegCloseKey(H);
API H OpenSCManagerW(const W *, const W *, U);
API H OpenServiceW(H, const W *, U);
API int StartServiceW(H, U, const W **);
API int CloseServiceHandle(H);
API __declspec(noreturn) void ExitProcess(U);

static U number(H key, const W *name) {
    U type, value = 0, bytes = sizeof value;
    return !RegQueryValueExW(key, name, 0, &type, &value, &bytes) && type == 4 && bytes == 4 ? value : 0;
}

void mainCRTStartup(void) {
    H root, manager = OpenSCManagerW(0, 0, 1);
    if (!manager || RegOpenKeyExW(0x80000002u, L"SYSTEM\\CurrentControlSet\\Services", 0, 0x20119, &root))
        ExitProcess(0);
    // Delayed services follow all others. A failed start is not retried,
    // and never prevents the next service from starting.
    U failed = 0;
    for (U delayed = 0; delayed < 2; ++delayed) {
        for (U i = 0;; ++i) {
            W name[257];
            U length = 257;
            H key;
            long error = RegEnumKeyExW(root, i, name, &length, 0, 0, 0, 0);
            if (error == 259)
                break;
            if (error) {
                ++failed;
                break;
            }
            if (RegOpenKeyExW(root, name, 0, 0x20119, &key))
                continue;
            int due = number(key, L"Type") == 16 && number(key, L"Start") == 2 &&
                      !!number(key, L"DelayedAutostart") == (int)delayed;
            RegCloseKey(key);
            if (!due)
                continue;
            H service = OpenServiceW(manager, name, 0x10);
            if (!service || !StartServiceW(service, 0, 0))
                ++failed;
            if (service)
                CloseServiceHandle(service);
        }
    }
    RegCloseKey(root);
    CloseServiceHandle(manager);
    ExitProcess(failed);
}
