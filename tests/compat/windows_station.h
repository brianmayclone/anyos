// SPDX-License-Identifier: MIT
static int test_station(unsigned session) {
    uintptr_t module = GetModuleHandleA("user32.dll");
    uintptr_t (__stdcall *get)(void) = GetProcAddress(module, "GetProcessWindowStation");
    typedef int (__stdcall *Query)(uintptr_t, int, void *, unsigned, unsigned *);
    Query wide = GetProcAddress(module, "GetUserObjectInformationW");
    Query ansi = GetProcAddress(module, "GetUserObjectInformationA");
    if (!get || !wide || !ansi) return 0;
    uintptr_t station = get();
    if (!session) return !station && GetLastError() == 6;
    unsigned flags[3], size;
    uint16_t name[8] = {23};
    char type[14];
    if (!station || get() != station ||
        wide(station + 1, 1, flags, sizeof flags, &size) || GetLastError() != 6 ||
        !wide(station, 1, flags, sizeof flags, &size) || size != sizeof flags ||
        flags[0] || flags[1] || flags[2] != 1 ||
        wide(station, 2, name, 15, &size) || GetLastError() != 122 || size != 16 || name[0] != 23 ||
        !wide(station, 2, name, 16, NULL) || !ansi(station, 3, type, sizeof type, &size) ||
        size != sizeof type || wide(station, 99, NULL, 0, NULL) || GetLastError() != 87)
        return 0;
    for (unsigned i = 0; i < 8; ++i)
        if (name[i] != "WinSta0"[i]) return 0;
    for (unsigned i = 0; i < sizeof type; ++i)
        if (type[i] != "WindowStation"[i]) return 0;
    return 1;
}
