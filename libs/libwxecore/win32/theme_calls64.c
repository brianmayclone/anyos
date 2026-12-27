// SPDX-License-Identifier: MIT
// PE32+: themes and UI Automation of windows without either.
#include "calls64.h"

EXPORT u32 UiaHostProviderFromHwnd(Handle window, void **out) {
    if (!out) return 0x80070057;
    *out = NULL;
    return IsWindow(window) ? 0x80004001 : 0x80070006;
}
