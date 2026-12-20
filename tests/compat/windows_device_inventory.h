// SPDX-License-Identifier: MIT
// Use a private, disposable device registration. No Windows ICD or hardware
// is needed to validate MULTI_SZ sizes and the live-instance filter.
static int device_inventory(void) {
    uintptr_t dll = LoadLibraryA("cfgmgr32.dll");
    unsigned (*size)(unsigned *, const Unit *, unsigned) =
        GetProcAddress(dll, "CM_Get_Device_ID_List_SizeW");
    unsigned (*list)(const Unit *, Unit *, unsigned, unsigned) =
        GetProcAddress(dll, "CM_Get_Device_ID_ListW");
    const Unit *bus = L"WXEProbe";
    unsigned n = 0;
    Unit buf[64];
    buf[0] = 5;
    buf[1] = 6;
    if (!size || !list || size(NULL, bus, 1) != 3 || size(&n, NULL, 1) != 3 ||
        size(&n, bus, 3) != 4 || size(&n, bus, 1) || n != 1 ||
        list(bus, buf, 0, 1) != 26 || list(bus, buf, n, 1) || buf[0] || buf[1] != 6)
        return 1;
    const Unit *path = L"SYSTEM\\CurrentControlSet\\Enum\\WXEProbe";
    uintptr_t machine = (uintptr_t)(int32_t)0x80000002u, root, child;
    unsigned disposition = 0;
    long err = RegCreateKeyExW(machine, path, 0, NULL, 0, 0x1000f, NULL, &root, &disposition);
    if (err == 5) return 0; // unprivileged user, keep machine hive read-only
    if (err || disposition != 1) {
        if (!err) RegCloseKey(root);
        return 2;
    }
    static const Unit expected[] = L"WXEPROBE\\EXAMPLE\\0000";
    static const Unit guid[] = L"{8993DDCA-BB12-4794-A0CF-75BA3923C870}";
    int failed = RegCreateKeyExW(root, L"Example\\0000", 0, NULL, 0, 3, NULL, &child, NULL);
    if (!failed) {
        failed = RegSetValueExW(child, L"ClassGUID", 0, 1, guid, sizeof guid);
        RegCloseKey(child);
    }
    if (!failed) {
        failed = size(&n, bus, 1) || n != sizeof expected / sizeof(Unit) + 1 ||
            list(bus, buf, n - 1, 1) != 26 || list(bus, buf, n, 1) || buf[n - 1];
        for (unsigned i = 0; !failed && i < n - 1; ++i)
            failed = buf[i] != expected[i];
        failed = failed || size(&n, guid, 0x200) || n != sizeof expected / sizeof(Unit) + 1 ||
                 size(&n, guid, 0x300) || n != 1;
    }
    RegCloseKey(root);
    return RegDeleteTreeW(machine, path) || failed ? 3 : 0;
}
