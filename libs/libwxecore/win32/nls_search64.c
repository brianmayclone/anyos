// SPDX-License-Identifier: MIT
// PE32+: the checks of old pointers and other calls of old programs.
#include "dispatcher.h"
#define EXPORT __declspec(dllexport)

static int fail(u32 error, int result) {
    SetLastError(error);
    return result;
}

// Older code asks before it reads. The answer covers one page at a time.
DISPATCH_IMPORT int IsBadReadPtr(const void *, uintptr_t);
static int bad_string(const void *text, uintptr_t limit, uintptr_t unit) {
    uintptr_t at = (uintptr_t)text;
    if (!limit) return 0;
    if (!at) return 1;
    for (uintptr_t checked = 0; limit--; at += unit) {
        if (at + unit > checked) {
            if (IsBadReadPtr((const void *)at, unit)) return 1;
            checked = ((at + unit - 1) | 4095) + 1;
        }
        if (unit == 1 ? !*(const char *)at : !*(const u16 *)at) break;
    }
    return 0;
}
EXPORT int IsBadStringPtrA(const char *text, uintptr_t limit) { return bad_string(text, limit, 1); }
EXPORT int IsBadStringPtrW(const u16 *text, uintptr_t limit) { return bad_string(text, limit, 2); }
