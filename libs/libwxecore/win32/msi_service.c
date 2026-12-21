// SPDX-License-Identifier: MIT
// Demand-start SCM endpoint for one Windows Installer operation. The service
// dispatcher validates the caller. MSI executes via the ordinary WXE worker.
#include <stdint.h>
typedef uint16_t W;
typedef unsigned U;
typedef uintptr_t H;
typedef struct { const W *name; void (*main)(U, W **); } Entry;
#define API __declspec(dllimport)
API int StartServiceCtrlDispatcherW(const Entry *);
API H RegisterServiceCtrlHandlerW(const W *, void (*)(U));
API int SetServiceStatus(H, const U *);
API U MsiEnumProductsW(U, W *);
API U MsiInstallProductW(const W *, const W *);
API U MsiConfigureProductExW(const W *, int, int, const W *);
API U GetLastError(void);
API __declspec(noreturn) void ExitProcess(U);

static const W name[] = L"msiserver";
static U result = 1067;
static void control(U code) { (void)code; } // No interruptible controls.

static U request(U argc, W **argv) {
    if (argc == 1) {
        // Check the installed-product catalog. An empty catalog is valid.
        W guid[39];
        U status = MsiEnumProductsW(0, guid);
        return status == 259 ? 0 : status;
    }
    if (argc != 3 || argv[1][0] != '/' || !argv[1][1] || argv[1][2])
        return 1639;
    const W *arg = argv[2];
    switch (argv[1][1]) {
    case 'i': case 'I':
        if ((arg[0] != 'C' && arg[0] != 'c') || arg[1] != ':' || arg[2] != '\\')
            return 1619;
        return MsiInstallProductW(arg, 0);
    case 'x': case 'X':
        return MsiConfigureProductExW(arg, 0, 2, 0);
    default: return 1639;
    }
}
static void run(U count, W **args) {
    H handler = RegisterServiceCtrlHandlerW(name, control);
    U status[7] = {16, 4}; // SERVICE_WIN32_OWN_PROCESS, SERVICE_RUNNING
    if (!handler || !SetServiceStatus(handler, status)) {
        result = GetLastError();
        return;
    }
    result = request(count, args);
    status[1] = 1;
    status[3] = result;
    SetServiceStatus(handler, status);
}
void mainCRTStartup(void) {
    static const Entry table[] = {{name, run}, {0, 0}};
    ExitProcess(StartServiceCtrlDispatcherW(table) ? result : GetLastError());
}
