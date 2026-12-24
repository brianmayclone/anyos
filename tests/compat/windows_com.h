// SPDX-License-Identifier: MIT
// Same source runs in the independent Win64 and PE32 guest fixtures.
#pragma once
#include <stdint.h>
#include <stddef.h>

typedef struct {
    uint32_t authn, authz;
    uint16_t *name;
    uint32_t status;
} ComService;
#define COMAPI __declspec(dllimport) uint32_t __stdcall
COMAPI CoInitializeSecurity(void *, int32_t, ComService *, void *, unsigned, unsigned,
                            void *, unsigned, void *);
COMAPI CoQueryAuthenticationServices(uint32_t *, ComService **);
COMAPI CoRegisterClassObject(const void *, void *, uint32_t, uint32_t, uint32_t *);
COMAPI CoRevokeClassObject(uint32_t);
COMAPI CoGetClassObject(const void *, uint32_t, void *, const void *, void **);
COMAPI CoCreateInstance(const void *, void *, uint32_t, const void *, void **);
#undef COMAPI

static const uint8_t test_class[16] = {23, 45, 99};
static const uint8_t test_iid[16] = {44, 11, 99};
static uint32_t refs, active_class, revoke_in_query;
typedef struct Factory Factory;
typedef struct {
    uint32_t (__stdcall *query)(Factory *, const uint8_t *, void **);
    uint32_t (__stdcall *add)(Factory *);
    uint32_t (__stdcall *release)(Factory *);
    uint32_t (__stdcall *create)(Factory *, void *, const uint8_t *, void **);
} TestTable;
struct Factory {
    const TestTable *methods;
};

static uint32_t __stdcall factory_add(Factory *f) { (void)f; return ++refs; }
static uint32_t __stdcall factory_release(Factory *f) { (void)f; return --refs; }

static uint32_t __stdcall factory_query(Factory *f, const uint8_t *id, void **out) {
    *out = NULL;
    if (id[0] != 1 || id[8] != 0xc0 || id[15] != 0x46)
        return 0x80004002;
    if (revoke_in_query && (CoRevokeClassObject(active_class) || refs != 2))
        return 0x80004005;
    *out = f;
    factory_add(f);
    return 0;
}

static uint32_t __stdcall factory_create(Factory *f, void *outer, const uint8_t *iid, void **out) {
    if (outer)
        return 0x80040110;
    if (iid[0] != test_iid[0])
        return 0x80004002;
    *out = f;
    factory_add(f);
    return 0;
}

static int test_global_options(void) {
    static const uint8_t cls[16] = {0x4b, 3, [8] = 0xc0, [15] = 0x46};
    static const uint8_t iid[16] = {0x5b, 1, [8] = 0xc0, [15] = 0x46};
    typedef struct {
        void *query, *add;
        uint32_t (__stdcall *release)(void *);
        uint32_t (__stdcall *set)(void *, uint32_t, uintptr_t);
        uint32_t (__stdcall *get)(void *, uint32_t, uintptr_t *);
    } OptionsTable;
    void *obj = NULL;
    if (CoCreateInstance(cls, NULL, 1, iid, &obj) || !obj) return 1;
    const OptionsTable *vt = *(const OptionsTable **)obj;
    uintptr_t original, value, ro;
    if (vt->get(obj, 4, &ro) || vt->get(obj, 4, NULL) != 0x80004003 ||
        vt->set(obj, 4, 0x84) || vt->set(obj, 4, 0x10) != 0x80070057 ||
        vt->get(obj, 4, &value) || value != 0x84) return 5;
    if (vt->get(obj, 1, &original) || vt->set(obj, 1, 2) ||
        vt->set(obj, 1, 3) != 0x80070057 || vt->release(obj)) return 2;
    if (CoCreateInstance(cls, NULL, 1, iid, &obj) || !obj) return 3;
    vt = *(const OptionsTable **)obj;
    if (vt->get(obj, 4, &value) || value != 0x84 || vt->set(obj, 4, ro)) return 6;
    if (vt->get(obj, 1, &value) || value != 2 || vt->set(obj, 1, original) ||
        vt->release(obj)) return 4;
    return 0;
}

static int test_com(void) {
    static const TestTable methods = {factory_query, factory_add, factory_release, factory_create};
    static Factory f = {&methods};
    static ComService explicit_services[] = {{10, 0, NULL, 0}, {16, 0, NULL, 0}};
    ComService *list = explicit_services;
    uint32_t n = 2;
    if (CoInitializeSecurity(NULL, 1, NULL, NULL, 0, 3, NULL, 0, NULL) != 0x80070057 ||
        CoInitializeSecurity(NULL, -1, NULL, NULL, 0, 0, NULL, 0, NULL) != 0x80070057 ||
        CoInitializeSecurity(NULL, -1, NULL, NULL, 0, 3, NULL, 0x60, NULL) != 0x80070057 ||
        CoInitializeSecurity(NULL, -1, NULL, NULL, 7, 3, NULL, 0, NULL) != 0x80070057 ||
        CoInitializeSecurity(NULL, 2, list, NULL, 0, 3, NULL, 0, NULL) != 0x8001011a ||
        list[0].status != 0x80090305 || list[1].status != 0x80090305)
        return 121;
    if (CoInitializeSecurity(NULL, -1, NULL, NULL, 0, 3, NULL, 0, NULL) ||
        CoInitializeSecurity(NULL, 0, NULL, NULL, 1, 2, NULL, 0, NULL) != 0x80010119 ||
        CoQueryAuthenticationServices(NULL, &list) != 0x80070057 ||
        CoQueryAuthenticationServices(&n, &list) || n || list)
        return 122;
    if (test_global_options()) return 129;
    void *obj = &f;
    refs = 1;
    if (CoCreateInstance(test_class, NULL, 1, test_iid, &obj) != 0x80040154 || obj ||
        CoRegisterClassObject(test_class, &f, 4, 1, &active_class) || !active_class ||
        CoRevokeClassObject(active_class) || refs != 1 || CoRegisterClassObject(test_class, &f, 1, 2, &active_class) ||
        !active_class || refs != 2)
        return 123;
    if (CoGetClassObject(test_class, 1, &f, test_iid, &obj) != 0x80004001 || obj ||
        CoGetClassObject(test_class, 1, NULL, test_iid, &obj) != 0x80004002 || obj ||
        CoCreateInstance(test_class, NULL, 16, test_iid, &obj) != 0x80004001 || obj ||
        CoCreateInstance(test_class, &f, 1, test_iid, &obj) != 0x80040110 || obj || refs != 2)
        return 124;
    if (CoCreateInstance(test_class, NULL, 1, test_iid, &obj) || obj != &f ||
        refs != 3 || factory_release(obj) != 2 || CoRevokeClassObject(active_class) ||
        refs != 1 || CoRevokeClassObject(active_class) != 0x80070057 ||
        CoCreateInstance(test_class, NULL, 1, test_iid, &obj) != 0x80040154 || obj)
        return 125;
    revoke_in_query = 1;
    if (CoRegisterClassObject(test_class, &f, 1, 1, &active_class) ||
        CoCreateInstance(test_class, NULL, 1, test_iid, &obj) || obj != &f ||
        refs != 2 || factory_release(obj) != 1)
        return 126;
    revoke_in_query = 0;
    // The final registration must be cleaned up on apartment teardown.
    if (CoRegisterClassObject(test_class, &f, 1, 1, &active_class) || refs != 2)
        return 127;
    return 0;
}
