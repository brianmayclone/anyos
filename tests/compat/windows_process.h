// Win64 process information and pointer encoding in the native guest.
IMPORT unsigned GetModuleFileNameW(uintptr_t, Unit *, unsigned);
IMPORT uintptr_t GetModuleHandleA(const char *);
IMPORT unsigned K32GetModuleFileNameExA(uintptr_t, uintptr_t, char *, unsigned);
IMPORT unsigned K32GetModuleFileNameExW(uintptr_t, uintptr_t, Unit *, unsigned);
IMPORT int QueryFullProcessImageNameA(uintptr_t, unsigned, char *, unsigned *);
IMPORT int QueryFullProcessImageNameW(uintptr_t, unsigned, Unit *, unsigned *);
IMPORT int GetProcessAffinityMask(uintptr_t, uintptr_t *, uintptr_t *);
IMPORT void GetSystemInfo(void *);
IMPORT uintptr_t EncodePointer(uintptr_t);
IMPORT uintptr_t DecodePointer(uintptr_t);

static unsigned pointer_worker(void *arg) {
    uintptr_t *values = arg;
    return DecodePointer(values[1]) != values[0] || EncodePointer(values[0]) != values[1];
}

static void test_process(void) {
    uintptr_t self = GetCurrentProcess(), allowed, active, info[6];
    Unit path[260], wide[260];
    char ansi[260];
    unsigned size = 260;
    unsigned n = GetModuleFileNameW(0, path, size);
    if (!n || n >= size || K32GetModuleFileNameExW(self, 0, wide, size) != n ||
        !QueryFullProcessImageNameA(self, 0, ansi, &size) || size != n)
        ExitProcess(180);
    for (unsigned i = 0; i <= n; ++i)
        if (wide[i] != path[i] || (unsigned char)ansi[i] != path[i])
            ExitProcess(181);
    uintptr_t kernel = GetModuleHandleA("kernel32.dll");
    size = 260;
    if (!kernel || !K32GetModuleFileNameExA(self, kernel, ansi, size) ||
        !QueryFullProcessImageNameW(self, 0, wide, &size) || size != n)
        ExitProcess(182);
    size = 2;
    if (QueryFullProcessImageNameW(self, 0, wide, &size) || size != 2 || GetLastError() != 122 ||
        K32GetModuleFileNameExW(0xffffffff, 0, wide, 260) || GetLastError() != 6 ||
        K32GetModuleFileNameExW(self, 1, wide, 260) || GetLastError() != 6 ||
        K32GetModuleFileNameExA(self, 0, NULL, 260) || GetLastError() != 87 ||
        QueryFullProcessImageNameW(self, 1, wide, &size) || GetLastError() != 50)
        ExitProcess(183);
    GetSystemInfo(info);
    if (!GetProcessAffinityMask(self, &allowed, &active) || !active || active != info[3] ||
        allowed != active || GetProcessAffinityMask(0, &allowed, &active) || GetLastError() != 6 ||
        GetProcessAffinityMask(self, NULL, &active) || GetLastError() != 87)
        ExitProcess(184);

    uintptr_t values[] = {0x1234567887654321, EncodePointer(0x1234567887654321)};
    unsigned id, code;
    uintptr_t thread = CreateThread(NULL, 0, pointer_worker, values, 0, &id);
    if (!thread || WaitForSingleObject(thread, 5000) || !GetExitCodeThread(thread, &code) ||
        code || !CloseHandle(thread) || !EncodePointer(0) || DecodePointer(EncodePointer(0)) ||
        DecodePointer(EncodePointer(UINTPTR_MAX)) != UINTPTR_MAX)
        ExitProcess(185);
}
