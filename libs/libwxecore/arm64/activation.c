// SPDX-License-Identifier: MIT
// Registry-backed, same-apartment COM activation. The shared server loader
// retains its DLL until process exit so an object can outlive its factory.
#include <stdint.h>
#include <stddef.h>
typedef uint32_t u32;
typedef struct { uint8_t bytes[16]; } Guid;
#define API
#define WIN(name, bytes) __declspec(dllexport)
#define IMPORT __declspec(dllimport)
IMPORT u32 GetCurrentThreadId(void);
IMPORT uintptr_t LoadLibraryW(const uint16_t *);
IMPORT int FreeLibrary(uintptr_t);
IMPORT void *GetProcAddress(uintptr_t, const char *);
IMPORT long RegOpenKeyExW(uintptr_t, const uint16_t *, u32, u32, uintptr_t *);
IMPORT long RegGetValueW(uintptr_t, const uint16_t *, const uint16_t *, u32, u32 *, void *, u32 *);
IMPORT long RegCloseKey(uintptr_t);
int StringFromGUID2(const uint8_t *, uint16_t *, int);
u32 CoGetApartmentType(int *, int *);
#include "activation_shared.h"

// Look up the key once. A missing value in the user's key must never
// select a path or threading model from a different registration.
static long registration(const uint16_t *key, uint16_t *path, uint16_t *model) {
    uint16_t full[96] = L"Software\\Classes\\";
    unsigned n = sizeof(L"Software\\Classes\\") / 2 - 1;
    while (*key && n < 95) full[n++] = *key++;
    if (*key) return 206;
    full[n] = 0;
    uintptr_t h;
    long err = RegOpenKeyExW(0x80000001u, full, 0, 1, &h);
    if (err == 2 || err == 3) err = RegOpenKeyExW(0x80000002u, full, 0, 1, &h);
    if (err) return err;
    err = class_string(h, NULL, path, 512);
    if (!err) {
        err = class_string(h, L"ThreadingModel", model, 32);
        if (err == 2 || err == 3) { model[0] = 0; err = 0; }
    }
    RegCloseKey(h);
    return err;
}

#include "activation_server.h"

u32 WIN(CoGetClassObject, 20)
CoGetClassObject(const Guid *id, u32 context, void *server, const Guid *iid, void **out) {
    if (!out) return BAD_PTR;
    *out = NULL;
    if (!id || !iid || !context) return INVALID_ARG;
    if (server || !(context & INPROC_SERVER)) return NOT_IMPL;
    int type, qualifier;
    u32 hr = CoGetApartmentType(&type, &qualifier);
    if (hr) return hr;
    return inproc_class(id, iid, out, type == 1 ? 0 : GetCurrentThreadId());
}
#include "activation_create.h"
