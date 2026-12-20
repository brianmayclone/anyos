// SPDX-License-Identifier: MIT
// Only create a fresh disposable HKCU key. Exercise interop with Advapi32.
static void test_nt_registry(const Unit *user_path, unsigned units) {
    typedef struct { uint16_t length, capacity; const Unit *buffer; } String;
    typedef struct {
        unsigned length;
        uintptr_t root;
        String *name;
        unsigned flags;
        void *security, *qos;
    } Attr;
    uintptr_t dll = GetModuleHandleA("ntdll.dll");
    unsigned (*create)(uintptr_t *, unsigned, Attr *, unsigned, String *, unsigned, unsigned *) =
        GetProcAddress(dll, "NtCreateKey");
    unsigned (*open)(uintptr_t *, unsigned, Attr *, unsigned) = GetProcAddress(dll, "NtOpenKeyEx");
    unsigned (*set)(uintptr_t, String *, unsigned, unsigned, void *, unsigned) =
        GetProcAddress(dll, "NtSetValueKey");
    unsigned (*query)(uintptr_t, String *, unsigned, void *, unsigned, unsigned *) =
        GetProcAddress(dll, "NtQueryValueKey");
    unsigned (*close)(uintptr_t) = GetProcAddress(dll, "NtClose");
    unsigned (*remove_key)(uintptr_t) = GetProcAddress(dll, "NtDeleteKey");
    if (!create || !open || !set || !query || !close || !remove_key) ExitProcess(2601);
    uintptr_t event = CreateEventExW(NULL, NULL, 0, 0x100002);
    if (!event || close(event) || close(event) != 0xc0000008) ExitProcess(2608);
    static const Unit sub[] = L"\\Software\\WXE Test\\NativeQuery1326";
    Unit path[96];
    if (units > 48) ExitProcess(2601);
    for (unsigned i = 0; i < units; ++i) path[i] = user_path[i];
    for (unsigned i = 0; sub[i]; ++i) path[units++] = sub[i];
    path[units] = 'X'; // counted string, no terminator
    static String name, value = {2, 2, L"VX"};
    name.length = name.capacity = 2 * units;
    name.buffer = path;
    static Attr a = {sizeof a, 0, NULL, 0x40, NULL, NULL};
    a.name = &name;
    unsigned disp = 0, number = 123, got[4], bytes;
    uintptr_t key = 0, other = 0;
    if (create(&key, 3, &a, 0, NULL, 0, &disp) || !key || disp != 1) ExitProcess(2602);
    if (set(key, &value, 0, 4, &number, 4) || open(&other, 1, &a, 0) || !other ||
        set(other, &value, 0, 4, &number, 4) != 0xc0000022) ExitProcess(2603);
    if (query(other, &value, 2, NULL, 0, &bytes) != 0xc0000023 || bytes != 16 ||
        query(other, &value, 2, got, 12, &bytes) != 0x80000005 || bytes != 16 ||
        query(other, &value, 2, got, sizeof got, &bytes) || bytes != 16 ||
        got[0] || got[1] != 4 || got[2] != 4 || got[3] != number) ExitProcess(2604);
    if (remove_key(other) != 0xc0000022) ExitProcess(2609);
    if (close(other) || close(other) != 0xc0000008 || RegDeleteValueW(key, L"V") ||
        close(key) || RegDeleteKeyW(0x80000001u, sub + 1)) ExitProcess(2605);
    name.length--;
    if (open(&key, 1, &a, 0) != 0xc000000d || key) ExitProcess(2606);
    static const Unit foreign[] = L"\\Registry\\User\\S-1-22-1-65536\\Software";
    name.length = sizeof foreign - 2;
    name.capacity = sizeof foreign;
    name.buffer = foreign;
    if (open(&key, 1, &a, 0) != 0xc0000022 || key) ExitProcess(2607);
}
