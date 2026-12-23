// SPDX-License-Identifier: MIT
// Original probe: shared side-by-side assemblies, publisher policy and the
// dependencies of a DLL loaded at run time.
typedef unsigned int U; typedef unsigned short W;
#define API __declspec(dllimport)
#define STD __stdcall
typedef struct { U size, rest[15]; } Keyed;
API int STD FindActCtxSectionStringW(U, const void *, U, const W *, Keyed *);
API U STD GetModuleHandleA(const char *), GetModuleFileNameA(U, char *, U), LoadLibraryA(const char *), GetLastError(void);
API void *STD GetProcAddress(U, const char *);
API void STD ExitProcess(U);
#if !defined(SECOND) && !defined(PLUGIN)
static int bound(const W *name) {
    Keyed data = {sizeof data, {0}};
    return FindActCtxSectionStringW(0, 0, 2, name, &data);
}
#endif
#if defined(SHARED)
// Refuses to load outside its assembly, as the Visual C++ 2005 runtime does.
static int ready;
int STD DllMain(U base, U reason, void *r) { (void)base; (void)r; if (reason == 1) ready = bound(L"sxsprobe.dll"); return reason != 1 || ready; }
int STD Shared(void) { return ready ? 41 : 0; }
#elif defined(SECOND)
API int STD Shared(void);
static int value;
int STD DllMain(U base, U reason, void *r) { (void)base; (void)r; if (reason == 1) value = Shared() + 1; return 1; }
int STD Second(void) { return value; }
#elif defined(PLUGIN)
API int STD Shared(void), Second(void);
static int value;
// Both imports must be initialized before this DLL.
int STD DllMain(U base, U reason, void *r) { (void)base; (void)r; if (reason == 1) value = Shared() + Second(); return value == 83; }
int STD Value(void) { return value; }
#else
API int STD Shared(void);
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
static int inside(const char *text, const char *part) {
    for (; *text; ++text) {
        int i = 0;
        while (part[i] && (text[i] | 32) == (part[i] | 32)) ++i;
        if (!part[i]) return 1;
    }
    return 0;
}
void mainCRTStartup(void) {
    char path[300];
    CHECK(Shared() == 41);
    // The manifest asks for 1.0.1.0, the policy selects 1.0.2.0.
    CHECK(GetModuleFileNameA(GetModuleHandleA("sxsprobe.dll"), path, 300) && inside(path, "winsxs") && inside(path, "1.0.2.0"));
    CHECK(bound(L"SxsProbe.dll") && !bound(L"second.dll") && GetLastError() == 14007 && !bound(L"kernel32.dll"));
    CHECK(!GetModuleHandleA("second.dll"));
    U plugin = LoadLibraryA("plugin.dll");
    CHECK(plugin && !(plugin & 0xffff));
    int (STD *value)(void) = (int (STD *)(void))GetProcAddress(plugin, "_Value@0");
    CHECK(value && value() == 83 && GetModuleHandleA("second.dll"));
    CHECK(LoadLibraryA("plugin.dll") == plugin && LoadLibraryA("sxsprobe.dll") == GetModuleHandleA("sxsprobe.dll"));
    ExitProcess(0);
}
#endif
