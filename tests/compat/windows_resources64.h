// Named identifiers, module bases and resource addresses above 4 GiB.
IMPORT uintptr_t FindResourceW(uintptr_t, const Unit *, const Unit *);
IMPORT uintptr_t FindResourceA(uintptr_t, const char *, const char *);
IMPORT uintptr_t LoadResource(uintptr_t, uintptr_t);
IMPORT unsigned SizeofResource(uintptr_t, uintptr_t);
IMPORT const Unit *LockResource(uintptr_t);

static void test_resources64(void) {
    uintptr_t module = GetModuleHandleA(0);
    uintptr_t version = FindResourceW(0, (const Unit *)1, (const Unit *)16);
    if (!module || !version || !SizeofResource(module, version) ||
        FindResourceA(module, "#1", "#16") != version || !LockResource(LoadResource(0, version)))
        ExitProcess(171);
    uintptr_t h = FindResourceW(module, L"SAMPLE", L"CUSTOMTYPE");
    uintptr_t p = LoadResource(0, h);
    const Unit *data = LockResource(p);
    if (!h || p <= 0xffffffffu || !data || SizeofResource(module, h) != 4 ||
        data[0] != 0x1234 || data[1] != 0x5678 || FindResourceA(0, "SAMPLE", "CUSTOMTYPE") != h)
        ExitProcess(172);
    if (FindResourceW(0, L"#65536", L"CUSTOMTYPE") || GetLastError() != 87 ||
        FindResourceW(0, L"UNKNOWN", L"CUSTOMTYPE") || GetLastError() != 1814 ||
        LoadResource(module, h + 1) || SizeofResource(module + 1, h) || LockResource(p + 1))
        ExitProcess(173);
}
