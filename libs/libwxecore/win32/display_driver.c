// SPDX-License-Identifier: MIT
// gdi32 entry points that talk to a Windows display driver, for PE32 and PE32+.
// They exist on every Windows. No such driver runs here, so they refuse with
// an NTSTATUS, and libraries that ask one for vendor data take their default.
#include "dispatcher.h"
enum { INVALID_PARAMETER = 0xc000000du, NOT_SUPPORTED = 0xc00000bbu };
typedef struct { uintptr_t dc; u32 adapter, luid[2], source; } OpenFromDc; // D3DKMT_OPENADAPTERFROMHDC

u32 WIN(D3DKMTOpenAdapterFromHdc, 4) D3DKMTOpenAdapterFromHdc(OpenFromDc *open) {
    if (!open || !open->dc) return INVALID_PARAMETER;
    open->adapter = open->luid[0] = open->luid[1] = open->source = 0;
    return NOT_SUPPORTED;
}
u32 WIN(D3DKMTEscape, 4) D3DKMTEscape(const void *escape) { return escape ? NOT_SUPPORTED : INVALID_PARAMETER; }
