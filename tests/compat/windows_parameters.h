// SPDX-License-Identifier: MIT
// Resolve by name as a delay-loaded USER32 client would.
static int test_parameters(void) {
#ifdef _WIN64
    uintptr_t module = LoadLibraryA("user32.dll");
#else
    uint32_t module = GetModuleHandleA("user32.dll");
#endif
    typedef int (__stdcall *Parameters)(unsigned, unsigned, void *, unsigned);
    Parameters wide = GetProcAddress(module, "SystemParametersInfoW");
    Parameters narrow = GetProcAddress(module, "SystemParametersInfoA");
    if (!wide || !narrow)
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
