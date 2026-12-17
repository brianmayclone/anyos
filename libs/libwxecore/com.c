// SPDX-License-Identifier: MIT
// COM activation is process-private. WXE has no SCM, SSPI packages or RPC
// transports. Cross-process activation and proxying must fail closed.
#include <stddef.h>
#include <stdint.h>
#ifdef _M_IX86
#include "win32/runtime.h"
#define API __stdcall
uint32_t API GetCurrentThreadId(void);
static int principal(uint32_t *value) { return wxe_call(0x2aa, U(value), 0, 0, 0) == 1; }
#else
#define API
#define WIN(name, bytes) __declspec(dllexport)
__declspec(dllimport) uint32_t GetCurrentThreadId(void);
__declspec(dllimport) uint32_t WxeCurrentPrincipal(uint32_t *);
static int principal(uint32_t *value) { return WxeCurrentPrincipal(value) == 1; }
#endif
uint32_t API CoGetApartmentType(int *, int *);

enum {
    INVALID_ARG = 0x80070057u,
    BAD_PTR = 0x80004003u,
    NOT_IMPL = 0x80004001u,
    DENIED = 0x80070005u,
    TOO_LATE = 0x80010119u,
    NO_PACKAGES = 0x8001011au,
    WRONG_THREAD = 0x8001010eu,
    CLASS_NOT_REG = 0x80040154u,
    INPROC_SERVER = 1,
    MULTIPLEUSE = 1,
    MULTI_SEPARATE = 2,
    AUTH_DEFAULT = 0,
    AUTH_NONE = 1,
    AUTH_CONNECT = 2,
    IMP_IDENTIFY = 2,
    IMP_IMPERSONATE = 3,
    MAX_CLASSES = 64
};

typedef struct {
    uint32_t authn, authz;
    uint16_t *principal_name;
    uint32_t status;
} Service;

// No client callbacks, syscalls or allocation under this lock.
static unsigned char busy;
static void enter(void) {
    while (__atomic_test_and_set(&busy, __ATOMIC_ACQUIRE))
        __asm__ volatile("pause");
}
static void leave(void) { __atomic_clear(&busy, __ATOMIC_RELEASE); }

// In-process calls use the native address space and effective uid/gid.
// No RPC authentication package is advertised. The default may select only
// the local path, which cannot make or receive an unauthenticated RPC call.
static struct {
    uint32_t owner, authentication, impersonation;
} policy;

uint32_t WIN(CoInitializeSecurity, 36)
CoInitializeSecurity(void *descriptor, int32_t count, Service *services, void *reserved1,
                     uint32_t auth, uint32_t imp, void *auth_list, uint32_t caps, void *reserved3) {
    enter();
    int initialized = policy.authentication != 0;
    leave();
    if (initialized)
        return TOO_LATE;
    if (reserved1 || reserved3 || count < -1 || count > 1024 || (count > 0) != (services != NULL) ||
        auth > 6 || imp < 1 || imp > 4 || (caps & ~0x37ffu) ||
        (caps & 0x60) == 0x60 || (caps & 12) == 12 ||
        ((caps & 4) && (!descriptor || auth == AUTH_NONE)))
        return INVALID_ARG;
    if (descriptor || auth_list || caps || imp > IMP_IMPERSONATE)
        return NOT_IMPL;
    if (count > 0) {
        for (int32_t i = 0; i < count; ++i)
            services[i].status = 0x80090305u; // SEC_E_SECPKG_NOT_FOUND
        return NO_PACKAGES;
    }
    if (auth > AUTH_CONNECT)
        return NO_PACKAGES;
    uint32_t owner;
    if (!principal(&owner))
        return DENIED;
    enter();
    if (policy.authentication) {
        leave();
        return TOO_LATE;
    }
    policy.owner = owner;
    policy.authentication = auth == AUTH_DEFAULT ? AUTH_CONNECT : auth;
    policy.impersonation = imp;
    leave();
    return 0;
}

uint32_t WIN(CoQueryAuthenticationServices, 8)
CoQueryAuthenticationServices(uint32_t *count, Service **services) {
    if (!count || !services)
        return INVALID_ARG;
    // Explicit packages are rejected above. Neither the anyOS identity nor
    // the local vtable dispatch can serve as an SSPI authentication service.
    *services = NULL;
    *count = 0;
    return 0;
}

typedef struct {
    uint8_t bytes[16];
} Guid;
typedef struct Object Object;
typedef struct {
    uint32_t (API *query)(Object *, const Guid *, void **);
    uint32_t (API *add_ref)(Object *);
    uint32_t (API *release)(Object *);
    uint32_t (API *create)(Object *, void *, const Guid *, void **);
} Vtable;
struct Object {
    const Vtable *vt;
};
typedef struct {
    Guid id;
    Object *object;
    uint32_t cookie, apartment, owner, readers;
} Registration;
static Registration classes[MAX_CLASSES];
static uint32_t sequence;

static int equal_id(const Guid *a, const Guid *b) {
    for (unsigned i = 0; i < 16; ++i)
        if (a->bytes[i] != b->bytes[i])
            return 0;
    return 1;
}

// Each STA has a separate thread. All MTA threads share apartment zero.
static uint32_t caller(uint32_t *apt, uint32_t *owner) {
    int type, qualifier;
    uint32_t hr = CoGetApartmentType(&type, &qualifier);
    if (hr)
        return hr;
    *apt = type == 1 ? 0 : GetCurrentThreadId();
    if ((type != 1 && !*apt) || !principal(owner))
        return DENIED;
    enter();
    if (policy.authentication && policy.owner != *owner)
        hr = DENIED;
    leave();
    return hr;
}

uint32_t WIN(CoRegisterClassObject, 20)
CoRegisterClassObject(const Guid *id, Object *object, uint32_t context, uint32_t mode, uint32_t *cookie) {
    if (!cookie)
        return BAD_PTR;
    *cookie = 0;
    if (!id || !object || !object->vt)
        return INVALID_ARG;
    if (context != INPROC_SERVER || (mode != MULTIPLEUSE && mode != MULTI_SEPARATE))
        return NOT_IMPL;
    uint32_t apt, owner, hr = caller(&apt, &owner);
    if (hr)
        return hr;
    object->vt->add_ref(object);
    enter();
    hr = 0x8007000eu; // E_OUTOFMEMORY
    for (unsigned i = 0; i < MAX_CLASSES; ++i) {
        Registration *r = classes + i;
        if (r->object)
            continue;
        if (sequence == UINT32_MAX)
            break;
        r->object = object;
        r->apartment = apt;
        r->owner = owner;
        r->id = *id;
        r->cookie = ++sequence;
        *cookie = r->cookie;
        hr = 0;
        break;
    }
    leave();
    if (hr)
        object->vt->release(object);
    return hr;
}

// Revocation can happen inside QueryInterface itself. Pin the registration
// until its last reader leaves and run Release outside the table lock.
static Object *detach(Registration *r) {
    if (r->readers || r->cookie)
        return NULL;
    Object *object = r->object;
    r->object = NULL;
    return object;
}

uint32_t WIN(CoRevokeClassObject, 4) CoRevokeClassObject(uint32_t cookie) {
    if (!cookie)
        return INVALID_ARG;
    uint32_t apt, owner, hr = caller(&apt, &owner);
    if (hr)
        return hr;
    Object *object = NULL;
    hr = INVALID_ARG;
    enter();
    for (unsigned i = 0; i < MAX_CLASSES; ++i) {
        Registration *r = classes + i;
        if (r->cookie != cookie)
            continue;
        if (r->owner != owner)
            hr = DENIED;
        else if (r->apartment != apt)
            hr = WRONG_THREAD;
        else {
            r->cookie = 0;
            object = detach(r);
            hr = 0;
        }
        break;
    }
    leave();
    if (object)
        object->vt->release(object);
    return hr;
}

void wxe_com_leave(int mta) {
    uint32_t apt = mta ? 0 : GetCurrentThreadId();
    Object *release[MAX_CLASSES];
    unsigned n = 0;
    enter();
    for (unsigned i = 0; i < MAX_CLASSES; ++i) {
        Registration *r = classes + i;
        if (r->cookie && r->apartment == apt) {
            r->cookie = 0;
            Object *object = detach(r);
            if (object)
                release[n++] = object;
        }
    }
    leave();
    for (unsigned i = 0; i < n; ++i)
        release[i]->vt->release(release[i]);
}

uint32_t WIN(CoGetClassObject, 20)
CoGetClassObject(const Guid *id, uint32_t context, void *server, const Guid *iid, void **out) {
    if (!out)
        return BAD_PTR;
    *out = NULL;
    if (!id || !iid || !context)
        return INVALID_ARG;
    if (server || !(context & INPROC_SERVER))
        return NOT_IMPL;
    uint32_t apt, owner, hr = caller(&apt, &owner);
    if (hr)
        return hr;
    Registration *match = NULL;
    hr = CLASS_NOT_REG;
    enter();
    for (unsigned i = 0; i < MAX_CLASSES; ++i) {
        Registration *r = classes + i;
        if (!r->cookie || !equal_id(&r->id, id))
            continue;
        if (r->owner != owner)
            hr = DENIED;
        else if (r->apartment != apt)
            hr = WRONG_THREAD;
        else if (!match || r->cookie > match->cookie)
            match = r;
    }
    if (match)
        ++match->readers;
    leave();
    if (!match)
        return hr;
    Object *object = match->object;
    hr = object->vt->query(object, iid, out);
    enter();
    --match->readers;
    object = detach(match);
    leave();
    if (object)
        object->vt->release(object);
    return hr;
}

uint32_t WIN(CoCreateInstance, 20)
CoCreateInstance(const Guid *id, void *outer, uint32_t context, const Guid *iid, void **out) {
    static const Guid factory = {{1, 0, 0, 0, 0, 0, 0, 0, 0xc0, 0, 0, 0, 0, 0, 0, 0x46}};
    if (!out)
        return BAD_PTR;
    *out = NULL;
    if (!iid)
        return INVALID_ARG;
    void *result = NULL;
    uint32_t hr = CoGetClassObject(id, context, NULL, &factory, &result);
    if (hr)
        return hr;
    if (!result)
        return 0x80004002u; // E_NOINTERFACE
    Object *object = result;
    hr = object->vt->create(object, outer, iid, out);
    object->vt->release(object);
    return hr;
}
