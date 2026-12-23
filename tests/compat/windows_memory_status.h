// SPDX-License-Identifier: MIT
// Both PE architectures must see the same layout and consistent accounting.
#ifdef _M_IX86
#define STATUS_CALL __stdcall
#else
#define STATUS_CALL
#endif
static int test_memory_status(uintptr_t kernel) {
#ifdef _M_IX86
    uintptr_t library = GetModuleHandleA("powrprof.dll");
#else
    uintptr_t library = LoadLibraryA("powrprof.dll");
    uintptr_t ntdll = LoadLibraryA("ntdll.dll");
    unsigned (*query)(unsigned, void *, unsigned, unsigned *) =
        GetProcAddress(ntdll, "NtQuerySystemInformation");
    unsigned basic[16], required = 0;
    if (!query || query(0, basic, 4, &required) != 0xc0000004 || required != sizeof basic ||
        query(0, basic, sizeof basic, &required) || basic[2] != 4096 || !basic[3] ||
        basic[6] != 65536 || !basic[14] || query(~0u, NULL, 0, NULL) != 0xc0000003)
        return 0;
#endif
    unsigned (STATUS_CALL *role)(void) = GetProcAddress(library, "PowerDeterminePlatformRole");
    unsigned (STATUS_CALL *versioned)(unsigned) = GetProcAddress(library, "PowerDeterminePlatformRoleEx");
    if (!library || !role || !versioned || !role() || role() > 7 || role() != versioned(1) ||
        versioned(2) != (role() == 2 && versioned(2) == 8 ? 8 : role()))
        return 0;
    int (STATUS_CALL *status)(void *) = GetProcAddress(kernel, "GlobalMemoryStatusEx");
    int (STATUS_CALL *installed)(uint64_t *) = GetProcAddress(kernel, "GetPhysicallyInstalledSystemMemory");
    int (STATUS_CALL *capabilities)(unsigned char *) = GetProcAddress(library, "GetPwrCapabilities");
    unsigned char caps[77];
    for (unsigned i = 0; i < sizeof caps; ++i) caps[i] = 0xa5;
    if (!capabilities || capabilities(0) || !capabilities(caps) || caps[0] != 1 || caps[2] || caps[7] != 1 ||
        caps[75] || caps[76] != 0xa5) return 0;
    int (STATUS_CALL *power)(unsigned *) = GetProcAddress(kernel, "GetSystemPowerStatus");
    struct {
        unsigned length, load;
        uint64_t total, free, commit, remaining, space, available, extended;
    } memory;
    memory.length = 0;
    uint64_t kib = 0;
    unsigned battery[3];
    if (!status || !power || !installed || status(0) || GetLastError() != 87 ||
        status(&memory) || GetLastError() != 87 || power(0) || GetLastError() != 87 ||
        installed(0) || GetLastError() != 87 || !power(battery))
        return 0;
    memory.length = sizeof memory;
    if (!status(&memory) || memory.length != 64 || memory.load > 100 || !memory.total ||
        memory.free > memory.total || memory.remaining > memory.commit || !memory.available ||
        memory.available >= memory.space || memory.extended)
        return 0;
    // Two DWORDs, then eight or nine SIZE_T of the calling architecture.
    int (STATUS_CALL *process)(uintptr_t, void *, unsigned) = GetProcAddress(kernel, "K32GetProcessMemoryInfo");
    enum { BASE = 8 + 8 * sizeof(uintptr_t), EXTENDED = BASE + sizeof(uintptr_t) };
    struct {
        unsigned size, faults;
        uintptr_t fields[9], guard;
    } usage;
    usage.size = 0;
    usage.fields[8] = 47;
    usage.guard = 48;
    if (!process || process(0, &usage, BASE) || GetLastError() != 6 ||
        process((uintptr_t)-1, &usage, BASE - 1) || GetLastError() != 87 || usage.size ||
        !process((uintptr_t)-1, &usage, BASE) || usage.size != BASE || !usage.fields[1] ||
        usage.fields[0] < usage.fields[1] || usage.fields[8] != 47 ||
        !process((uintptr_t)-1, &usage, sizeof usage) || usage.size != EXTENDED ||
        usage.fields[8] == 47 || usage.guard != 48)
        return 0;
    void (STATUS_CALL *legacy)(void *) = GetProcAddress(kernel, "GlobalMemoryStatus");
    struct {
        unsigned length, load;
        uintptr_t total, free, commit, remaining, space, available;
        unsigned guard;
    } old;
    if (!legacy) return 0;
    old.length = 0;
    old.guard = 0x12345678;
    legacy(&old);
    uint64_t expected = memory.total;
#ifdef _M_IX86
    // The test executable does not opt into large addresses.
    if (expected > 0x7fffffffu) expected = 0x7fffffffu;
#endif
    if (old.length != 8 + 6 * sizeof(uintptr_t) || old.guard != 0x12345678 ||
        old.load > 100 || old.total != expected || old.free > old.total ||
        !old.commit || old.remaining > old.commit || old.space != memory.space ||
        !old.available || old.available >= old.space)
        return 0;
    return installed(&kib) ? kib >= (memory.total >> 10) : GetLastError() == 13;
}
#undef STATUS_CALL
