// SPDX-License-Identifier: MIT
// Names of the old msvcrt.dll that the Universal CRT no longer has, for PE32.
#include "runtime.h"
void _set_app_type(int);
int _itow_s(int, u16 *, size_t, int);

CRT void __set_app_type(int type) { _set_app_type(type); }
// 33 characters hold every number in every base.
CRT u16 *_itow(int value, u16 *out, int base) {
    _itow_s(value, out, 33, base);
    return out;
}
CRT const u16 *wcsstr(const u16 *text, const u16 *part) {
    for (;; ++text) {
        size_t n = 0;
        while (part[n] && part[n] == text[n]) ++n;
        if (!part[n]) return text;
        if (!*text) return NULL;
    }
}
