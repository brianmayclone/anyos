// SPDX-License-Identifier: MIT
#include <stdint.h>
typedef uint32_t U;
typedef uint16_t W;
typedef uintptr_t H;
typedef struct { U tag, reserved; H number, high; } Variant;
#define API __declspec(dllimport)
API void ExitProcess(U);
API U GetLastError(void);
API U VariantToString(const Variant *, W *, U);
API H EvtCreateRenderContext(U, void *, U);
API int EvtClose(H);
API H EvtQuery(H, const W *, const W *, U);
API H CryptUIDlgSelectCertificateFromStore(H, H, const W *, const W *, U, U, void *);

void mainCRTStartup(void) {
    W dst[5] = {0, 0, 0, 0, 0xabcd};
    Variant n = {3, 0, (U)-42, 0};
    if (VariantToString(&n, dst, 4) || dst[0] != '-' || dst[1] != '4' ||
        dst[2] != '2' || dst[3] || dst[4] != 0xabcd)
        ExitProcess(1);
    if (!VariantToString(&n, dst, 3) || dst[0])
        ExitProcess(2);
    H c = EvtCreateRenderContext(0, 0, 1);
    if (!c || !EvtClose(c) || EvtClose(c) || GetLastError() != 6)
        ExitProcess(3);
    if (EvtQuery(0, L"Missing", 0, 1) || GetLastError() != 15007)
        ExitProcess(4);
    if (CryptUIDlgSelectCertificateFromStore(0, 0, 0, 0, 0, 0, 0) || GetLastError() != 87)
        ExitProcess(5);
    ExitProcess(0);
}
