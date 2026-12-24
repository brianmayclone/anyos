// SPDX-License-Identifier: MIT
// Registration-free COM: the program depends on a private assembly whose
// manifest and server it writes first, then runs itself again. Must lie on drive C.
#include <stdint.h>
#define API(type) __declspec(dllimport) type __stdcall
typedef uint32_t U;
typedef uint16_t W;
typedef struct { uint8_t b[16]; } Guid;
typedef struct { U cb; void *a[3]; U b[8]; W c[2]; void *d, *e[3]; } Startup;
typedef struct { uintptr_t process, thread; U pid, tid; } Process;
API(U) CoInitializeEx(void *, U);
API(U) CoGetPSClsid(const Guid *, Guid *);
API(U) CoGetClassObject(const Guid *, U, void *, const Guid *, void **);
API(U) GetModuleFileNameW(uintptr_t, W *, U);
API(W *) GetCommandLineW(void);
API(uintptr_t) CreateFileW(const W *, U, U, void *, U, U, uintptr_t);
API(int) WriteFile(uintptr_t, const void *, U, U *, void *);
API(int) DeleteFileW(const W *);
API(int) CloseHandle(uintptr_t);
API(int) CreateProcessW(const W *, W *, void *, void *, int, U, void *, const W *, Startup *, Process *);
API(U) WaitForSingleObject(uintptr_t, U);
API(int) GetExitCodeProcess(uintptr_t, U *);
API(void *) FindResourceW(void *, const W *, const W *);
API(void *) LoadResource(void *, void *);
API(void *) LockResource(void *);
API(U) SizeofResource(void *, void *);
API(void) ExitProcess(unsigned);
#define CHECK(x) if (!(x)) ExitProcess(__LINE__)
#define ID(n) {{0x78, 0x56, 0x34, 0x12, 0xcd, 0xab, 0x01, 0xef, 0x80, 1, 2, 3, 4, 5, 6, n}}
#define TEXT_ID(n) "{12345678-abcd-EF01-8001-02030405060" n "}"
typedef struct { const void *const *vt; Guid asked; } Server;
#ifdef SERVER
static U __stdcall one(void *o) { (void)o; return 1; }
static U __stdcall query(void *o, const Guid *iid, void **out) { (void)iid; *out = o; return 0; }
static const void *const methods[] = {query, one, one};
static Server server = {.vt = methods};
U __stdcall DllGetClassObject(const Guid *id, const Guid *iid, void **out) {
    (void)iid;
    server.asked = *id;
    *out = &server;
    return 0;
}
int __stdcall DllMain(void *module, U reason, void *reserved) { (void)module, (void)reason, (void)reserved; return 1; }
#else
static const Guid class = ID(1), external = ID(2), internal = ID(3), missing = ID(4), unknown = {{[8] = 0xc0, [15] = 0x46}};

static int same(const Guid *a, const Guid *b) {
    for (int i = 0; i < 16; ++i) if (a->b[i] != b->b[i]) return 0;
    return 1;
}
static W path[600], manifest[600], library[600], command[700];
static char text[2000];
static U used;
static void put(const char *s) { while (*s) text[used++] = *s++; }
static void write_file(const W *name, const void *data, U bytes) {
    U done;
    uintptr_t file = CreateFileW(name, 0x40000000, 0, 0, 2, 0, 0);
    CHECK(file != UINTPTR_MAX);
    CHECK(WriteFile(file, data, bytes, &done, 0) && done == bytes && CloseHandle(file));
}
static void write_manifest(void) {
    put("<?xml version=\"1.0\" encoding=\"UTF-8\"?><assembly xmlns=\"urn:schemas-microsoft-com:asm.v1\" manifestVersion=\"1.0\">"
        "<assemblyIdentity type=\"win32\" name=\"manifestcom\" version=\"1.0.0.0\"/><file name=\"manifestcom.dll\"><comClass clsid=\"" TEXT_ID("1") "\" threadingModel=\"Both\"/>"
        "<comInterfaceProxyStub iid=\"" TEXT_ID("3") "\" name=\"IInternal\" numMethods=\"4\"/></file>"
        "<comInterfaceExternalProxyStub iid=\"" TEXT_ID("2") "\" name=\"IExternal\" numMethods=\"5\" proxyStubClsid32=\"" TEXT_ID("1") "\"/>"
        "</assembly>");
    write_file(manifest, text, used);
}
static int served(void *object, const Guid *id) { return object && same(&((Server *)object)->asked, id); }
static void child(void) {
    Guid found;
    void *object = 0;
    CHECK(!CoInitializeEx(0, 2));
    CHECK(!CoGetPSClsid(&external, &found) && same(&found, &class));
    CHECK(!CoGetPSClsid(&internal, &found) && same(&found, &internal));
    CHECK(CoGetPSClsid(&missing, &found) == 0x80040155);
    CHECK(!CoGetClassObject(&class, 1, 0, &unknown, &object) && served(object, &class));
    CHECK(!CoGetClassObject(&internal, 1, 0, &unknown, &object) && served(object, &internal));
    CHECK(CoGetClassObject(&missing, 1, 0, &unknown, &object) == 0x80040154 && !object);
    ExitProcess(0);
}
void mainCRTStartup(void) {
    static Startup start = {.cb = sizeof start};
    Process process;
    U n = 0, cut = 0, code = 1;
    W *line = GetCommandLineW();
    while (line[n]) ++n;
    if (n && line[n - 1] == '#') child();
    n = GetModuleFileNameW(0, path, 600);
    CHECK(n && n < 560 && path[1] == ':');
    for (U i = 0; i < n; ++i) {
        command[i + 1] = manifest[i] = library[i] = path[i];
        if (path[i] == '\\') cut = i + 1;
    }
    command[0] = command[n + 1] = '"';
    command[n + 2] = ' ';
    command[n + 3] = '#';
    const W *tail = L"manifestcom.manifest";
    for (U i = 0; (manifest[cut + i] = tail[i]); ++i) {}
    tail = L"manifestcom.dll";
    for (U i = 0; (library[cut + i] = tail[i]); ++i) {}
    void *found = FindResourceW(0, (const W *)1, (const W *)10);
    CHECK(found);
    write_file(library, LockResource(LoadResource(0, found)), SizeofResource(0, found));
    write_manifest();
    CHECK(CreateProcessW(path, command, 0, 0, 0, 0, 0, 0, &start, &process));
    CHECK(!WaitForSingleObject(process.process, 30000) && GetExitCodeProcess(process.process, &code));
    CHECK(DeleteFileW(manifest) && DeleteFileW(library));
    ExitProcess(code);
}
#endif
