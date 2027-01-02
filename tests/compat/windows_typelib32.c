// SPDX-License-Identifier: MIT
// An independent WIDL-generated MSFT library, as both raw TLB and resource.
#include <stdint.h>
typedef uint32_t U;
typedef uint16_t W;
#define API __declspec(dllimport) __stdcall
API __declspec(noreturn) void ExitProcess(U);

#ifdef SIDECAR
int __stdcall DllMain(U instance, U reason, void *reserved) {
    (void)instance;
    (void)reason;
    (void)reserved;
    ExitProcess(90); // Resource inspection must not execute this library.
}
#else
typedef struct {
    U id[4], locale, system;
    W major, minor, flags, padding;
} Attr;
_Static_assert(sizeof(Attr) == 32, "PE32 TLIBATTR");
typedef struct Library Library;
struct Library {
    const struct {
        U (__stdcall *query)(Library *, const U *, Library **);
        U (__stdcall *add)(Library *);
        U (__stdcall *release)(Library *);
        U (__stdcall *count)(Library *);
        void *info;
        U (__stdcall *kind)(Library *, U, U *);
        void *of_guid;
        U (__stdcall *attr)(Library *, Attr **);
        void *comp;
        U (__stdcall *docs)(Library *, int, W **, W **, U *, W **);
        void *is_name, *find_name;
        void (__stdcall *free_attr)(Library *, Attr *);
    } *v;
};
API U LoadLibraryA(const char *);
API int FreeLibrary(U);
API void *GetProcAddress(U, const char *);
API U GetModuleHandleW(const W *);
API U LoadTypeLib(const W *, Library **);
API U LoadTypeLibEx(const W *, U, Library **);
API U RegisterTypeLib(Library *, const W *, const W *);
API void SysFreeString(W *);
API U RegOpenKeyExW(U, const W *, U, U, U *);
API U RegQueryValueExW(U, const W *, U *, U *, void *, U *);
API U RegCloseKey(U);
API U RegDeleteTreeW(U, const W *);

#define ROOT 0x80000000u
#define KEY L"TypeLib\\{54E6E981-6345-42EF-B601-F35B72500718}"
#define VERSION KEY L"\\4.2"
static const W dll[] = L"C:\\game\\lib32.dll";
static const W description[] = L"WXE TypeLib probe";

static int equal(const W *s, const W *t) {
    if (!s || !t) return 0;
    while (*s && *s == *t) { ++s; ++t; }
    return *s == *t;
}
static int value(const W *path, const W *text) {
    U key, type, n = 0;
    while (text[n]) ++n;
    W data[128];
    U bytes = sizeof data;
    if (RegOpenKeyExW(ROOT, path, 0, 1, &key)) return 0;
    U rc = RegQueryValueExW(key, 0, 0, &type, data, &bytes);
    return !RegCloseKey(key) && !rc && type == 1 && bytes == (n + 1) * 2 && equal(data, text);
}
static U inspect(Library *lib) {
    static const U unknown[] = {0, 0, 0xc0, 0x46000000};
    static const U typelib[] = {0x20402, 0, 0xc0, 0x46000000};
    static const U typeinfo[] = {0x20401, 0, 0xc0, 0x46000000};
    static const U id[] = {0x54e6e981, 0x42ef6345, 0x5bf301b6, 0x18075072};
    Library *same = 0;
    if (lib->v->query(lib, unknown, &same) || same != lib || !same->v->release(same)) return 20;
    if (lib->v->query(lib, typelib, &same) || same != lib || !same->v->release(same)) return 21;
    if (lib->v->query(lib, typeinfo, &same) != 0x80004002 || same) return 22;
    if (lib->v->add(lib) < 2 || !lib->v->release(lib)) return 23;
    U kind = ~0u;
    if (lib->v->count(lib) != 1 || lib->v->kind(lib, 0, &kind) || kind != 0) return 24;
    if (!(lib->v->kind(lib, 1, &kind) >> 31)) return 25;
    Attr *a = 0;
    if (lib->v->attr(lib, &a) || !a) return 26;
    for (U i = 0; i < 4; ++i) if (a->id[i] != id[i]) return 27;
    if (a->locale != 0x409 || a->system != 1 || a->major != 4 || a->minor != 2 || a->flags) return 28;
    lib->v->free_attr(lib, a);
    W *name = 0, *doc = 0;
    if (lib->v->docs(lib, -1, &name, &doc, 0, 0) || !equal(name, L"WxeProbe") ||
        !equal(doc, description)) return 29;
    SysFreeString(name);
    SysFreeString(doc);
    return 0;
}
static U registration(Library *lib) {
    if (RegisterTypeLib(lib, dll, 0)) return 40;
    if (!value(VERSION, description)) return 41;
    if (!value(VERSION L"\\409\\win32", dll)) return 42;
    if (!value(VERSION L"\\FLAGS", L"0")) return 43;
    if (!value(VERSION L"\\HELPDIR", L"C:\\game")) return 44;
    if (RegisterTypeLib(lib, dll, L"C:\\game\\Help") ||
        !value(VERSION L"\\HELPDIR", L"C:\\game\\Help")) return 45;
    return 0;
}
static U extended(void) {
    enum { REGKIND_REGISTER = 1, REGKIND_NONE = 2 };
    U key;
    Library *lib = 0;
    if (LoadTypeLibEx(dll, 3, &lib) != 0x80070057 || lib) return 50;
    lib = (Library *)1;
    if (!(LoadTypeLibEx(L"C:\\game\\bad32.dll", REGKIND_REGISTER, &lib) >> 31) || lib) return 51;
    if (RegOpenKeyExW(ROOT, KEY, 0, 1, &key) != 2) return 52;
    if (LoadTypeLibEx(dll, REGKIND_NONE, &lib) || !lib) return 53;
    if (inspect(lib) || lib->v->release(lib)) return 54;
    if (RegOpenKeyExW(ROOT, KEY, 0, 1, &key) != 2) return 55;
    lib = 0;
    if (LoadTypeLibEx(dll, REGKIND_REGISTER, &lib) || !lib) return 56;
    if (!value(VERSION, description) || !value(VERSION L"\\409\\win32", dll)) return 57;
    if (inspect(lib) || lib->v->release(lib)) return 58;
    if (RegDeleteTreeW(ROOT, KEY) || RegOpenKeyExW(ROOT, KEY, 0, 1, &key) != 2) return 59;
    return 0;
}
void mainCRTStartup(void) {
    U ole = LoadLibraryA("oleaut32.dll");
    if (!ole || GetProcAddress(ole, (const char *)161) != (void *)LoadTypeLib ||
        GetProcAddress(ole, (const char *)163) != (void *)RegisterTypeLib) ExitProcess(10);
    U key;
    if (RegOpenKeyExW(ROOT, KEY, 0, 1, &key) != 2) ExitProcess(11);
    Library *lib = (Library *)1;
    if (!(LoadTypeLib(L"C:\\game\\bad32.dll", &lib) >> 31) || lib) ExitProcess(12);
    if (LoadTypeLib(L"C:\\game\\lib32.tlb", &lib) || !lib) ExitProcess(13);
    U code = inspect(lib);
    if (code) ExitProcess(code);
    if (lib->v->release(lib)) ExitProcess(14);
    if (LoadTypeLib(dll, &lib) || !lib || GetModuleHandleW(L"lib32.dll")) ExitProcess(15);
    code = inspect(lib);
    if (code) ExitProcess(code + 10);
    if (RegOpenKeyExW(ROOT, KEY, 0, 1, &key) != 2) ExitProcess(16);
    code = registration(lib);
    if (lib->v->release(lib) && !code) code = 46;
    if (RegDeleteTreeW(ROOT, KEY) && !code) code = 47;
    if (!code && RegOpenKeyExW(ROOT, KEY, 0, 1, &key) != 2) code = 48;
    if (!code) code = extended();
    if (!FreeLibrary(ole) && !code) code = 49;
    ExitProcess(code);
}
#endif
