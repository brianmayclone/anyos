// SPDX-License-Identifier: MIT
// Shared by the i386 and x64 tests. A 64-bit parent also starts an i386
// reader while it holds a reference to the shared string.
enum AtomAction { ATOM_CREATE, ATOM_READ, ATOM_RELEASE };
static int atom_cross(enum AtomAction action) {
    uintptr_t base = GetModuleHandleA("kernel32.dll");
    uint16_t (__stdcall *lookup)(const uint16_t *) =
        GetProcAddress(base, action == ATOM_CREATE ? "GlobalAddAtomW" : "GlobalFindAtomW");
    uint16_t (__stdcall *drop)(uint16_t) = GetProcAddress(base, "GlobalDeleteAtom");
    if (!lookup || !drop)
        return 0;
    uint16_t id = lookup(action == ATOM_READ ? L"atom.cross.pe" : L"Atom.Cross.PE");
    return id >= 0xc000 && (action != ATOM_RELEASE || !drop(id));
}

static int test_atoms(int local) {
    uintptr_t base = GetModuleHandleA("kernel32.dll");
    uint16_t (__stdcall *add)(const uint16_t *) = GetProcAddress(base, local ? "AddAtomW" : "GlobalAddAtomW");
    uint16_t (__stdcall *find)(const uint16_t *) = GetProcAddress(base, local ? "FindAtomW" : "GlobalFindAtomW");
    uint16_t (__stdcall *ansi)(const char *) = GetProcAddress(base, local ? "AddAtomA" : "GlobalAddAtomA");
    uint16_t (__stdcall *find_a)(const char *) = GetProcAddress(base, local ? "FindAtomA" : "GlobalFindAtomA");
    uint16_t (__stdcall *drop)(uint16_t) = GetProcAddress(base, local ? "DeleteAtom" : "GlobalDeleteAtom");
    unsigned (__stdcall *name)(uint16_t, uint16_t *, int) = GetProcAddress(base, local ? "GetAtomNameW" : "GlobalGetAtomNameW");
    unsigned (__stdcall *name_a)(uint16_t, char *, int) = GetProcAddress(base, local ? "GetAtomNameA" : "GlobalGetAtomNameA");
    if (!add || !find || !ansi || !find_a || !drop || !name || !name_a)
        return 0;
    uint16_t text[257];
    char bytes[16];
    if (add(NULL) || add(L"") || add(L"#0") || find(L"#49152") ||
        add((const uint16_t *)0xc000) || add(L"#123") != 123 ||
        find((const uint16_t *)123) != 123 || name(123, text, 7) != 4 ||
        text[0] != '#' || text[3] != '3' || text[4] || drop(123))
        return 0;
    uint16_t id = add(L"Probe.Name");
    uint16_t (__stdcall *other)(const uint16_t *) =
        GetProcAddress(base, local ? "GlobalFindAtomW" : "FindAtomW");
    if (!other || other(L"probe.name"))
        return 0;
    if (id < 0xc000 || ansi("PROBE.name") != id || find_a("probe.name") != id ||
        name(id, text, 11) != 10 || text[0] != 'P' || text[1] != 'r' || text[10] ||
        name_a(id, bytes, 5) != 4 || bytes[3] != 'b' || bytes[4] ||
        drop(id) || find(L"PROBE.NAME") != id || drop(id) || find(L"Probe.Name"))
        return 0;
    for (unsigned i = 0; i < 256; ++i)
        text[i] = 0x3a9;
    text[256] = 0;
    if (add(text))
        return 0;
    text[255] = 0;
    id = add(text);
    text[0] = 0x3c9;
    return id >= 0xc000 && find(text) == id && !drop(id);
}

static int test_global_atoms(void) {
    return test_atoms(0) && test_atoms(1);
}

static int test_known_sid(void) {
    uintptr_t module = GetModuleHandleA("advapi32.dll");
    int (__stdcall *known)(const void *, unsigned) = GetProcAddress(module, "IsWellKnownSid");
    static const unsigned system[] = {0x101, 0x05000000, 18};
    static const unsigned everyone[] = {0x101, 0x01000000, 0};
    static const unsigned admin[] = {0x201, 0x05000000, 32, 544};
    static const unsigned invalid[] = {0x1001, 0x05000000, 0};
    return known && known(system, 22) && known(everyone, 1) && known(admin, 26) &&
           !known(admin, 27) && !known(system, 23) && !known(everyone, 99) &&
           !known(invalid, 1) && !known(NULL, 22);
}

static int test_join_information(void) {
    if (!test_known_sid()) return 0;
#ifdef _WIN64
    uintptr_t net = LoadLibraryA("netapi32.dll");
    unsigned (*dav)(const uint16_t *, uint16_t *, unsigned *) =
        GetProcAddress(net, "DavGetHTTPFromUNCPath");
    static const uint16_t unc[] = L"\\\\files@ssl@8443\\docs\\Köln\\";
    static const uint16_t url[] = L"https://files:8443/docs/Köln";
    uint16_t result[64];
    result[0] = 123;
    unsigned cap = 1;
    if (!dav || dav(L"C:\\docs", result, &cap) != 67 || cap != 1 ||
        dav(L"\\\\files@invalid", result, &cap) != 87 ||
        dav(unc, result, &cap) != 122 || cap != sizeof(url)/2 || result[0] != 123 ||
        dav(unc, result, &cap) || cap != sizeof(url)/2) return 0;
    for (unsigned i = 0; i < cap; ++i) if (result[i] != url[i]) return 0;
    cap = 64;
    if (dav(L"\\\\files@80\\x", result, &cap) || cap != sizeof(L"http://files/x")/2 ||
        result[12] != '/' || result[13] != 'x' || result[14]) return 0;
#else
    uintptr_t net = LoadLibraryExA("netapi32.dll", 0, 0x800);
#endif
    unsigned (__stdcall *aad)(const uint16_t *, void **) = GetProcAddress(net, "NetGetAadJoinInformation");
    void (__stdcall *free_aad)(void *) = GetProcAddress(net, "NetFreeAadJoinInformation");
    if (!aad || !free_aad || aad(NULL, NULL) != 0x80070057u) return 0;
    const uint16_t *tenants[] = { NULL, L"", L"00000000-0000-0000-0000-000000000001" };
    for (unsigned i = 0; i < 3; ++i) {
        void *info = (void *)1;
        if (aad(tenants[i], &info) || info) return 0;
        free_aad(info);
    }
    uintptr_t base = GetModuleHandleA("kernel32.dll");
    unsigned (__stdcall *query)(const uint16_t *, uint16_t **, unsigned *) =
        GetProcAddress(net, "NetGetJoinInformation");
    unsigned (__stdcall *release)(void *) = GetProcAddress(net, "NetApiBufferFree");
    int (__stdcall *machine)(uint16_t *, unsigned *) = GetProcAddress(base, "GetComputerNameW");
    unsigned status = 0, n = 257;
    uint16_t *value = NULL, host[257];
    return net && query && release && machine && machine(host, &n) &&
           query(NULL, NULL, &status) == 87 && query(NULL, &value, NULL) == 87 &&
           !query(NULL, &value, &status) && value && !*value && status == 1 && !release(value) &&
           !query(host, &value, &status) && value && !*value && status == 1 && !release(value) &&
           query(L"\\\\other.invalid", &value, &status) == 50 && !value && !status;
}
