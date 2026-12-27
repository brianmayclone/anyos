// SPDX-License-Identifier: MIT
// These native controls are supplied by the anyUI host on first creation.
// They need no DLL-local class registration. Reject groups we cannot offer.
#include <stdint.h>
#define API __declspec(dllexport)
__declspec(dllimport) void SetLastError(unsigned);
API void InitCommonControls(void) {}
API int InitCommonControlsEx(const unsigned *request) {
    if (!request || request[0] != 8) { SetLastError(87); return 0; }
    // Win95 bootstrap, standard classes, tab, progress, animation and link.
    if (request[1] != 255 && (request[1] & ~(8u | 32u | 128u | 0x4000u | 0x8000u))) {
        SetLastError(50);
        return 0;
    }
    InitCommonControls();
    return 1;
}
API int DllGetVersion(unsigned *out) {
    if (!out || (out[0] != 20 && out[0] != 32)) return (int)0x80070057;
    out[1] = 6;
    out[2] = out[3] = 0;
    out[4] = 1;
    if (out[0] == 32) {
        out[5] = out[6] = 0;
        out[7] = 6 << 16;
    }
    return 0;
}
