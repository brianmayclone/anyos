// SPDX-License-Identifier: MIT
// Both WXE architectures use the metrics of the same anyOS display.
#ifdef _M_IX86
#define PARAMETERS(name, bytes) WIN(name, bytes)
uint32_t __stdcall GetDpiForSystem(void);
int __stdcall GetSystemMetrics(int);
#else
#define PARAMETERS(name, bytes) EXPORT
IMPORT unsigned GetDpiForSystem(void);
IMPORT int GetSystemMetrics(int);
#endif
static void ui_font(uint32_t *out) {
    static const uint16_t family[] = L"Segoe UI";
    for (unsigned i = 0; i < 23; i++)
        out[i] = 0;
    out[0] = 0u - ((GetDpiForSystem() + 4) / 8); // nine points, nearest pixel
    out[4] = 400;
    ((uint8_t *)out)[23] = 1;
    for (unsigned i = 0; i < sizeof family / 2; i++)
        ((uint16_t *)(out + 7))[i] = family[i];
}
int PARAMETERS(SystemParametersInfoW, 16) SystemParametersInfoW(uint32_t action, uint32_t size, uint32_t *out, uint32_t flags) {
    (void)flags;
    if (!out) {
        SetLastError(87);
        return 0;
    }
    switch (action) {
    case 0x1f: // SPI_GETICONTITLELOGFONT
        if (size < 92)
            break;
        ui_font(out);
        return 1;
    case 0x29: // SPI_GETNONCLIENTMETRICS
        if ((size != 500 && size != 504) || *out != size)
            break;
        out[1] = GetSystemMetrics(5);
        out[2] = GetSystemMetrics(2);
        out[3] = GetSystemMetrics(3);
        out[4] = GetSystemMetrics(30);
        out[5] = GetSystemMetrics(4);
        ui_font(out + 6);
        out[29] = GetSystemMetrics(52);
        out[30] = GetSystemMetrics(51);
        ui_font(out + 31);
        out[54] = out[55] = GetSystemMetrics(15);
        ui_font(out + 56);
        ui_font(out + 79);
        ui_font(out + 102);
        if (size == 504)
            out[125] = 0;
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
    case 0x30: // SPI_GETWORKAREA, primary WXE display
        out[0] = out[1] = 0;
        out[2] = GetSystemMetrics(0);
        out[3] = GetSystemMetrics(1);
        return out[2] && out[3];
    default:
        SetLastError(50);
        return 0;
    }
    SetLastError(87);
    return 0;
}

// LOGFONTA has a 32-byte family field in place of LOGFONTW's 32 WCHARs.
static void narrow_font(uint32_t *out, const uint32_t *font) {
    for (unsigned i = 0; i < 7; i++)
        out[i] = font[i];
    for (unsigned i = 0; i < 32; i++)
        ((uint8_t *)(out + 7))[i] = (uint8_t)((const uint16_t *)(font + 7))[i];
}
int PARAMETERS(SystemParametersInfoA, 16) SystemParametersInfoA(uint32_t action, uint32_t size, uint32_t *out, uint32_t flags) {
    if (action != 0x1f && action != 0x29)
        return SystemParametersInfoW(action, size, out, flags);
    uint32_t buf[126];
    if (!out) {
        SetLastError(87);
        return 0;
    }
    if (action == 0x1f && size >= 60) {
        ui_font(buf);
        narrow_font(out, buf);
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

// Convert a client rectangle to the required outer bounds. GetSystemMetrics
// already returns units in the calling process's DPI coordinate space.
int PARAMETERS(AdjustWindowRectEx, 16)
    AdjustWindowRectEx(int32_t *rect, uint32_t style, int menu, uint32_t ex) {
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
        x = GetSystemMetrics(32);
        y = GetSystemMetrics(33);
    } else if ((style & DIALOG_FRAME) || (ex & MODAL_FRAME)) {
        x = GetSystemMetrics(7);
        y = GetSystemMetrics(8);
    } else {
        if ((style & BORDER) || (ex & STATIC_EDGE)) {
            x = GetSystemMetrics(5);
            y = GetSystemMetrics(6);
        }
        if (ex & WINDOW_EDGE) {
            x += GetSystemMetrics(45);
            y += GetSystemMetrics(46);
        }
    }
    if (ex & CLIENT_EDGE) {
        x += GetSystemMetrics(45);
        y += GetSystemMetrics(46);
    }
    // Win32 adds one menu row and ignores WS_HSCROLL and WS_VSCROLL.
    int top = y;
    if ((style & CAPTION) == CAPTION)
        top += GetSystemMetrics(ex & TOOL_WINDOW ? 51 : 4);
    if (menu)
        top += GetSystemMetrics(15);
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

int PARAMETERS(AdjustWindowRect, 12) AdjustWindowRect(int32_t *rect, uint32_t style, int menu) {
    return AdjustWindowRectEx(rect, style, menu, 0);
}

#undef PARAMETERS
