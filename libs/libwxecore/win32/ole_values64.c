// SPDX-License-Identifier: MIT
// PE32+: hash values, colors and pictures of OLE Automation.
#include "calls64.h"
u32 GetCurrentProcessId(void);

// The value only has to be equal for names that differ in case. Bits 16 to
// 23 tell the kind of system, as documented for LHashValOfNameSys.
EXPORT u32 LHashValOfNameSys(int system, u32 locale, const u16 *name) {
    u32 hash = 0x0deadbee;
    (void)locale;
    if (!name) return 0;
    for (; *name; ++name) hash = hash * 37 + (*name >= 'A' && *name <= 'Z' ? *name + 32u : *name);
    return (u32)(system & 3) << 20 | (hash % 65599 & 0xffff);
}
EXPORT u32 OleTranslateColor(u32 color, Handle palette, u32 *out) {
    (void)palette;
    u32 kind = color >> 24, value = color & 0xffffff;
    if (kind == 0x80) {
        if ((color & 0xffff) > 30) return 0x80070057;
        value = GetSysColor((int)(color & 0xffff));
    } else if (kind > 2) return 0x80070057;
    else if (kind == 1) return 0x80070057; // an index into a palette
    if (out) *out = value;
    return 0;
}
EXPORT u32 OleLoadPictureFile(const void *name, void **out) {
    (void)name;
    if (!out) return 0x80004003;
    *out = NULL;
    return 0x800a01e1; // CTL_E_INVALIDPICTURE
}
// Names this process for as long as it runs.
EXPORT u32 CoGetCurrentProcess(void) { return GetCurrentProcessId(); }
