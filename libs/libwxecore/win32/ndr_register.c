// SPDX-License-Identifier: MIT
// Registration of the proxies and stubs that MIDL generates. The keys are
// those of Windows: the factory below CLSID, each interface below Interface.
#include "dispatcher.h"
typedef uint8_t u8;
long __stdcall RegCreateKeyExW(uintptr_t, const u16 *, u32, u16 *, u32, u32, void *, uintptr_t *, u32 *);
long __stdcall RegSetValueExW(uintptr_t, const u16 *, u32, u32, const void *, u32);
long __stdcall RegCloseKey(uintptr_t);
long __stdcall RegDeleteTreeW(uintptr_t, const u16 *);
DISPATCH_IMPORT u32 __stdcall GetLastError(void);
DISPATCH_IMPORT u32 __stdcall GetModuleFileNameW(uintptr_t, u16 *, u32);

typedef struct {
    const u8 *iid;
    const void *server;
    u32 methods;
    const void *dispatch;
} StubHeader; // CInterfaceStubHeader
typedef struct {
    const void *const *proxies;
    const StubHeader *const *stubs;
    const char *const *names;
    const void *const *delegated;
    const void *find;
    u16 count, version;
    const void *async;
    intptr_t reserved[3];
} ProxyFile; // ProxyFileInfo
_Static_assert(sizeof(ProxyFile) == (sizeof(void *) == 4 ? 40 : 80), "ProxyFileInfo");

static u16 *put(u16 *out, const u16 *text) {
    while ((*out = *text++)) ++out;
    return out;
}
static u16 *put_id(u16 *out, const u8 *id) {
    static const u8 order[] = {3, 2, 1, 0, 5, 4, 7, 6, 8, 9, 10, 11, 12, 13, 14, 15};
    *out++ = '{';
    for (u32 i = 0; i < 16; ++i) {
        if (i == 4 || i == 6 || i == 8 || i == 10) *out++ = '-';
        *out++ = "0123456789ABCDEF"[id[order[i]] >> 4];
        *out++ = "0123456789ABCDEF"[id[order[i]] & 15];
    }
    *out++ = '}';
    *out = 0;
    return out;
}
static long store(const u16 *path, const u16 *name, const u16 *text) {
    uintptr_t key;
    long err = RegCreateKeyExW((uintptr_t)(intptr_t)(int32_t)0x80000000u, path, 0, NULL, 0, 0x20006, NULL, &key, NULL);
    if (err) return err;
    u32 n = 0;
    while (text[n]) ++n;
    err = RegSetValueExW(key, name, 0, 1, text, 2 * (n + 1));
    RegCloseKey(key);
    return err;
}
static u32 result(long err) { return err ? 0x80070000u | (u32)err : 0; }

// Without a class of its own, the factory goes by the first interface.
static const u8 *factory_id(const ProxyFile *const *files, const u8 *id) {
    if (id || !files) return id;
    for (; *files; ++files)
        if ((*files)->count) return (*files)->stubs[0]->iid;
    return NULL;
}

u32 WIN(NdrDllRegisterProxy, 12) NdrDllRegisterProxy(uintptr_t module, const ProxyFile *const *files, const u8 *id) {
    u16 image[300], path[128], class[40], number[12], text[260];
    if (!files || !(id = factory_id(files, id))) return 0x80070057u;
    u32 n = GetModuleFileNameW(module, image, 300);
    if (!n || n >= 300) return 0x80070000u | (n ? 206u : GetLastError());
    put_id(class, id);
    u16 *end = put(put(path, L"CLSID\\"), class);
    long err = store(path, NULL, L"PSFactoryBuffer");
    put(end, L"\\InProcServer32");
    if (!err) err = store(path, NULL, image);
    if (!err) err = store(path, L"ThreadingModel", L"Both");
    for (; *files && !err; ++files)
        for (u32 i = 0; i < (*files)->count && !err; ++i) {
            const StubHeader *stub = (*files)->stubs[i];
            const char *name = (*files)->names[i];
            u32 k = 0;
            for (; name[k] && k < 259; ++k) text[k] = (u8)name[k];
            text[k] = 0;
            end = put_id(put(path, L"Interface\\"), stub->iid);
            err = store(path, NULL, text);
            put(end, L"\\ProxyStubClsid32");
            if (!err) err = store(path, NULL, class);
            u16 *digit = number + 11;
            u32 methods = stub->methods;
            *digit = 0;
            do *--digit = (u16)('0' + methods % 10);
            while (methods /= 10);
            put(end, L"\\NumMethods");
            if (!err) err = store(path, NULL, digit);
        }
    return result(err);
}
u32 WIN(NdrDllUnregisterProxy, 12) NdrDllUnregisterProxy(uintptr_t module, const ProxyFile *const *files, const u8 *id) {
    u16 path[128];
    (void)module;
    if (!files || !(id = factory_id(files, id))) return 0x80070057u;
    const uintptr_t classes = (uintptr_t)(intptr_t)(int32_t)0x80000000u;
    long err = 0, one;
    for (; *files; ++files)
        for (u32 i = 0; i < (*files)->count; ++i) {
            put_id(put(path, L"Interface\\"), (*files)->stubs[i]->iid);
            if ((one = RegDeleteTreeW(classes, path)) && one != 2 && !err) err = one;
        }
    put_id(put(path, L"CLSID\\"), id);
    if ((one = RegDeleteTreeW(classes, path)) && one != 2 && !err) err = one;
    return result(err);
}
// NdrDllGetClassObject gives out no factory that could still be in use.
u32 WIN(NdrDllCanUnloadNow, 4) NdrDllCanUnloadNow(void *factory) {
    (void)factory;
    return 0;
}
