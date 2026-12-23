// SPDX-License-Identifier: MIT
// Both WXE architectures use the metrics of the same anyOS display.
#ifdef _M_IX86
#define PARAMETERS(name, bytes) WIN(name, bytes)
uint32_t __stdcall GetDpiForSystem(void);
int __stdcall GetSystemMetrics(int);
int __stdcall GetSystemMetricsForDpi(int, uint32_t);
#else
#define PARAMETERS(name, bytes) EXPORT
IMPORT unsigned GetDpiForSystem(void);
IMPORT int GetSystemMetrics(int);
IMPORT int GetSystemMetricsForDpi(int, uint32_t);
#endif
#ifdef _M_IX86
static uint32_t WxePrimaryInsets(void) { return wxe_call(0x154, 0, 0, 0, 0); }
#else
IMPORT uint32_t WxePrimaryInsets(void);
#endif

uint32_t PARAMETERS(GetMenuCheckMarkDimensions, 0) GetMenuCheckMarkDimensions(void) {
    return (uint32_t)GetSystemMetrics(71) | (uint32_t)GetSystemMetrics(72) << 16;
}

// The compositor publishes logical insets, even for an aware process.
// Apply the scale of this caller, including its virtual 96 DPI desktop.
static int desktop_rect(uint32_t *rect, int tray) {
    uint32_t width = GetSystemMetrics(0), height = GetSystemMetrics(1);
    uint32_t packed = WxePrimaryInsets();
    if (!(packed & 0x8000))
        packed = 0; // A compositor without inset publication reserves no edges.
    uint32_t dpi = GetDpiForSystem();
    uint32_t left = ((packed & 255) * dpi + 48) / 96;
    uint32_t top = (((packed >> 8) & 127) * dpi + 48) / 96;
    uint32_t right = (((packed >> 16) & 255) * dpi + 48) / 96;
    uint32_t bottom = ((packed >> 24) * dpi + 48) / 96;
    if (left + right >= width || top + bottom >= height || (tray && !top)) {
        SetLastError(1168);
        return 0;
    }
    rect[0] = tray ? 0 : left;
    rect[1] = tray ? 0 : top;
    rect[2] = tray ? width : width - right;
    rect[3] = tray ? top : height - bottom;
    return 1;
}

typedef struct {
    uint32_t size;
    uintptr_t hwnd;
    uint32_t callback, edge, rect[4];
    uintptr_t param;
} AppBarData;
_Static_assert(sizeof(AppBarData) == (sizeof(void *) == 8 ? 48 : 36), "APPBARDATA ABI");
uintptr_t PARAMETERS(SHAppBarMessage, 8) SHAppBarMessage(uint32_t msg, AppBarData *bar) {
    if (!bar || bar->size != sizeof *bar) {
        SetLastError(87);
        return 0;
    }
    if (msg == 4) // ABM_GETSTATE, no taskbar auto-hide
        return 0;
    if (msg != 5) { // ABM_GETTASKBARPOS
        SetLastError(50);
        return 0;
    }
    // The notification area belongs to the top menu bar. The Dock
    // reserves a separate edge of the usable desktop.
    if (!desktop_rect(bar->rect, 1))
        return 0;
    bar->edge = 1; // ABE_TOP
    return 1;
}

// WXE publishes one virtual display. Its unscaled pixels are 96 DPI.
// The effective DPI incorporates awareness and the desktop scale.
uint32_t PARAMETERS(GetDpiForMonitor, 16)
GetDpiForMonitor(uintptr_t monitor, unsigned kind, unsigned *x, unsigned *y) {
    if (monitor != 1 || kind > 2 || !x || !y || x == y)
        return 0x80070057u;
    *x = *y = kind == 0 ? GetDpiForSystem() : 96;
    return 0;
}

static void ui_font(uint32_t *out, uint32_t dpi) {
    // Use the installed family exposed by both GDI and DirectWrite.
    static const uint16_t family[] = u"Inter";
    for (unsigned i = 0; i < 23; i++)
        out[i] = 0;
    out[0] = 0u - ((dpi + 4) / 8); // nine points, nearest pixel
    out[4] = 400;
    ((uint8_t *)out)[23] = 1;
    for (unsigned i = 0; i < sizeof family / 2; i++)
        ((uint16_t *)(out + 7))[i] = family[i];
}
// Preferences of one number. anyOS has no settings for them, so these are the
// Windows defaults where a program acts on its own, and "off" for effects that
// WXE does not draw.
static int preference(uint32_t action, uint32_t *out) {
    static const uint16_t values[][2] = {
        {0x01, 1},    // SPI_GETBEEP
        {0x05, 1},    // SPI_GETBORDER
        {0x0a, 31},   // SPI_GETKEYBOARDSPEED
        {0x0e, 0},    // SPI_GETSCREENSAVETIMEOUT
        {0x10, 0},    // SPI_GETSCREENSAVEACTIVE
        {0x16, 1},    // SPI_GETKEYBOARDDELAY
        {0x1b, 0},    // SPI_GETMENUDROPALIGNMENT, left
        {0x26, 1},    // SPI_GETDRAGFULLWINDOWS
        {0x44, 0},    // SPI_GETKEYBOARDPREF
        {0x46, 0},    // SPI_GETSCREENREADER
        {0x4a, 1},    // SPI_GETFONTSMOOTHING
        {0x5f, 0},    // SPI_GETSNAPTODEFBUTTON
        {0x62, 4},    // SPI_GETMOUSEHOVERWIDTH
        {0x64, 4},    // SPI_GETMOUSEHOVERHEIGHT
        {0x66, 400},  // SPI_GETMOUSEHOVERTIME
        {0x68, 3},    // SPI_GETWHEELSCROLLLINES
        {0x6a, 400},  // SPI_GETMENUSHOWDELAY
        {0x6c, 3},    // SPI_GETWHEELSCROLLCHARS
        {0x70, 10},   // SPI_GETMOUSESPEED
        {0x72, 0},    // SPI_GETSCREENSAVERRUNNING
        {0x1000, 0},  // SPI_GETACTIVEWINDOWTRACKING
        {0x1002, 0},  // SPI_GETMENUANIMATION
        {0x1004, 0},  // SPI_GETCOMBOBOXANIMATION
        {0x1006, 0},  // SPI_GETLISTBOXSMOOTHSCROLLING
        {0x1008, 0},  // SPI_GETGRADIENTCAPTIONS
        {0x100a, 0},  // SPI_GETKEYBOARDCUES
        {0x100e, 1},  // SPI_GETHOTTRACKING
        {0x1012, 0},  // SPI_GETMENUFADE
        {0x1014, 0},  // SPI_GETSELECTIONFADE
        {0x1016, 0},  // SPI_GETTOOLTIPANIMATION
        {0x1018, 0},  // SPI_GETTOOLTIPFADE
        {0x101a, 0},  // SPI_GETCURSORSHADOW
        {0x1020, 0},  // SPI_GETMOUSEVANISH
        {0x1022, 1},  // SPI_GETFLATMENU
        {0x1024, 1},  // SPI_GETDROPSHADOW
        {0x103e, 1},  // SPI_GETUIEFFECTS
        {0x1042, 1},  // SPI_GETCLIENTAREAANIMATION
        {0x2000, 0},  // SPI_GETFOREGROUNDLOCKTIMEOUT
        {0x2004, 7},  // SPI_GETFOREGROUNDFLASHCOUNT
        {0x2006, 1},  // SPI_GETCARETWIDTH
        {0x200a, 1},  // SPI_GETFONTSMOOTHINGTYPE, FE_FONTSMOOTHINGSTANDARD
        {0x200c, 1400}, // SPI_GETFONTSMOOTHINGCONTRAST
        {0x200e, 1},  // SPI_GETFOCUSBORDERWIDTH
        {0x2010, 1},  // SPI_GETFOCUSBORDERHEIGHT
        {0x2012, 1},  // SPI_GETFONTSMOOTHINGORIENTATION, RGB
    };
    for (unsigned i = 0; i < sizeof values / sizeof *values; ++i)
        if (values[i][0] == action) {
            *out = values[i][1];
            return 1;
        }
    return 0;
}
static int parameters_wide(uint32_t action, uint32_t size, uint32_t *out, uint32_t flags, uint32_t dpi) {
    (void)flags;
    if (!out) {
        SetLastError(87);
        return 0;
    }
    if (preference(action, out))
        return 1;
    switch (action) {
    case 0x1f: // SPI_GETICONTITLELOGFONT
        if (size < 92)
            break;
        ui_font(out, dpi);
        return 1;
    case 0x29: // SPI_GETNONCLIENTMETRICS
        if ((size != 500 && size != 504) || *out != size)
            break;
        out[1] = GetSystemMetricsForDpi(5, dpi);
        out[2] = GetSystemMetricsForDpi(2, dpi);
        out[3] = GetSystemMetricsForDpi(3, dpi);
        out[4] = GetSystemMetricsForDpi(30, dpi);
        out[5] = GetSystemMetricsForDpi(4, dpi);
        ui_font(out + 6, dpi);
        out[29] = GetSystemMetricsForDpi(52, dpi);
        out[30] = GetSystemMetricsForDpi(51, dpi);
        ui_font(out + 31, dpi);
        out[54] = out[55] = GetSystemMetricsForDpi(15, dpi);
        ui_font(out + 56, dpi);
        ui_font(out + 79, dpi);
        ui_font(out + 102, dpi);
        if (size == 504)
            out[125] = 0;
        return 1;
    case 0x2d: // SPI_GETICONMETRICS
        if (size != 108 || *out != size)
            break;
        out[1] = GetSystemMetricsForDpi(38, dpi);
        out[2] = GetSystemMetricsForDpi(39, dpi);
        out[3] = 1;
        ui_font(out + 4, dpi);
        return 1;
    case 0x42: // SPI_GETHIGHCONTRAST
        if (size != 8 + sizeof(void *) || *out != size)
            break;
        // WXE has no selectable high-contrast color scheme. Advertise
        // neither HCF_AVAILABLE nor HCF_HIGHCONTRASTON and no scheme.
        out[1] = 0;
        out[2] = 0;
        if (sizeof(void *) == 8)
            out[3] = 0;
        return 1;
    case 0x48: // SPI_GETANIMATION
        if (size != 8 || *out != size)
            break;
        out[1] = 0; // WXE does not animate minimizing.
        return 1;
    case 0x30: // SPI_GETWORKAREA, primary WXE display
        return desktop_rect(out, 0);
    default:
        SetLastError(50);
        return 0;
    }
    SetLastError(87);
    return 0;
}

int PARAMETERS(SystemParametersInfoW, 16)
SystemParametersInfoW(uint32_t action, uint32_t size, uint32_t *out, uint32_t flags) {
    return parameters_wide(action, size, out, flags, GetDpiForSystem());
}

int PARAMETERS(SystemParametersInfoForDpi, 20)
SystemParametersInfoForDpi(uint32_t action, uint32_t size, uint32_t *out, uint32_t flags, uint32_t dpi) {
    if (!dpi || (action != 0x1f && action != 0x29 && action != 0x2d)) {
        SetLastError(87);
        return 0;
    }
    return parameters_wide(action, size, out, flags, dpi);
}

// LOGFONTA has a 32-byte family field in place of LOGFONTW's 32 WCHARs.
static void narrow_font(uint32_t *out, const uint32_t *font) {
    for (unsigned i = 0; i < 7; i++)
        out[i] = font[i];
    for (unsigned i = 0; i < 32; i++)
        ((uint8_t *)(out + 7))[i] = (uint8_t)((const uint16_t *)(font + 7))[i];
}
int PARAMETERS(SystemParametersInfoA, 16) SystemParametersInfoA(uint32_t action, uint32_t size, uint32_t *out, uint32_t flags) {
    if (action != 0x1f && action != 0x29 && action != 0x2d)
        return SystemParametersInfoW(action, size, out, flags);
    uint32_t buf[126];
    if (!out) {
        SetLastError(87);
        return 0;
    }
    if (action == 0x1f && size >= 60) {
        ui_font(buf, GetDpiForSystem());
        narrow_font(out, buf);
        return 1;
    }
    if (action == 0x2d && size == 76 && *out == size) {
        buf[0] = 108;
        if (!SystemParametersInfoW(action, buf[0], buf, flags))
            return 0;
        for (unsigned i = 1; i < 4; ++i)
            out[i] = buf[i];
        narrow_font(out + 4, buf + 4);
        return 1;
    }
    if (action != 0x29 || (size != 340 && size != 344) || *out != size) {
        SetLastError(87);
        return 0;
    }
    buf[0] = size + 160;
    if (!SystemParametersInfoW(action, buf[0], buf, flags))
        return 0;
    for (unsigned i = 1; i < 6; i++)
        out[i] = buf[i];
    narrow_font(out + 6, buf + 6);
    out[21] = buf[29];
    out[22] = buf[30];
    narrow_font(out + 23, buf + 31);
    out[38] = buf[54];
    out[39] = buf[55];
    for (unsigned i = 0; i < 3; i++)
        narrow_font(out + 40 + 15 * i, buf + 56 + 23 * i);
    if (size == 344)
        out[85] = buf[125];
    return 1;
}

// A zero internal DPI uses the caller's virtualized metric space.
static int frame_metric(uint32_t dpi, int index) {
    return dpi ? GetSystemMetricsForDpi(index, dpi) : GetSystemMetrics(index);
}

static int adjust_frame(int32_t *rect, uint32_t style, int menu, uint32_t ex, uint32_t dpi) {
    enum {
        BORDER = 0x800000, DIALOG_FRAME = 0x400000, CAPTION = BORDER | DIALOG_FRAME,
        SIZING_FRAME = 0x40000, MODAL_FRAME = 1, TOOL_WINDOW = 0x80,
        WINDOW_EDGE = 0x100, CLIENT_EDGE = 0x200, STATIC_EDGE = 0x20000
    };
    if (!rect) {
        SetLastError(87);
        return 0;
    }
    // The raised outer edge is included in the fixed and sizing frame
    // metrics. The sunken client edge is inside either frame.
    int x = 0, y = 0;
    if (style & SIZING_FRAME) {
        x = frame_metric(dpi, 32);
        y = frame_metric(dpi, 33);
    } else if ((style & DIALOG_FRAME) || (ex & MODAL_FRAME)) {
        x = frame_metric(dpi, 7);
        y = frame_metric(dpi, 8);
    } else {
        if ((style & BORDER) || (ex & STATIC_EDGE)) {
            x = frame_metric(dpi, 5);
            y = frame_metric(dpi, 6);
        }
        if (ex & WINDOW_EDGE) {
            x += frame_metric(dpi, 45);
            y += frame_metric(dpi, 46);
        }
    }
    if (ex & CLIENT_EDGE) {
        x += frame_metric(dpi, 45);
        y += frame_metric(dpi, 46);
    }
    // Win32 adds one menu row and ignores WS_HSCROLL and WS_VSCROLL.
    int top = y;
    if ((style & CAPTION) == CAPTION)
        top += frame_metric(dpi, ex & TOOL_WINDOW ? 51 : 4);
    if (menu)
        top += frame_metric(dpi, 15);
    if (rect[0] < INT32_MIN + x || rect[1] < INT32_MIN + top ||
        rect[2] > INT32_MAX - x || rect[3] > INT32_MAX - y) {
        SetLastError(534); // ERROR_ARITHMETIC_OVERFLOW, no partial write
        return 0;
    }
    rect[0] -= x;
    rect[1] -= top;
    rect[2] += x;
    rect[3] += y;
    return 1;
}

int PARAMETERS(AdjustWindowRectEx, 16)
    AdjustWindowRectEx(int32_t *rect, uint32_t style, int menu, uint32_t ex) {
    return adjust_frame(rect, style, menu, ex, 0);
}

#ifndef _M_IX86
int PARAMETERS(AdjustWindowRectExForDpi, 20)
    AdjustWindowRectExForDpi(int32_t *rect, uint32_t style, int menu, uint32_t ex, uint32_t dpi) {
    if (!dpi) {
        SetLastError(87);
        return 0;
    }
    return adjust_frame(rect, style, menu, ex, dpi);
}
#endif

int PARAMETERS(AdjustWindowRect, 12) AdjustWindowRect(int32_t *rect, uint32_t style, int menu) {
    return AdjustWindowRectEx(rect, style, menu, 0);
}

#undef PARAMETERS
