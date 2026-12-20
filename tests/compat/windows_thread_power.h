// SPDX-License-Identifier: MIT
// A yield may or may not find another runnable thread on this CPU.
static int test_thread_yield(void) {
    uintptr_t module = GetModuleHandleA("kernel32.dll");
    int (__stdcall *yield_thread)(void) = GetProcAddress(module, "SwitchToThread");
    if (!yield_thread) return 0;
    SetLastError(1234);
    for (unsigned i = 0; i < 32; ++i)
        if ((unsigned)yield_thread() > 1 || GetLastError() != 1234) return 0;
    return 1;
}

// ThreadPowerThrottling on the current thread and restricted handles.
static int test_thread_power(void) {
    typedef int (__stdcall *Info)(uintptr_t, unsigned, unsigned *, unsigned);
    uintptr_t module = GetModuleHandleA("kernel32.dll");
    Info get = GetProcAddress(module, "GetThreadInformation");
    Info set = GetProcAddress(module, "SetThreadInformation");
    uintptr_t (__stdcall *open)(unsigned, int, unsigned) = GetProcAddress(module, "OpenThread");
    unsigned (__stdcall *id)(void) = GetProcAddress(module, "GetCurrentThreadId");
    int (__stdcall *close)(uintptr_t) = GetProcAddress(module, "CloseHandle");
    uintptr_t self = UINTPTR_MAX - 1;
    unsigned eco[3] = {1, 1, 1}, out[3];
    if (!get || !set || !open || !id || !close) return 0;
    uintptr_t query = open(0x40, 0, id()), change = open(0x20, 0, id());
    if (!query || !change || set(query, 3, eco, 12) || GetLastError() != 5 ||
        get(change, 3, out, 12) || GetLastError() != 5 ||
        !set(self, 3, eco, 12) || !get(query, 3, out, 12) ||
        out[0] != 1 || out[1] != 1 || out[2] != 1) return 0;
    eco[1] = 0;
    if (set(self, 3, eco, 12) || GetLastError() != 87 ||
        get(self, 3, out, 8) || GetLastError() != 87 ||
        set(self, 0, eco, 4) || GetLastError() != 50 ||
        !get(self, 3, out, 12) || out[1] != 1 || out[2] != 1) return 0;
    eco[1] = 1;
    eco[2] = 0;
    if (!set(change, 3, eco, 12) || !get(self, 3, out, 12) ||
        out[1] != 1 || out[2] != 0) return 0;
    eco[1] = 0;
    return set(self, 3, eco, 12) && get(self, 3, out, 12) &&
           out[1] == 0 && out[2] == 0 && close(change) && close(query);
}
