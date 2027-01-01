// SPDX-License-Identifier: MIT
// DllGetVersion of msi.dll. The setup program of Visual C++ 2008 asks for the
// version of Windows Installer here and stops without an answer. It also looks
// for two functions that it only calls with a user interface of its own.
IMPORT uintptr_t GetModuleHandleW(const Unit *);
IMPORT void *GetProcAddress(uintptr_t, const char *);

typedef struct {
    unsigned size, major, minor, build, platform; // DLLVERSIONINFO
    unsigned flags;
    uint64_t version;
} MsiDllVersion; // DLLVERSIONINFO2
_Static_assert(sizeof(MsiDllVersion) == 32, "DLLVERSIONINFO2");

unsigned API MsiDllGetVersion(MsiDllVersion *info) {
    enum { FIRST = offsetof(MsiDllVersion, flags), INVALID_ARGUMENT = 0x80070057u, NT = 2 };
    if (!info || (info->size != FIRST && info->size != sizeof *info)) return INVALID_ARGUMENT;
    void(API *numbers)(unsigned *, unsigned *, unsigned *) =
        GetProcAddress(GetModuleHandleW(L"ntdll.dll"), "RtlGetNtVersionNumbers");
    unsigned build = 0;
    if (numbers) numbers(NULL, NULL, &build);
    build &= 0xffff; // The upper bits mark a release build.
    info->major = 5; // Windows Installer 5.0 is part of every Windows since 7.
    info->minor = 0;
    info->build = build;
    info->platform = NT;
    if (info->size == sizeof *info) {
        info->flags = 0;
        info->version = 5ull << 48 | (uint64_t)build << 16;
    }
    return 0;
}

unsigned API MsiSequenceW(unsigned install, const Unit *table, int mode) {
    (void)install, (void)table, (void)mode;
    return 120; // ERROR_CALL_NOT_IMPLEMENTED
}

unsigned API MsiSetFeatureStateW(unsigned install, const Unit *feature, int state) {
    (void)install, (void)feature, (void)state;
    return 120;
}
