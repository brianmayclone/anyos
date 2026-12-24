// SPDX-License-Identifier: MIT
// PE32+: themes and UI Automation of windows without either.
#include "calls64.h"

EXPORT u32 DrawThemeText(Handle theme, Handle dc, int part, int state, const u16 *text, int n, u32 flags, u32 more, const Rect *box) {
    (void)theme, (void)dc, (void)part, (void)state, (void)n, (void)flags, (void)more;
    return text && box ? 0x80070006 : 0x80004003; // Without a theme there is no valid handle.
}
EXPORT u32 GetThemeSysColor(Handle theme, int color) { return (void)theme, GetSysColor(color); }
EXPORT u32 EnableThemeDialogTexture(Handle window, u32 flags) {
    (void)flags;
    return IsWindow(window) ? 0x80004001 : 0x80070006;
}
EXPORT u32 UiaHostProviderFromHwnd(Handle window, void **out) {
    if (!out) return 0x80070057;
    *out = NULL;
    return IsWindow(window) ? 0x80004001 : 0x80070006;
}
