// SPDX-License-Identifier: MIT
// Register a private per-user class, then reach the server only via OLE32.
#include <stdint.h>
typedef uint32_t U;
typedef uint16_t W;
typedef uintptr_t Key;
typedef struct { U word[4]; } Guid;
typedef struct Object Object;
typedef struct {
    U (*query)(Object *, const Guid *, Object **);
    U (*add)(Object *);
    U (*release)(Object *);
    U (*sum)(Object *, U, U, U *);
} Methods;
struct Object { const Methods *v; };

#define I __declspec(dllimport)
I __declspec(noreturn) void ExitProcess(U);
I long RegCreateKeyExW(Key, const W *, U, W *, U, U, void *, Key *, U *);
I long RegSetValueExW(Key, const W *, U, U, const void *, U);
I long RegDeleteValueW(Key, const W *);
I long RegCloseKey(Key);
I long RegDeleteKeyW(Key, const W *);
I U CoInitializeEx(void *, U);
I U CoCreateInstance(const Guid *, Object *, U, const Guid *, Object **);
I void CoUninitialize(void);

static U activate(void) {
    static const Guid cls = {{0x5d2a91e1, 0x43cf49c8, 0xf7616188, 0xe847a053}};
    static const Guid probe = {{0x5d2a91e2, 0x43cf49c8, 0xf7616188, 0xe847a053}};
    static const Guid unknown = {{0, 0, 0xc0, 0x46000000}};
    Object *obj = 0, *identity = 0;
    if (CoCreateInstance(&cls, 0, 1, &probe, &obj) || !obj) return 66;
    U sum = 0, status = 42;
    if (obj->v->sum(obj, 17, 25, &sum) || sum != 42) status = 67;
    if (obj->v->query(obj, &unknown, &identity) || !identity) status = 68;
    else if (identity->v->release(identity) != 1) status = 69;
    if (obj->v->release(obj)) status = 70;
    return status;
}

static U registered(void) {
    const Key user = 0xffffffff80000001ULL;
    static const W path[] = L"Software\\Classes\\CLSID\\{5D2A91E1-49C8-43CF-8861-61F753A047E8}";
    static const W child[] = L"InprocServer32";
    static const W dll[] = L"C:\\test\\wxe-factory.dll";
    static const W model[] = L"Both";
    Key root, key;
    U created = 0;
    if (RegCreateKeyExW(user, path, 0, 0, 0, 0x2001f, 0, &root, &created)) return 61;
    // Never update or remove an existing registration.
    if (created != 1) {
        RegCloseKey(root);
        return 62;
    }
    U status = 63;
    if (!RegCreateKeyExW(root, child, 0, 0, 0, 0x2001f, 0, &key, &created)) {
        if (created == 1) {
            status = 64;
            if (!RegSetValueExW(key, 0, 0, 1, dll, sizeof(dll))) {
                status = 65;
                if (!RegSetValueExW(key, L"ThreadingModel", 0, 1, model, sizeof(model))) {
                    status = activate();
                    if (RegDeleteValueW(key, L"ThreadingModel")) status = 71;
                }
                if (RegDeleteValueW(key, 0)) status = 72;
            }
        }
        if (RegCloseKey(key)) status = 73;
        if (created == 1 && RegDeleteKeyW(root, child)) status = 74;
    }
    if (RegCloseKey(root)) status = 75;
    if (RegDeleteKeyW(user, path)) status = 76;
    return status;
}

void mainCRTStartup(void) {
    if (CoInitializeEx(0, 2) >> 31) ExitProcess(60);
    U result = registered();
    CoUninitialize();
    ExitProcess(result);
}
