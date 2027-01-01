// SPDX-License-Identifier: MIT
// These system DLLs are loaded independently. Do not expose the shared
// PE32 runtime's export table when probing one of their optional APIs.
static int equals(const char *, const char *);
extern u8 __stdcall SystemFunction036(void *, u32);
#define DEPENDENCY_ROOT "C:\\Windows\\SysWOW64\\"
static const char *const dependency_paths[] = {
    DEPENDENCY_ROOT "cryptbase.dll",
    DEPENDENCY_ROOT "cryptnet.dll",
    DEPENDENCY_ROOT "devobj.dll",
    DEPENDENCY_ROOT "drvstore.dll",
    DEPENDENCY_ROOT "msasn1.dll",
    DEPENDENCY_ROOT "wldp.dll",
};

static u32 dependency_module(const char *name) {
    for (unsigned i = 0; i < sizeof dependency_paths / sizeof *dependency_paths; ++i)
        if (equals(name, dependency_paths[i] + sizeof(DEPENDENCY_ROOT) - 1))
            return U(&dependency_paths[i]);
    return 0;
}
#undef DEPENDENCY_ROOT

static const char *dependency_path(u32 base) {
    for (unsigned i = 0; i < sizeof dependency_paths / sizeof *dependency_paths; ++i)
        if (base == U(&dependency_paths[i]))
            return dependency_paths[i];
    return NULL;
}

static void *dependency_export(u32 base, const char *name) {
    if (base == U(&dependency_paths[0]) &&
        (U(name) == 9 || (U(name) > 65535 && equals(name, "SystemFunction036"))))
        return SystemFunction036;
    SetLastError(127);
    return NULL;
}
