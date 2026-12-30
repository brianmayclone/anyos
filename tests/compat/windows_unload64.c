// SPDX-License-Identifier: MIT
// Run beside all four DLLs. A failing check exits with its source line.
typedef unsigned D;
typedef __UINTPTR_TYPE__ H;
typedef struct { D attaches, detaches; } Counts;

#ifdef IMPORTER
__declspec(dllimport) D Observe(volatile Counts *);
__declspec(dllexport) D Forward(volatile Counts *state) {
    return Observe(state);
}
#elif defined(LIBRARY)
static volatile Counts *observer;
static D attached;

__declspec(dllexport) D Observe(volatile Counts *state) {
    observer = state;
    observer->attaches = attached;
    return attached;
}

int __stdcall DllMain(H module, D reason, void *reserved) {
    (void)module;
    if (reason == 1) ++attached;
    if (!reason && !reserved && observer) ++observer->detaches;
    return 1;
}
#else
#define API __declspec(dllimport)
API __declspec(noreturn) void ExitProcess(D);
API H LoadLibraryA(const char *);
API int FreeLibrary(H);
API H GetModuleHandleA(const char *);
API int GetModuleHandleExA(D, const char *, H *);
API void *GetProcAddress(H, const char *);
API D Observe(volatile Counts *);
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
typedef D (*ObserveFn)(volatile Counts *);
static volatile Counts implicit, explicit_load;
#ifndef DEPENDENCY
static volatile Counts renamed, pinned;
#endif

static H load(const char *name, volatile Counts *state) {
    H module = LoadLibraryA(name);
    CHECK(module == 0x180000000ULL);
    CHECK(GetModuleHandleA(name) == module);
    ObserveFn observe = (ObserveFn)GetProcAddress(module, "Observe");
    CHECK(observe && observe(state) == 1);
    return module;
}

void mainCRTStartup(void) {
    // Drop just the added reference to a DLL already in the import table.
    H dep = GetModuleHandleA("static64.dll");
    CHECK(dep && Observe(&implicit) == 1);
    CHECK(LoadLibraryA("static64.dll") == dep);
    CHECK(FreeLibrary(dep));
    CHECK(!implicit.detaches && GetModuleHandleA("static64.dll") == dep);
    CHECK(Observe(&implicit) == 1);

    H first = load("drop64.dll", &explicit_load);
#ifdef DEPENDENCY
    // Resolve a dependency that is already resident through an explicit
    // load. The importer must keep the original mapping alive.
    H importer = LoadLibraryA("uses64.dll");
    CHECK(importer);
    ObserveFn forward = (ObserveFn)GetProcAddress(importer, "Forward");
    CHECK(forward && forward(&explicit_load) == 1);
    CHECK(FreeLibrary(first));
    CHECK(!explicit_load.detaches && GetModuleHandleA("drop64.dll") == first);
    CHECK(forward(&explicit_load) == 1);
    CHECK(FreeLibrary(importer));
    CHECK(!GetModuleHandleA("uses64.dll"));
    CHECK(explicit_load.detaches == 1);
    CHECK(!GetModuleHandleA("drop64.dll"));
#else
    CHECK(!FreeLibrary(first + 0x1000));
    CHECK(LoadLibraryA("drop64.dll") == first);
    CHECK(FreeLibrary(first));
    CHECK(!explicit_load.detaches && GetModuleHandleA("drop64.dll") == first);
    CHECK(FreeLibrary(first));
    CHECK(explicit_load.detaches == 1);
    CHECK(!GetModuleHandleA("drop64.dll"));

    // /fixed prevents relocation from hiding a stale mapping.
    H second = load("again64.dll", &renamed);
    CHECK(second == first && !GetModuleHandleA("drop64.dll"));
    CHECK(FreeLibrary(second));
    CHECK(renamed.detaches == 1 && explicit_load.detaches == 1);
    CHECK(!GetModuleHandleA("again64.dll"));

    H last = load("drop64.dll", &pinned), pin = 0;
    CHECK(GetModuleHandleExA(1, "drop64.dll", &pin) && pin == last);
    CHECK(FreeLibrary(last));
    CHECK(FreeLibrary(pin));
    CHECK(!pinned.detaches && GetModuleHandleA("drop64.dll") == last);
    CHECK(!implicit.detaches && Observe(&implicit) == 1);
#endif
    ExitProcess(0);
}
#endif
