// SPDX-License-Identifier: MIT
// anyOS composites native host windows. There is no DWM redirection
// surface, timing queue, or independent DWM cloaking state in WXE.
DISPATCH_IMPORT u32 __stdcall GetSysColor(int);
u32 WIN(DwmIsCompositionEnabled, 4) DwmIsCompositionEnabled(int *enabled) {
    if (!enabled) return 0x80070057;
    *enabled = 0;
    return 0;
}
// Since Windows 8 the call has no effect and reports success.
u32 WIN(DwmEnableComposition, 4) DwmEnableComposition(u32 action) {
    (void)action;
    return 0;
}
u32 WIN(DwmFlush, 0) DwmFlush(void) {
    return 0x80263001; // DWM_E_COMPOSITIONDISABLED
}
// Callers take the rate of the display instead.
u32 WIN(DwmGetCompositionTimingInfo, 8) DwmGetCompositionTimingInfo(uintptr_t h, void *info) {
    (void)h;
    return info ? 0x80263001 : 0x80070057;
}
// The color for frames is that of selected entries, without any glass.
u32 WIN(DwmGetColorizationColor, 8) DwmGetColorizationColor(u32 *color, int *opaque) {
    if (!color || !opaque) return 0x80070057;
    const u32 rgb = GetSysColor(13);
    *color = 0xff000000u | (rgb & 255) << 16 | (rgb & 0xff00) | (rgb >> 16 & 255);
    *opaque = 1;
    return 0;
}
u32 WIN(DwmInvalidateIconicBitmaps, 4) DwmInvalidateIconicBitmaps(uintptr_t h) {
    (void)h;
    return 0x80263001;
}
u32 WIN(DwmSetIconicThumbnail, 12) DwmSetIconicThumbnail(uintptr_t h, uintptr_t bitmap, u32 flags) {
    (void)h, (void)bitmap, (void)flags;
    return 0x80263001;
}
u32 WIN(DwmExtendFrameIntoClientArea, 8) DwmExtendFrameIntoClientArea(uintptr_t h, const int *margins) {
    (void)h;
    return margins ? 0x80263001 : 0x80070057;
}
int WIN(DwmDefWindowProc, 20) DwmDefWindowProc(uintptr_t h, u32 msg, uintptr_t w, intptr_t l, intptr_t *result) {
    (void)h, (void)msg, (void)w, (void)l, (void)result;
    return 0; // DWM draws no caption buttons.
}
u32 WIN(DwmGetWindowAttribute, 16) DwmGetWindowAttribute(uintptr_t h, u32 id, void *out, u32 size) {
    enum { EXTENDED_FRAME_BOUNDS = 9, CLOAKED = 14 };
    if (!out || (id != EXTENDED_FRAME_BOUNDS && id != CLOAKED) ||
        size != (id == CLOAKED ? 4 : 16))
        return 0x80070057;
    int rect[4];
    if (!h || !GetWindowRect(h, rect)) return 0x80070578;
    if (id == CLOAKED)
        *(u32 *)out = 0;
    else
        for (u32 i = 0; i < 4; ++i) ((int *)out)[i] = rect[i];
    return 0;
}

#ifdef _M_IX86
// PE32+ routes this name to a service without an implementation.
u32 WIN(DwmSetWindowAttribute, 16) DwmSetWindowAttribute(uintptr_t h, u32 id, const void *value, u32 size) {
    (void)id, (void)size;
    return !value ? 0x80070057 : !IsWindow(h) ? 0x80070578 : 0x80263001;
}
#endif
