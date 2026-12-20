// SPDX-License-Identifier: MIT
// Project the current WXE desktop palette and metrics into WinRT.
// GetSysColor refreshes its per-process palette on a native theme change.
#ifndef _M_IX86
__declspec(dllimport) u32 GetSysColor(int);
__declspec(dllimport) int GetSystemMetrics(int);
#else
u32 __stdcall GetSysColor(int);
int __stdcall GetSystemMetrics(int);
#endif

static u32 __stdcall ui_hand(Object *o, u32 *out) {
    (void)o;
    if (!out) return POINTER;
    *out = !GetSystemMetrics(23); // SM_SWAPBUTTON
    return 0;
}
static u32 ui_size(float *out, int width, int height) {
    if (!out) return POINTER;
    out[0] = (float)GetSystemMetrics(width);
    out[1] = (float)GetSystemMetrics(height);
    return 0;
}
static u32 __stdcall ui_cursor(Object *o, float *out) { (void)o; return ui_size(out, 13, 14); }
static u32 __stdcall ui_scroll(Object *o, float *out) { (void)o; return ui_size(out, 2, 3); }
static u32 __stdcall ui_arrow(Object *o, float *out) { (void)o; return ui_size(out, 21, 20); }
static u32 __stdcall ui_thumb(Object *o, float *out) { (void)o; return ui_size(out, 10, 9); }

static u32 __stdcall ui_element(Object *o, u32 type, u32 *out) {
    // UIElementType and the corresponding USER32 COLOR_* indexes.
    static const u8 index[] = {2, 1, 15, 18, 9, 17, 13, 14, 26, 3, 19, 5, 8};
    (void)o;
    if (!out) return POINTER;
    if (type >= sizeof index) return BAD_ARG;
    *out = (GetSysColor(index[type]) << 8) | 255; // COLORREF -> {A,R,G,B}
    return 0;
}
static u32 __stdcall ui_color(Object *o, u32 type, u32 *out) {
    if (!out) return POINTER;
    if (type < 2) return ui_element(o, 11 + type, out);
    if (type > 9) return BAD_ARG;
    // anyUI supplies one accent. Derive three lighter and darker steps
    // by blending each channel toward white or black in quarter steps.
    u32 rgb = GetSysColor(13);
    if (type == 9) rgb ^= 0xffffff;
    else if (type != 5) {
        u32 steps = type < 5 ? 5 - type : type - 5;
        u32 edge = type < 5 ? 0 : 255;
        u32 mixed = 0;
        for (u32 shift = 0; shift < 24; shift += 8) {
            u32 channel = (rgb >> shift) & 255;
            mixed |= ((channel * (4 - steps) + edge * steps + 2) / 4) << shift;
        }
        rgb = mixed;
    }
    *out = (rgb << 8) | 255;
    return 0;
}
static u32 __stdcall ui_unsupported(Object *o, void *out) {
    (void)o;
    return out ? NOT_IMPL : POINTER;
}
static u32 __stdcall ui_subscribe(Object *o, void *handler, int64_t *token) {
    (void)o;
    if (!handler || !token) return POINTER;
    *token = 0;
    return NOT_IMPL;
}

long __stdcall RegGetValueW(uintptr_t, const u16 *, const u16 *, u32, u32 *, void *, u32 *);
// The accessibility slider applies to text only, independently of monitor
// DPI. Re-read it on each call so a retained interface sees user changes.
static u32 __stdcall ui_text_scale(Object *o, double *out) {
    (void)o;
    if (!out) return POINTER;
    u32 value = 0, bytes = sizeof value;
    long err = RegGetValueW(0x80000001u, L"Software\\Microsoft\\Accessibility",
                            L"TextScaleFactor", 0x10, NULL, &value, &bytes);
    if (err || bytes != sizeof value || value < 100 || value > 225)
        value = 100;
    *out = value / 100.0;
    return 0;
}
