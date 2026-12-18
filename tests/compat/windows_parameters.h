// SPDX-License-Identifier: MIT
// Resolve by name as a delay-loaded USER32 client would.
static int test_window_rect(uintptr_t module) {
    typedef int (__stdcall *Adjust)(int32_t *, unsigned, int);
    typedef int (__stdcall *AdjustEx)(int32_t *, unsigned, int, unsigned);
    typedef int (__stdcall *Metric)(int);
    Adjust adjust = GetProcAddress(module, "AdjustWindowRect");
    AdjustEx adjust_ex = GetProcAddress(module, "AdjustWindowRectEx");
    Metric metric = GetProcAddress(module, "GetSystemMetrics");
    if (!adjust || !adjust_ex || !metric || adjust(0, 0, 0) || GetLastError() != 87)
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

static int test_parameters(void) {
#ifdef _WIN64
    uintptr_t module = LoadLibraryA("user32.dll");
#else
    uint32_t module = GetModuleHandleA("user32.dll");
#endif
    typedef int (__stdcall *Parameters)(unsigned, unsigned, void *, unsigned);
    Parameters wide = GetProcAddress(module, "SystemParametersInfoW");
    Parameters narrow = GetProcAddress(module, "SystemParametersInfoA");
    if (!wide || !narrow || !test_window_rect(module))
        return 0;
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
            !query(0x30, 0, rect, 0) || rect[0] || rect[1] || !rect[2] || !rect[3])
            return 0;
        unsigned data[127];
        unsigned count = i ? 86 : 126;
        data[0] = count * 4;
        data[count] = 0x1234;
        if (!query(0x29, data[0], data, 0) || data[count] != 0x1234 ||
            !data[6] || data[10] != 400 || data[count - 1])
            return 0;
    }
    return 1;
}
