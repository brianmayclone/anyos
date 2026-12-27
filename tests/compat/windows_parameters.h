// SPDX-License-Identifier: MIT
// Resolve by name as a delay-loaded USER32 client would.
static int test_menu_handles(uintptr_t module) {
    uintptr_t (__stdcall *create)(void) = GetProcAddress(module, "CreateMenu");
    int (__stdcall *valid)(uintptr_t) = GetProcAddress(module, "IsMenu");
    int (__stdcall *destroy)(uintptr_t) = GetProcAddress(module, "DestroyMenu");
    int (__stdcall *count)(uintptr_t) = GetProcAddress(module, "GetMenuItemCount");
    if (!create || !valid || !destroy || !count || valid(0) || valid(module)) return 0;
    uintptr_t first = create();
    if (!first || !valid(first) || count(first) || !destroy(first) || valid(first)) return 0;
    uintptr_t next = create();
    return next && next != first && !destroy(first) && GetLastError() == 1401 &&
           count(first) == -1 && valid(next) && destroy(next);
}

static int test_window_rect(uintptr_t module) {
    if (!test_menu_handles(module)) return 0;
    typedef int (__stdcall *Adjust)(int32_t *, unsigned, int);
    typedef int (__stdcall *AdjustEx)(int32_t *, unsigned, int, unsigned);
    typedef int (__stdcall *Metric)(int);
    Adjust adjust = GetProcAddress(module, "AdjustWindowRect");
    AdjustEx adjust_ex = GetProcAddress(module, "AdjustWindowRectEx");
    Metric metric = GetProcAddress(module, "GetSystemMetrics");
    if (!adjust || !adjust_ex || !metric || adjust(0, 0, 0) || GetLastError() != 87)
        return 0;
    int (__stdcall *clip)(const int *) = GetProcAddress(module, "ClipCursor");
    int (__stdcall *bounds)(int *) = GetProcAddress(module, "GetClipCursor");
    int area[4];
    if (!clip || !bounds || !clip(NULL) || !bounds(area) || area[0] || area[1] ||
        area[2] != metric(0) || area[3] != metric(1) || !clip(area))
        return 0;
    int (__stdcall *position)(int *) = GetProcAddress(module, "GetCursorPos");
    int (__stdcall *move)(int, int) = GetProcAddress(module, "SetCursorPos");
    int single[] = {21, 33, 22, 34}, point[2];
    // The pointer has a position before it was over a window of the program.
    if (!position || !position(point) || point[0] < 0 || point[1] < 0 || point[0] >= metric(0) ||
        point[1] >= metric(1))
        return 0;
    if (!position || !move || !clip(single) || !bounds(area) ||
        area[0] != 21 || area[1] != 33 || area[2] != 22 || area[3] != 34 ||
        !move(200, 1) || !position(point) || point[0] != 21 || point[1] != 33 ||
        bounds(NULL) || GetLastError() != 87)
        return 0;
    area[0] = area[2] + 1;
    if (clip(area) || GetLastError() != 87 || !bounds(area) || area[0] != 21 ||
        !clip(NULL) || !bounds(area) || area[0] || area[1] ||
        area[2] != metric(0) || area[3] != metric(1))
        return 0;
    unsigned (__stdcall *dimensions)(void) = GetProcAddress(module, "GetMenuCheckMarkDimensions");
    if (!dimensions || metric(71) <= 0 || metric(72) <= 0 ||
        dimensions() != ((unsigned)metric(71) | (unsigned)metric(72) << 16))
        return 0;
    // A popup tool window without a caption keeps its exact client area.
    int32_t popup[] = {-40, 20, 200, 80};
    if (!adjust_ex(popup, 0x80000000u, 0, 0x80) || popup[0] != -40 || popup[1] != 20 ||
        popup[2] != 200 || popup[3] != 80)
        return 0;
    int32_t standard[] = {7, 11, 307, 151};
    if (!adjust(standard, 0x00cf0000, 1) || standard[0] != 7 - metric(32) ||
        standard[1] != 11 - metric(33) - metric(4) - metric(15) ||
        standard[2] != 307 + metric(32) || standard[3] != 151 + metric(33))
        return 0;
#ifndef _M_IX86
    int (*scaled)(int32_t *, unsigned, int, unsigned, unsigned) =
        GetProcAddress(module, "AdjustWindowRectExForDpi");
    int (*at)(int, unsigned) = GetProcAddress(module, "GetSystemMetricsForDpi");
    int32_t frame[] = {7, 11, 307, 151};
    if (!scaled || !at || scaled(frame, 0x00cf0000, 1, 0, 0) || GetLastError() != 87 ||
        !scaled(frame, 0x00cf0000, 1, 0, 144) || frame[0] != 7 - at(32, 144) ||
        frame[1] != 11 - at(33, 144) - at(4, 144) - at(15, 144) ||
        frame[2] != 307 + at(32, 144) || frame[3] != 151 + at(33, 144))
        return 0;
#endif
    int32_t fixed[] = {0, 0, 64, 32};
    if (!adjust_ex(fixed, 0x00c00000, 0, 0x280) || !metric(51) ||
        fixed[0] != -metric(7) - metric(45) || fixed[1] != -metric(8) - metric(46) - metric(51) ||
        fixed[2] != 64 - fixed[0] || fixed[3] != 32 + metric(8) + metric(46))
        return 0;
    // Scroll bars are excluded even when both style bits are present.
    int32_t child[] = {0, 0, 8, 8};
    if (!adjust(child, 0x40b00000, 0) || child[0] != -metric(5) || child[1] != -metric(6) ||
        child[2] != 8 + metric(5) || child[3] != 8 + metric(6))
        return 0;
    int32_t overflow[] = {10, 20, INT32_MAX, 40};
    return !adjust_ex(overflow, 0x00800000, 0, 0) && GetLastError() == 534 &&
           overflow[0] == 10 && overflow[1] == 20 && overflow[2] == INT32_MAX && overflow[3] == 40;
}

static int test_appbar(const unsigned *work) {
#ifdef _WIN64
    uintptr_t module = LoadLibraryA("shell32.dll");
#else
    uint32_t module = GetModuleHandleA("shell32.dll");
#endif
    uintptr_t (__stdcall *query)(unsigned, void *) = GetProcAddress(module, "SHAppBarMessage");
    struct {
        unsigned size;
        uintptr_t h;
        unsigned callback, edge, rect[4];
        uintptr_t param;
    } bar;
    bar.size = sizeof bar - 4;
    bar.h = ~(uintptr_t)0;
    bar.callback = 0x401;
    bar.edge = ~0u;
    bar.param = 42;
    if (!query || query(5, &bar) || GetLastError() != 87 || bar.edge != ~0u)
        return 0;
    bar.size = sizeof bar;
    if (query(3, &bar) || GetLastError() != 50 || bar.edge != ~0u ||
        !query(5, &bar) || bar.edge != 1 || bar.rect[0] || bar.rect[1] ||
        bar.rect[2] < work[2] || !bar.rect[3] || bar.rect[3] != work[1] ||
        bar.h != ~(uintptr_t)0 || bar.callback != 0x401 || bar.param != 42)
        return 0;
#ifdef _WIN64
    module = LoadLibraryA("user32.dll");
    int (*monitor)(uintptr_t, unsigned *) = GetProcAddress(module, "GetMonitorInfoW");
    unsigned info[10];
    info[0] = sizeof info;
    if (!monitor || !monitor(1, info) || info[3] != bar.rect[2])
        return 0;
    for (unsigned i = 0; i < 4; ++i)
        if (info[5 + i] != work[i])
            return 0;
#endif
    return 1;
}

static int test_parameters(void) {
#ifdef _WIN64
    uintptr_t module = LoadLibraryA("user32.dll");
    uintptr_t shcore = LoadLibraryA("shcore.dll");
    uintptr_t (*get_dc)(uintptr_t) = GetProcAddress(module, "GetDC");
    uintptr_t (*from_dc)(uintptr_t) = GetProcAddress(module, "WindowFromDC");
    uintptr_t (*desktop)(void) = GetProcAddress(module, "GetDesktopWindow");
    int (*release_dc)(uintptr_t, uintptr_t) = GetProcAddress(module, "ReleaseDC");
    uintptr_t dc = get_dc ? get_dc(0) : 0;
    if (!dc || !from_dc || !desktop || !release_dc || !desktop() ||
        from_dc(dc) != desktop() || !release_dc(0, dc) || from_dc(dc))
        return 0;
#else
    uint32_t module = GetModuleHandleA("user32.dll");
    uint32_t shcore = GetModuleHandleA("shcore.dll");
#endif
    typedef int (__stdcall *Parameters)(unsigned, unsigned, void *, unsigned);
    Parameters wide = GetProcAddress(module, "SystemParametersInfoW");
    Parameters narrow = GetProcAddress(module, "SystemParametersInfoA");
    if (!wide || !narrow || !test_window_rect(module))
        return 0;
    unsigned (__stdcall *monitor_dpi)(uintptr_t, unsigned, unsigned *, unsigned *) =
        GetProcAddress(shcore, "GetDpiForMonitor");
    int (__stdcall *scaled)(unsigned, unsigned, void *, unsigned, unsigned) =
        GetProcAddress(module, "SystemParametersInfoForDpi");
    unsigned x, y, metrics[127];
    metrics[0] = 504;
    metrics[126] = 0x1234;
    if (!monitor_dpi || monitor_dpi(1, 2, &x, &y) || x != 96 || y != 96 ||
        monitor_dpi(2, 0, &x, &y) != 0x80070057u || !scaled ||
        !scaled(0x29, 504, metrics, 0, 192) || metrics[2] != 34 ||
        (int)metrics[6] != -24 || metrics[126] != 0x1234)
        return 0;
    metrics[0] = 108;
    if (!scaled(0x2d, 108, metrics, 0, 144) || metrics[1] != 156 || metrics[2] != 138 ||
        (int)metrics[4] != -18 || scaled(0x30, 0, metrics, 0, 144))
        return 0;
    unsigned (__stdcall *color)(int) = GetProcAddress(module, "GetSysColor");
    if (!color || color(-1) || color(25) || color(31) || color(5) == color(8) ||
        color(8) != color(18) || color(3) != color(28))
        return 0;
    for (int i = 0; i < 31; ++i) {
        unsigned value = color(i);
        if ((value & 0xff000000) || color(i) != value)
            return 0;
    }
    struct {
        unsigned size, flags;
        void *scheme;
    } hc;
    unsigned rect[4];
    for (unsigned i = 0; i < 2; ++i) {
        Parameters query = i ? narrow : wide;
        hc.size = sizeof hc;
        hc.flags = ~0u;
        hc.scheme = &hc;
        if (query(0x42, sizeof hc - 1, &hc, 0) || GetLastError() != 87 ||
            hc.flags != ~0u || hc.scheme != &hc ||
            !query(0x42, sizeof hc, &hc, 0) || hc.size != sizeof hc || hc.flags || hc.scheme)
            return 0;
        hc.size = 0;
        if (query(0x42, sizeof hc, &hc, 0) || GetLastError() != 87 ||
            query(0x43, sizeof hc, &hc, 0) || GetLastError() != 50 ||
            !query(0x68, 0, &x, 0) || x != 3 || !query(0x100a, 0, &y, 0) || y ||
            !query(0x30, 0, rect, 0) || rect[0] >= rect[2] || rect[1] >= rect[3] ||
            !test_appbar(rect))
            return 0;
        unsigned data[127];
        unsigned count = i ? 86 : 126;
        data[0] = count * 4;
        data[count] = 0x1234;
        if (!query(0x29, data[0], data, 0) || data[count] != 0x1234 ||
            !data[6] || data[10] != 400 || data[count - 1])
            return 0;
        const unsigned char *family = (const unsigned char *)(data + 13);
        for (unsigned j = 0; j < sizeof("Inter"); ++j) {
            if (family[i ? j : 2 * j] != "Inter"[j] || (!i && family[2 * j + 1]))
                return 0;
        }
    }
    return 1;
}
