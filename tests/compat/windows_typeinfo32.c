// SPDX-License-Identifier: MIT
// Resolve the executable's own SLTG resource and invoke its dual interface.
#include <stdint.h>
#include <stddef.h>

typedef uint32_t U;
typedef uint16_t W;
typedef struct TypeLib TypeLib;
typedef struct TypeInfo TypeInfo;
typedef struct {
    W vt, reserved[3];
    union { int32_t number; int16_t boolean; };
    U high;
} Variant;
typedef struct { Variant *args; U *named; U count, named_count; } Params;
_Static_assert(sizeof(Variant) == 16 && sizeof(Params) == 16, "PE32 Automation ABI");

struct TypeLib {
    const struct {
        void *query, *add;
        U (__stdcall *release)(TypeLib *);
        void *count, *info, *kind;
        U (__stdcall *of_guid)(TypeLib *, const U *, TypeInfo **);
    } *v;
};
struct TypeInfo {
    const struct {
        void *query, *add;
        U (__stdcall *release)(TypeInfo *);
        void *attr, *comp, *func, *var, *names, *ref, *flags;
        U (__stdcall *ids)(TypeInfo *, const W **, U, U *);
        U (__stdcall *invoke)(TypeInfo *, void *, U, W, Params *, Variant *, void *, U *);
    } *v;
};
#define API __declspec(dllimport) __stdcall
API U LoadRegTypeLib(const U *, W, W, U, TypeLib **);
API __declspec(noreturn) void ExitProcess(U);

static const U libid[] = {0x45585761, 0, 0xc0, 0x46000000};
static const U iid[]   = {0x45585762, 0, 0xc0, 0x46000000};
typedef struct Dual Dual;
struct Dual {
    const struct Methods {
        void *unknown[3], *dispatch[4];
        U (__stdcall *read)(Dual *, int32_t, int16_t, int32_t *);
        U (__stdcall *option)(Dual *, Variant *);
    } *v;
};
static Dual instance;
static U calls;
static U __stdcall read_value(Dual *self, int32_t number, int16_t enabled, int32_t *out) {
    ++calls;
    if (self != &instance || number != -1234567 || enabled != -1 || !out)
        return 0x80070057;
    *out = number + 17;
    return 0;
}
static U options;
static U __stdcall option_value(Dual *self, Variant *value) {
    ++options;
    if (self != &instance || !value) return 0x80070057;
    if (options == 1 && value->vt == 10 && (U)value->number == 0x80020004)
        return 0; // Missing argument arrives as VT_ERROR / DISP_E_PARAMNOTFOUND.
    if (options == 2 && value->vt == 3 && value->number == -4567) return 0;
    return 0x80070057;
}
static const struct Methods methods = {.read = read_value, .option = option_value};
static Dual instance = {&methods};

static void check_optional(TypeInfo *info) {
    const W *name = L"Option";
    U member = 0, bad = UINT32_MAX;
    if (info->v->ids(info, &name, 1, &member) || member != 43) ExitProcess(20);
    Params params = {0};
    if (info->v->invoke(info, &instance, member, 1, &params, NULL, NULL, &bad) ||
        options != 1) ExitProcess(21);
    Variant arg = {.vt = 3, .number = -4567};
    params.args = &arg;
    params.count = 1;
    if (info->v->invoke(info, &instance, member, 1, &params, NULL, NULL, &bad) ||
        options != 2 || arg.vt != 3 || arg.number != -4567) ExitProcess(22);
    int32_t number = 7;
    Variant unsupported[] = {
        {.vt = 0x4003, .number = (int32_t)(uintptr_t)&number},
        {.vt = 13, .number = (int32_t)(uintptr_t)info},
        {.vt = 9, .number = (int32_t)(uintptr_t)&instance}
    };
    for (U i = 0; i < 3; ++i) {
        bad = UINT32_MAX;
        params.args = &unsupported[i];
        if (info->v->invoke(info, &instance, member, 1, &params, NULL, NULL, &bad)
            != 0x80020005 || bad != 0 || options != 2) ExitProcess(23 + i);
    }
}

void mainCRTStartup(void) {
    TypeLib *lib = (TypeLib *)1;
    if (LoadRegTypeLib(iid, 1, 2, 0, &lib) != 0x8002801d || lib) ExitProcess(10);
    if (LoadRegTypeLib(libid, 1, 2, 0, &lib) || !lib) ExitProcess(11);
    TypeInfo *info = NULL;
    if (lib->v->of_guid(lib, iid, &info) || !info) ExitProcess(12);
    lib->v->release(lib);

    const W *name = L"Missing";
    U member = 0;
    if (info->v->ids(info, &name, 1, &member) != 0x80020006 || member != UINT32_MAX)
        ExitProcess(13);
    name = L"Read";
    if (info->v->ids(info, &name, 1, &member) || member != 42) ExitProcess(14);

    // DISPPARAMS reverses positional arguments and omits the retval pointer.
    Variant args[2] = {{.vt = 11, .boolean = -1}, {.vt = 3, .number = -1234567}};
    Params params = {args, NULL, 2, 0};
    Variant result = {0};
    U bad = UINT32_MAX;
    if (info->v->invoke(info, &instance, member, 1, &params, &result, NULL, &bad))
        ExitProcess(15);
    if (calls != 1 || result.vt != 3 || result.number != -1234550) ExitProcess(16);
    args[1] = (Variant){.vt = 10, .number = (int32_t)0x80004005}; // VT_ERROR, not VT_I4
    bad = UINT32_MAX;
    if (info->v->invoke(info, &instance, member, 1, &params, &result, NULL, &bad)
        != 0x80020005 || bad != 1 || calls != 1) ExitProcess(17);
    check_optional(info);
    info->v->release(info);
    ExitProcess(0);
}
