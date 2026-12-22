// SPDX-License-Identifier: MIT
// Disposable administrator guest only. Place a licensed ISScript11.Msi at
// C:\Session.msi. This installs the package and leaves the service installed.
// No separate server launch or pre-registration is required.
#include <stddef.h>
#include <stdint.h>

typedef uint32_t U;
typedef struct RotService RotService;
struct RotService {
    const struct {
        void *query, *add;
        U (__stdcall *release)(RotService *);
        void *dispatch[4];
        U (__stdcall *running_as_service)(RotService *);
    } *v;
};
#define API __declspec(dllimport) __stdcall
API U MsiInstallProductA(const char *, const char *);
API U CoInitializeEx(void *, U);
API void CoUninitialize(void);
API U CoCreateInstance(const U *, void *, U, const U *, RotService **);
API __declspec(noreturn) void ExitProcess(U);

static U activate(U context) {
    static const U clsid[] = {0x064cb054, 0x474e2518, 0x0020e8b2, 0x428c5249};
    static const U iid[]   = {0xa16ab1e1, 0x4df2377d, 0xf2c98a8d, 0xdc7d8583};
    RotService *service = NULL;
    U hr = CoCreateInstance(clsid, NULL, context, iid, &service);
    if (hr) return hr;
    if (!service) return 0x80004003; // E_POINTER
    hr = service->v->running_as_service(service);
    service->v->release(service);
    return hr;
}

void mainCRTStartup(void) {
    U status = MsiInstallProductA("C:\\Session.msi", "");
    if (status) ExitProcess(status);
    status = CoInitializeEx(NULL, 2);
    if (status > 1) ExitProcess(status);
    // Cold activation with CLSCTX_LOCAL_SERVER | CLSCTX_REMOTE_SERVER,
    // followed by another activation of the same local-only registration.
    status = activate(0x14);
    if (!status) status = activate(4);
    CoUninitialize();
    ExitProcess(status);
}
