// SPDX-License-Identifier: MIT
// Apartment-local activation and PE32 local servers.
#include <stddef.h>
#include <stdint.h>
#include "win32/accprop.h"
#include "win32/program_manifest.h"
#ifdef _M_IX86
#define API __stdcall
uint32_t API GetCurrentThreadId(void);
static int principal(uint32_t *value) { return wxe_call(0x2aa, U(value), 0, 0, 0) == 1; }
static int process_owner(uint32_t *value) { return wxe_call(0x31d, 19, U(value), 0, 0) == 1; }
#else
#define API
#define WIN(name, bytes) __declspec(dllexport)
__declspec(dllimport) uint32_t GetCurrentThreadId(void);
__declspec(dllimport) uint32_t WxeCurrentPrincipal(uint32_t *);
static int principal(uint32_t *value) { return WxeCurrentPrincipal(value) == 1; }
__declspec(dllimport) uint64_t WxeRestrict(uint32_t, uintptr_t, uint64_t);
static int process_owner(uint32_t *value) { return WxeRestrict(19, (uintptr_t)value, 0) == 1; }
#endif
#ifdef _M_IX86
uintptr_t API LoadLibraryW(const uint16_t *);
int API FreeLibrary(uintptr_t);
#else
__declspec(dllimport) uintptr_t LoadLibraryW(const uint16_t *);
__declspec(dllimport) int FreeLibrary(uintptr_t);
#endif

uintptr_t WIN(CoLoadLibrary, 8) CoLoadLibrary(const uint16_t *name, int auto_free) {
    // The automatic release flag belongs to 16-bit COM.
    (void)auto_free;
    return LoadLibraryW(name);
}

void WIN(CoFreeLibrary, 4) CoFreeLibrary(uintptr_t module) {
    FreeLibrary(module);
}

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
    LOCAL_SERVER = 4,
    MULTIPLEUSE = 1,
    MULTI_SEPARATE = 2,
    SUSPENDED = 4,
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

// In-process calls use the native address space and effective uid/gid. Calls
// between processes stay on this computer, in the kernel and with one account,
// so every level up to privacy holds for them, and cloaking changes nothing.
// No RPC authentication package is advertised.
static struct {
    uint32_t owner, authentication, impersonation, refused;
} policy;
uint32_t wxe_com_access(const void *descriptor, uint32_t principal);
static uint32_t outside_calls(void) {
    enter();
    uint32_t refused = policy.refused;
    leave();
    return refused ? DENIED : 0;
}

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
    // MUTUAL_AUTH, the two kinds of cloaking and NO_CUSTOM_MARSHAL
    if (auth_list || (caps & ~0x2061u))
        return NOT_IMPL;
    if (count > 0) {
        for (int32_t i = 0; i < count; ++i)
            services[i].status = 0x80090305u; // SEC_E_SECPKG_NOT_FOUND
        return NO_PACKAGES;
    }
    uint32_t owner, access = 0;
    if (!process_owner(&owner))
        return DENIED;
    if (descriptor) {
        access = wxe_com_access(descriptor, owner);
        if (access && access != 5)
            return access == 50 ? NOT_IMPL : 0x80070000u | access;
    }
    enter();
    if (policy.authentication) {
        leave();
        return TOO_LATE;
    }
    policy.owner = owner;
    policy.authentication = auth == AUTH_DEFAULT ? AUTH_CONNECT : auth;
    policy.impersonation = imp;
    policy.refused = access != 0;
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
static int remote_pump(void);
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
#ifdef _M_IX86
    uint32_t ticket, local;
    Object *instance;
#endif
    uint32_t context, mode, claimed;
    uint32_t published; // other processes can activate it, see remote.h
} Registration;
static Registration classes[MAX_CLASSES];
static uint32_t sequence;

// Applications can override a built-in ProgID or register their own
// apartment-local class.
static const Guid dom_document = {{0x90, 0xbf, 0x33, 0x29, 0x36, 0x7b, 0xd2, 0x11,
                                   0xb2, 0x0e, 0, 0xc0, 0x4f, 0x98, 0x3e, 0x60}};
// Version-independent class of MSXML 3, behind the ProgID Msxml2.DOMDocument.
static const Guid dom_document26 = {{0x11, 0x0f, 0xd9, 0xf6, 0x73, 0x9c, 0xd3, 0x11,
                                     0xb3, 0x2e, 0, 0xc0, 0x4f, 0x99, 0x0b, 0xb4}};
static const Guid dom_document30 = {{0x32, 0x8f, 0x07, 0xf5, 0x51, 0xc5, 0xd3, 0x11,
                                     0x89, 0xb9, 0x00, 0x00, 0xf8, 0x1f, 0xe2, 0x21}};
static const Guid dom_document60 = {{0x05, 0x6a, 0xd9, 0x88, 0x92, 0xf1, 0xd4, 0x11,
                                     0xa6, 0x5f, 0, 0x40, 0x96, 0x32, 0x51, 0xe5}};
static const Guid free_document60 = {{0x06, 0x6a, 0xd9, 0x88, 0x92, 0xf1, 0xd4, 0x11,
                                      0xa6, 0x5f, 0, 0x40, 0x96, 0x32, 0x51, 0xe5}};
static const Guid schema_cache60 = {{0x07, 0x6a, 0xd9, 0x88, 0x92, 0xf1, 0xd4, 0x11,
                                     0xa6, 0x5f, 0, 0x40, 0x96, 0x32, 0x51, 0xe5}};
static const Guid sax_reader60 = {{0x0c, 0x6a, 0xd9, 0x88, 0x92, 0xf1, 0xd4, 0x11,
                                   0xa6, 0x5f, 0, 0x40, 0x96, 0x32, 0x51, 0xe5}};
static const Guid sax_attributes60 = {{0x0e, 0x6a, 0xd9, 0x88, 0x92, 0xf1, 0xd4, 0x11,
                                       0xa6, 0x5f, 0, 0x40, 0x96, 0x32, 0x51, 0xe5}};
static const Guid sax_writer60 = {{0x0f, 0x6a, 0xd9, 0x88, 0x92, 0xf1, 0xd4, 0x11,
                                   0xa6, 0x5f, 0, 0x40, 0x96, 0x32, 0x51, 0xe5}};
static const Guid xsl_template60 = {{0x08, 0x6a, 0xd9, 0x88, 0x92, 0xf1, 0xd4, 0x11,
                                     0xa6, 0x5f, 0, 0x40, 0x96, 0x32, 0x51, 0xe5}};
#ifndef _M_IX86
static const Guid file_open_class = {{0x9c,0x5a,0x1c,0xdc,0x8a,0xe8,0xde,0x4d,
                                      0xa5,0xa1,0x60,0xf8,0x2a,0x20,0xae,0xf7}};
static const Guid file_save_class = {{0xf3,0xe2,0xb4,0xc0,0x21,0xba,0x73,0x47,
                                      0x8d,0xba,0x33,0x5e,0xc9,0x46,0xeb,0x8b}};
static uint32_t file_dialog_factory(const Guid *, void **, int);
uint32_t wxe_hlink_factory(const uint8_t *, const uint8_t *, void **);
#endif
static const Guid wic_class = {{0x62,0xf2,0xca,0xca,0x70,0x93,0x15,0x46,0xa1,0x3b,0x9f,0x55,0x39,0xda,0x4c,0x0a}};
uint32_t wxe_wic_factory(const uint8_t *, void **);
uint32_t wxe_xsl_factory(const uint8_t *, void **);
uint32_t wxe_sax_factory(const uint8_t *, const void *, void **);
uint32_t wxe_xml_schema_factory(const uint8_t *, void **);
uint32_t wxe_xml_factory(const uint8_t *, void **, int, int);
static const Guid acc_props = {{0x0b, 0x35, 0xf8, 0xb5, 0x48, 0x05, 0xb1, 0x48,
                                0xa6, 0xee, 0x88, 0xbd, 0, 0xb4, 0xa5, 0xe7}};

static int equal_id(const Guid *a, const Guid *b) {
    for (unsigned i = 0; i < 16; ++i)
        if (a->bytes[i] != b->bytes[i])
            return 0;
    return 1;
}

#include "known_folder_com.h"
#include "taskbar_com.h"
#include "win32/shell_link.h"
#ifdef _WIN64
__declspec(dllimport) void OutputDebugStringA(const char *);
#else
void API OutputDebugStringA(const char *);
#endif
#include "com_log.h"
#include "win32/error_report.h"
// Reports each kind of failure once per process.
static void com_failed(const char *what, const Guid *id, const char *problem, uint32_t hr) {
    enum { KINDS = 256 };
    static uint32_t seen[KINDS];
    uint32_t kind = hr;
    for (const char *c = problem; *c; ++c) kind = (kind << 5 | kind >> 27) ^ (uint8_t)*c;
    for (unsigned i = 0; i < 16; ++i) kind = (kind << 5 | kind >> 27) ^ id->bytes[i];
    if (__atomic_exchange_n(&seen[(kind ^ kind >> 11) % KINDS], kind, __ATOMIC_RELAXED) != kind)
        com_log(what, id, problem, hr);
}
static void com_call(const void *iid, uint32_t method, const char *ending, uint32_t hr) {
    char text[96] = "method 000 ";
    for (unsigned at = 9; at > 6; --at, method /= 10) text[at] = (char)('0' + method % 10);
    for (unsigned i = 0; ending[i] && i < 80; ++i) text[11 + i] = ending[i];
    com_failed("interface", iid, text, hr);
}
void wxe_com_call_failed(const void *iid, uint32_t method, uint32_t hr) { com_call(iid, method, "failed:", hr); }
void wxe_com_call_done(const void *iid, uint32_t method, uint32_t hr, const char *shape) {
#ifdef _M_IX86
    (void)iid, (void)method, (void)hr, (void)shape;
#else
    if (wxe_error_report()) com_call(iid, method, shape, hr);
#endif
}
#include "agile.h"
#ifdef _WIN64
#include "free_marshaler.h"
#include "global_table.h"
#endif

// IGlobalOptions is process-wide. The exception policy concerns inbound
// COM/RPC dispatch only. A direct, in-apartment vtable call never enters a
// proxy. Keep the setting independent of individual object lifetimes.
static const Guid options_class = {{0x4b, 3, [8] = 0xc0, [15] = 0x46}};
static const Guid options_iid = {{0x5b, 1, [8] = 0xc0, [15] = 0x46}};
static uint32_t exception_policy;
static uint32_t ro_settings;
uint32_t wxe_com_ro_settings(void) {
    return __atomic_load_n(&ro_settings, __ATOMIC_ACQUIRE);
}
typedef struct {
    const void *const *vt;
    uint32_t refs;
} GlobalOptions;
static const void *const options_factory[5], *const options_methods[5];

static uint32_t API options_add(GlobalOptions *obj) {
    return __atomic_add_fetch(&obj->refs, 1, __ATOMIC_RELAXED);
}
static uint32_t API options_release(GlobalOptions *obj) {
    uint32_t refs = __atomic_sub_fetch(&obj->refs, 1, __ATOMIC_ACQ_REL);
    if (!refs) free(obj);
    return refs;
}
static uint32_t API options_query(GlobalOptions *obj, const Guid *iid, void **out) {
    static const Guid unknown = {{[8] = 0xc0, [15] = 0x46}};
    static const Guid factory = {{1, [8] = 0xc0, [15] = 0x46}};
    if (!out) return BAD_PTR;
    *out = NULL;
    if (!iid) return INVALID_ARG;
    if (!equal_id(iid, &unknown) &&
        !equal_id(iid, obj->vt == options_factory ? &factory : &options_iid))
        return 0x80004002u;
    *out = obj;
    options_add(obj);
    return 0;
}
static uint32_t options_make(const void *const *vt, const Guid *iid, void **out) {
    GlobalOptions *obj = malloc(sizeof *obj);
    if (!obj) return 0x8007000eu;
    obj->vt = vt;
    obj->refs = 1;
    uint32_t hr = options_query(obj, iid, out);
    options_release(obj);
    return hr;
}
static uint32_t API options_create(GlobalOptions *obj, void *outer, const Guid *iid, void **out) {
    (void)obj;
    if (!out) return BAD_PTR;
    *out = NULL;
    if (outer) return 0x80040110u;
    return options_make(options_methods, iid, out);
}
static uint32_t API options_lock(GlobalOptions *obj, int lock) {
    (void)obj; (void)lock;
    return 0; // resident COM runtime
}
static uint32_t API options_set(GlobalOptions *obj, uint32_t property, uintptr_t value) {
    (void)obj;
    if (property == 4) {
        // COMGLB_RO_SETTINGS. WXE can preserve input and temporarily mask
        // pointer messages in attached STA queues. Other modes need their
        // own dispatch policies and are not silently accepted.
        if (value & ~(uintptr_t)0x8f) return INVALID_ARG;
        if ((value & 6) == 6) return INVALID_ARG;
        if (value & ~(uintptr_t)0x84) return NOT_IMPL;
        __atomic_store_n(&ro_settings, (uint32_t)value, __ATOMIC_RELEASE);
        return 0;
    }
    if (property != 1) return NOT_IMPL;
    if (value > 2) return INVALID_ARG;
    __atomic_store_n(&exception_policy, (uint32_t)value, __ATOMIC_RELEASE);
    return 0;
}
static uint32_t API options_get(GlobalOptions *obj, uint32_t property, uintptr_t *out) {
    (void)obj;
    if (!out) return BAD_PTR;
    if (property != 1 && property != 4) return NOT_IMPL;
    *out = property == 4 ? wxe_com_ro_settings()
                         : __atomic_load_n(&exception_policy, __ATOMIC_ACQUIRE);
    return 0;
}
static const void *const options_factory[] = {
    options_query, options_add, options_release, options_create, options_lock
};
static const void *const options_methods[] = {
    options_query, options_add, options_release, options_set, options_get
};

// Each STA has a separate thread. All MTA threads share apartment zero. They
// and the classes belong to the process: a service uses COM while one of its
// threads runs as a client.
static uint32_t caller(uint32_t *apt, uint32_t *owner) {
    int type, qualifier;
    uint32_t hr = CoGetApartmentType(&type, &qualifier);
    if (hr)
        return hr;
    *apt = type == 1 ? 0 : GetCurrentThreadId();
    if ((type != 1 && !*apt) || !process_owner(owner))
        return DENIED;
    enter();
    if (policy.authentication && policy.owner != *owner)
        hr = DENIED;
    leave();
    return hr;
}

#ifndef _M_IX86
__declspec(dllimport) u32 GetTickCount(void);
#endif
#include "win32/news.h"
#include "context_call.h"

// The current context is shared by the process MTA, and per-thread for
// STAs. The apartment owns one reference until final uninitialization.
// A detached context must not call into a later STA reusing the thread.
typedef struct ComContext {
    const void *const *vt, *const *threading; // IContextCallback, IComThreadingInfo
    struct ComContext *next;
    uint32_t refs, apartment, owner, disconnected;
} ComContext;
static ComContext *contexts;
static const Guid context_callback_id = {{0xda, 1, [8] = 0xc0, [15] = 0x46}};
static const Guid context_unknown_id = {{[8] = 0xc0, [15] = 0x46}};
static const Guid context_threading_id = {{0xce, 1, [8] = 0xc0, [15] = 0x46}};
static ComContext *context_of(void *threading) {
    return (ComContext *)((uint8_t *)threading - offsetof(ComContext, threading));
}
static uint32_t API context_add(ComContext *ctx) {
    return __atomic_add_fetch(&ctx->refs, 1, __ATOMIC_RELAXED);
}
static uint32_t API context_release(ComContext *ctx) {
    uint32_t refs = __atomic_sub_fetch(&ctx->refs, 1, __ATOMIC_ACQ_REL);
    if (!refs) free(ctx);
    return refs;
}
static uint32_t API context_query(ComContext *ctx, const Guid *iid, void **out) {
    if (!out) return BAD_PTR;
    *out = NULL;
    if (!iid) return INVALID_ARG;
    if (equal_id(iid, &context_threading_id)) *out = &ctx->threading;
    else if (equal_id(iid, &context_callback_id) || equal_id(iid, &context_unknown_id)) *out = ctx;
    else return 0x80004002;
    context_add(ctx);
    return 0;
}
#include "context_threading.h"
static uint32_t API context_invoke(ComContext *ctx, uint32_t (API *invoke)(void *), void *data,
                               const Guid *iid, int method, void *target) {
    (void)target;
    // The .NET runtime names method 2 of its own interface identifier.
    if (!invoke || !data || !iid || method < 0 || equal_id(iid, &context_unknown_id))
        return INVALID_ARG;
    if (__atomic_load_n(&ctx->disconnected, __ATOMIC_ACQUIRE)) return 0x80010108;
    uint32_t apt, owner, hr = caller(&apt, &owner);
    if (hr) return hr;
    if (owner != ctx->owner) return DENIED;
    return context_run(ctx->apartment, &ctx->disconnected, invoke, data);
}
static void context_leave(uint32_t apt) {
    enter();
    ComContext **p = &contexts;
    while (*p && (*p)->apartment != apt) p = &(*p)->next;
    ComContext *ctx = *p;
    if (ctx) {
        *p = ctx->next;
        __atomic_store_n(&ctx->disconnected, 1, __ATOMIC_RELEASE);
    }
    context_refuse(apt);
    leave();
    if (ctx) context_release(ctx);
}
uint32_t WIN(CoGetObjectContext, 8) CoGetObjectContext(const Guid *iid, void **out) {
    static const void *const vt[] = {context_query, context_add, context_release, context_invoke};
    if (!out) return BAD_PTR;
    *out = NULL;
    if (!iid) return INVALID_ARG;
    uint32_t apt, owner, hr = caller(&apt, &owner);
    if (hr) return hr;
    ComContext *fresh = malloc(sizeof *fresh);
    if (!fresh) return 0x8007000e;
    enter();
    ComContext *ctx = contexts;
    while (ctx && ctx->apartment != apt) ctx = ctx->next;
    if (!ctx) {
        *fresh = (ComContext){vt, threading_methods, contexts, 1, apt, owner, 0};
        ctx = contexts = fresh;
        fresh = NULL;
    }
    hr = ctx->owner == owner ? context_query(ctx, iid, out) : DENIED;
    leave();
    if (fresh) free(fresh);
    return hr;
}

static Object *detach(Registration *r);
#ifdef _M_IX86
#include "local_activation.h"
#endif
static Object *detach(Registration *);
static u32 remote_class(const Guid *, const Guid *, void **);
static u32 remote_publish(const Guid *);
static void remote_withdraw(const Guid *);
static void remote_leave(u32);

static uint32_t register_class(const Guid *id, Object *object, uint32_t context, uint32_t mode, uint32_t *cookie) {
    if (!cookie)
        return BAD_PTR;
    *cookie = 0;
    if (!id || !object || !object->vt)
        return INVALID_ARG;
    uint32_t apt, owner, hr = caller(&apt, &owner);
    if (hr)
        return hr;
#ifdef _M_IX86
    // A server can advertise both local and remote activation. Publish
    // only the local half to the same-user broker.
    if ((context == LOCAL_SERVER || context == (LOCAL_SERVER | 0x10)) &&
        (mode == 0 || mode == MULTIPLEUSE) && apt) {
        // The new way also serves 64-bit clients, and interfaces with proxies
        // of their own. Its entry is complete before the broker shows the class.
        const int publish = mode == MULTIPLEUSE && !remote_publish(id);
        object->vt->add_ref(object);
        enter();
        Registration *r = classes;
        while (r != classes + MAX_CLASSES && r->object) ++r;
        const int full = r == classes + MAX_CLASSES || sequence == UINT32_MAX;
        u32 key = 0;
        if (!full) {
            key = ++sequence;
            *r = (Registration){.id = *id, .object = object, .cookie = key, .apartment = apt, .owner = owner,
                                .local = mode == MULTIPLEUSE ? 2 : 1, .context = context, .mode = mode,
                                .published = publish};
        }
        leave();
        u32 ticket = full ? 0x8007000eu : local_call(mode == MULTIPLEUSE ? 18 : 1, U(id), 0);
        if (!ticket || ticket >> 31) {
            Object *drop = full ? object : NULL;
            if (!full) {
                enter();
                r->cookie = 0;
                drop = detach(r);
                leave();
            }
            if (publish) remote_withdraw(id);
            if (drop) drop->vt->release(drop);
            return ticket ? ticket : NOT_IMPL;
        }
        enter();
        r->ticket = ticket;
        __atomic_add_fetch(&local_count, 1, __ATOMIC_RELAXED);
        leave();
        *cookie = key;
        return 0;
    }
#endif
#ifdef _M_IX86
    if ((context != INPROC_SERVER || (mode != MULTIPLEUSE && mode != MULTI_SEPARATE)) &&
        (apt || !(context & LOCAL_SERVER)))
        return NOT_IMPL;
#endif
    // A class for other processes serves its own one, too.
    if (!(context & (INPROC_SERVER | LOCAL_SERVER)) || (context & ~0x15u)) return INVALID_ARG;
    if ((mode & ~SUSPENDED) > MULTI_SEPARATE) return NOT_IMPL;
    const int publish = !!(context & LOCAL_SERVER);
    if ((mode & ~SUSPENDED) == MULTIPLEUSE) context |= INPROC_SERVER;
    if (publish && (hr = remote_publish(id))) return hr;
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
        r->context = context;
        r->mode = mode;
        r->claimed = 0;
        r->published = publish;
        r->cookie = ++sequence;
        *cookie = r->cookie;
        hr = 0;
        break;
    }
    leave();
    if (hr) {
        object->vt->release(object);
        if (publish) remote_withdraw(id);
    }
    return hr;
}

uint32_t WIN(CoRegisterClassObject, 20)
CoRegisterClassObject(const Guid *id, Object *object, uint32_t context, uint32_t mode, uint32_t *cookie) {
    const uint32_t hr = register_class(id, object, context, mode, cookie);
    if (hr >> 31 && id) com_failed("class", id, "could not be offered:", hr);
    else if (id) com_failed("class", id, "is offered, context and mode:", context << 16 | (mode & 0xffff));
    return hr;
}

// Revocation can happen inside QueryInterface itself. Pin the registration
// until its last reader leaves and run Release outside the table lock.
static Object *detach(Registration *r) {
    if (r->readers || r->cookie)
        return NULL;
#ifdef _M_IX86
    if (r->ticket) {
        ++r->readers;
        leave();
        local_clear(r);
        enter();
        --r->readers;
    }
#endif
    Object *object = r->object;
#ifdef _M_IX86
    r->local = 0;
#endif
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
    Guid published;
    int withdraw = 0;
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
            withdraw = r->published;
            published = r->id;
            r->cookie = 0;
            object = detach(r);
            hr = 0;
        }
        break;
    }
    leave();
    if (withdraw) remote_withdraw(&published);
    if (object)
        object->vt->release(object);
    return hr;
}

// A server registers its classes suspended, and resumes all of them at once.
static uint32_t suspend_classes(uint32_t suspended) {
    uint32_t apt, owner, hr = caller(&apt, &owner);
    if (hr) return hr;
    enter();
    for (Registration *r = classes; r != classes + MAX_CLASSES; ++r)
        if (r->cookie && r->owner == owner && (r->context & LOCAL_SERVER))
            r->mode = (r->mode & ~SUSPENDED) | suspended;
    leave();
    return 0;
}
uint32_t WIN(CoSuspendClassObjects, 0) CoSuspendClassObjects(void) { return suspend_classes(SUSPENDED); }
uint32_t WIN(CoResumeClassObjects, 0) CoResumeClassObjects(void) { return suspend_classes(0); }

// The objects and locks of a server. Without any, it takes no new clients.
static uint32_t server_references;
uint32_t WIN(CoAddRefServerProcess, 0) CoAddRefServerProcess(void) {
    return __atomic_add_fetch(&server_references, 1, __ATOMIC_RELAXED);
}
uint32_t WIN(CoReleaseServerProcess, 0) CoReleaseServerProcess(void) {
    uint32_t left = __atomic_sub_fetch(&server_references, 1, __ATOMIC_ACQ_REL);
    if (!left) suspend_classes(SUSPENDED);
    return left;
}

static void marshal_leave(unsigned apartment);
static void rot_leave(uint32_t apt);
void wxe_com_leave(int mta) {
    uint32_t apt = mta ? 0 : GetCurrentThreadId();
    context_leave(apt);
    marshal_leave(apt);
    rot_leave(apt);
#ifdef _M_IX86
    class_leave(apt);
#endif
    Object *release[MAX_CLASSES];
    Guid published[MAX_CLASSES];
    unsigned n = 0, shared = 0;
    enter();
    for (unsigned i = 0; i < MAX_CLASSES; ++i) {
        Registration *r = classes + i;
        if (r->cookie && r->apartment == apt) {
            if (r->published) published[shared++] = r->id;
            r->cookie = 0;
            Object *object = detach(r);
            if (object)
                release[n++] = object;
        }
    }
    leave();
    while (shared) remote_withdraw(&published[--shared]);
    remote_leave(apt);
    for (unsigned i = 0; i < n; ++i)
        release[i]->vt->release(release[i]);
}

// One filter is retained until process teardown. Registration is independent
// of class cookies and apartments. Never invoke client code under the class lock.
typedef struct ActivationFilter ActivationFilter;
typedef struct {
    uint32_t (API *query)(ActivationFilter *, const Guid *, void **);
    uint32_t (API *addref)(ActivationFilter *);
    uint32_t (API *release)(ActivationFilter *);
    uint32_t (API *handle)(ActivationFilter *, uint32_t, const Guid *, Guid *);
} FilterMethods;
struct ActivationFilter { const FilterMethods *methods; };
static ActivationFilter *process_filter;

uint32_t WIN(CoRegisterActivationFilter, 4) CoRegisterActivationFilter(ActivationFilter *filter) {
    if (!filter)
        return INVALID_ARG;
    filter->methods->addref(filter);
    ActivationFilter *installed = NULL;
    if (__atomic_compare_exchange_n(&process_filter, &installed, filter, 0,
                                    __ATOMIC_RELEASE, __ATOMIC_RELAXED))
        return 0;
    filter->methods->release(filter);
    return installed == filter ? 0 : 0x800401f1u; // CO_E_ALREADYINITIALIZED
}

#ifdef _M_IX86
// A local server may itself be the client. Never hand a raw factory to
// another apartment. Keep the cookie revocable after a single-use claim.
static u32 local_class(const Guid *id, const Guid *iid, void **out, u32 apt, u32 owner) {
    Registration *match = NULL;
    enter();
    for (Registration *r = classes; r != classes + MAX_CLASSES; ++r) {
        if (r->local && r->cookie && r->ticket && r->apartment == apt &&
            r->owner == owner && equal_id(&r->id, id) && (!match || r->cookie > match->cookie))
            match = r;
    }
    if (match) ++match->readers;
    leave();
    if (!match) return remote_class(id, iid, out);

    // Serialize with the broker before calling arbitrary application code.
    // A competing external activation may already own this ticket.
    u32 hr = 0;
    if (match->local == 1) {
        if (local_call(19, match->ticket, 0)) {
            hr = CLASS_NOT_REG;
        } else {
            enter();
            match->ticket = 0;
            __atomic_sub_fetch(&local_count, 1, __ATOMIC_RELAXED);
            leave();
        }
    }
    Object *object = match->object;
    if (!hr) hr = object->vt->query(object, iid, out);
    enter();
    --match->readers;
    object = detach(match);
    leave();
    if (object) object->vt->release(object);
    return hr;
}
#endif

static u32 inproc_class(const Guid *, const Guid *, void **, u32);

#ifdef _M_IX86
#include "win32/dxdiag.h"
int wxe_graph_class(const void *id);
u32 wxe_graph_factory(const void *iid, void **out);
int wxe_sound_filter_class(const void *id);
u32 wxe_sound_filter_factory(const void *id, const void *iid, void **out);
int wxe_sound_class(const void *id);
u32 wxe_sound_factory(const void *id, const void *iid, void **out);
#endif
#include "win32/url_zones.h"
int wxe_netlist_class(const void *id);
int wxe_complete_class(const void *id);
uint32_t wxe_complete_factory(const void *iid, void **out);
uint32_t wxe_netlist_factory(const void *iid, void **out);
int wxe_text_services_class(const void *id);
uint32_t wxe_text_services_factory(const void *id, const void *iid, void **out);
int wxe_wbem_class(const void *id);
int wxe_ribbon_class(const void *id);
uint32_t wxe_ribbon_factory(const void *iid, void **out);
uint32_t wxe_wbem_factory(const void *iid, void **out);
int wxe_audio_class(const void *id);
uint32_t wxe_audio_factory(const void *iid, void **out);
#ifdef _WIN64
int wxe_mlang_class(const void *id);
uint32_t wxe_mlang_factory(const void *iid, void **out);
#endif
int wxe_browser_class(const void *id);
uint32_t wxe_browser_factory(const void *iid, void **out);
int wxe_debug_event_class(const void *id);
uint32_t wxe_debug_event_factory(const void *iid, void **out);
// CoCreateInstance asks for a factory here. Keep the requested object IID
// separately for diagnostics when the lookup fails before creation.
static uint32_t class_object(const Guid *id, uint32_t context, void *server, const Guid *iid,
                             void **out, const Guid *requested) {
    if (!out)
        return BAD_PTR;
    *out = NULL;
    if (!id || !iid || !context)
        return INVALID_ARG;
    if (server || (!(context & INPROC_SERVER) &&
                   context != LOCAL_SERVER && context != (LOCAL_SERVER | 0x10)))
        return NOT_IMPL;
    uint32_t apt, owner, hr = caller(&apt, &owner);
    if (hr)
        return hr;
    ActivationFilter *filter = __atomic_load_n(&process_filter, __ATOMIC_ACQUIRE);
    static const Guid no_replacement = {{0}};
    Guid replacement = no_replacement;
    if (filter) {
        // Direct class requests are ACTIVATIONTYPE_UNCATEGORIZED. Apply
        // substitutions exactly once, then use the ordinary access checks.
        hr = filter->methods->handle(filter, 0, id, &replacement);
        if (hr & 0x80000000u)
            return hr;
        // A successful filter can leave GUID_NULL to keep the original
        // class. A denied activation returned above must still fail.
        if (!hr && !equal_id(&replacement, &no_replacement))
            id = &replacement;
        hr = caller(&apt, &owner);
        if (hr)
            return hr;
    }
#ifdef _M_IX86
    if (context == LOCAL_SERVER || context == (LOCAL_SERVER | 0x10))
        return local_class(id, iid, out, apt, owner);
#endif
    Registration *match = NULL;
    hr = CLASS_NOT_REG;
    enter();
    for (unsigned i = 0; i < MAX_CLASSES; ++i) {
        Registration *r = classes + i;
#ifdef _M_IX86
        if (r->local) continue;
#endif
        if (r->claimed || (r->mode & SUSPENDED) || !(r->context & context & (INPROC_SERVER | LOCAL_SERVER)))
            continue;
        if (!r->cookie || !equal_id(&r->id, id))
            continue;
        if (r->owner != owner)
            hr = DENIED;
        else if (r->apartment != apt)
            hr = WRONG_THREAD;
        else if (!match || r->cookie > match->cookie)
            match = r;
    }
    if (match) {
        ++match->readers;
        // REGCLS_SINGLEUSE. The cookie stays valid until it is revoked.
        match->claimed = !(match->mode & (MULTIPLEUSE | MULTI_SEPARATE));
    }
    const int taken = match && match->claimed && match->published;
    leave();
    if (taken) remote_withdraw(id);
#ifndef _M_IX86
    if (!match && !(context & INPROC_SERVER)) {
        if (hr == (uint32_t)CLASS_NOT_REG) hr = remote_class(id, iid, out);
        if (hr == (uint32_t)CLASS_NOT_REG) com_missing(id, requested, context);
        return hr;
    }
#endif
    if (!match && hr == (uint32_t)CLASS_NOT_REG &&
        (equal_id(id, &dom_document) || equal_id(id, &dom_document26) || equal_id(id, &dom_document30) ||
         equal_id(id, &dom_document60) || equal_id(id, &free_document60)))
        return wxe_xml_factory(iid->bytes, out, equal_id(id, &free_document60),
                               equal_id(id, &dom_document26) || equal_id(id, &dom_document30));
#ifdef _M_IX86
    if (!match && hr == (uint32_t)CLASS_NOT_REG && equal_id(id, &dx_class))
        return dx_make(DX_FACTORY, iid, out);
    if (!match && hr == (uint32_t)CLASS_NOT_REG && wxe_graph_class(id))
        return wxe_graph_factory(iid, out);
    if (!match && hr == (uint32_t)CLASS_NOT_REG && wxe_sound_filter_class(id))
        return wxe_sound_filter_factory(id, iid, out);
    if (!match && hr == (uint32_t)CLASS_NOT_REG && wxe_sound_class(id))
        return wxe_sound_factory(id, iid, out);
#endif
    if (!match && hr == (uint32_t)CLASS_NOT_REG && equal_id(id, &schema_cache60))
        return wxe_xml_schema_factory(iid->bytes, out);
    if (!match && hr == (uint32_t)CLASS_NOT_REG && equal_id(id, &xsl_template60))
        return wxe_xsl_factory(iid->bytes, out);
    if (!match && hr == (uint32_t)CLASS_NOT_REG) {
        uint32_t sax = wxe_sax_factory(id->bytes, iid, out);
        if (sax != (uint32_t)CLASS_NOT_REG) return sax;
    }
    if (!match && hr == (uint32_t)CLASS_NOT_REG && wxe_browser_class(id))
        return wxe_browser_factory(iid, out);
    if (!match && hr == (uint32_t)CLASS_NOT_REG && wxe_debug_event_class(id))
        return wxe_debug_event_factory(iid, out);
#ifndef _M_IX86
    if (!match && hr == (uint32_t)CLASS_NOT_REG && equal_id(id, &file_open_class))
        return file_dialog_factory(iid, out, 0);
    if (!match && hr == (uint32_t)CLASS_NOT_REG && equal_id(id, &file_save_class))
        return file_dialog_factory(iid, out, 1);
    if (!match && hr == (uint32_t)CLASS_NOT_REG) {
        uint32_t link = wxe_hlink_factory(id->bytes, iid->bytes, out);
        if (link != (uint32_t)CLASS_NOT_REG) return link;
    }
    if (!match && hr == (uint32_t)CLASS_NOT_REG && equal_id(id, &gt_class))
        return gt_factory_query((void *)&gt_factory, iid, out);
    if (!match && hr == (uint32_t)CLASS_NOT_REG && wxe_mlang_class(id))
        return wxe_mlang_factory(iid, out);
    if (!match && hr == (uint32_t)CLASS_NOT_REG && wxe_wbem_class(id))
        return wxe_wbem_factory(iid, out);
    if (!match && hr == (uint32_t)CLASS_NOT_REG && wxe_ribbon_class(id))
        return wxe_ribbon_factory(iid, out);
#endif
    if (!match && hr == (uint32_t)CLASS_NOT_REG && wxe_audio_class(id))
        return wxe_audio_factory(iid, out);
    if (!match && hr == (uint32_t)CLASS_NOT_REG && equal_id(id, &wic_class))
        return wxe_wic_factory(iid->bytes, out);
    if (!match && hr == (uint32_t)CLASS_NOT_REG && equal_id(id, &options_class))
        return options_make(options_factory, iid, out);
    if (!match && hr == (uint32_t)CLASS_NOT_REG && wxe_link_class(id))
        return wxe_link_factory(iid, out);
    if (!match && hr == (uint32_t)CLASS_NOT_REG && equal_id(id, &taskbar_class))
        return task_make(task_factory, iid, out);
    if (!match && hr == (uint32_t)CLASS_NOT_REG && equal_id(id, &kf_class))
        return kf_make(kf_factory_vt, NULL, iid, out);
    if (!match && hr == (uint32_t)CLASS_NOT_REG && wxe_netlist_class(id))
        return wxe_netlist_factory(iid, out);
    if (!match && hr == (uint32_t)CLASS_NOT_REG && wxe_complete_class(id))
        return wxe_complete_factory(iid, out);
    if (!match && hr == (uint32_t)CLASS_NOT_REG && wxe_zones_class(id))
        return wxe_zones_factory(iid, out);
    if (!match && hr == (uint32_t)CLASS_NOT_REG && wxe_text_services_class(id))
        return wxe_text_services_factory(id, iid, out);
    if (!match && hr == (uint32_t)CLASS_NOT_REG && equal_id(id, &acc_props))
        return wxe_acc_factory(iid->bytes, out);
    if (!match && hr == (u32)CLASS_NOT_REG && (context & INPROC_SERVER) && !(context & ~0x17u)) {
        hr = inproc_class(id, iid, out, apt);
        if (hr >> 31 && hr != (u32)CLASS_NOT_REG) com_failed("class", id, "gave no class object:", hr);
        if (hr != (u32)CLASS_NOT_REG) return hr;
    }
#ifdef _M_IX86
    // CLSCTX_SERVER and CLSCTX_ALL allow local activation too. Prefer in-process
    // classes and preserve denials, apartment errors and unsupported modifiers.
    // Try a same-user factory, then a registered local service via SCM.
    if (!match && hr == (uint32_t)CLASS_NOT_REG && (context & LOCAL_SERVER) &&
        !(context & ~0x17u))
        hr = local_class(id, iid, out, apt, owner);
#else
    if (!match && hr == (uint32_t)CLASS_NOT_REG && (context & LOCAL_SERVER) && !(context & ~0x17u)) {
        hr = remote_class(id, iid, out);
        if (!hr) return 0;
    }
#endif
    if (!match && hr == (uint32_t)CLASS_NOT_REG)
        com_missing(id, requested, context);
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

uint32_t WIN(CoGetClassObject, 20)
CoGetClassObject(const Guid *id, uint32_t context, void *server, const Guid *iid, void **out) {
    return class_object(id, context, server, iid, out, iid);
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
    uint32_t hr = class_object(id, context, NULL, &factory, &result, iid);
    if (hr)
        return hr;
    if (!result)
        return 0x80004002u; // E_NOINTERFACE
    Object *object = result;
    hr = object->vt->create(object, outer, iid, out);
    object->vt->release(object);
    if (hr >> 31) com_failed("class", id, "made no object:", hr);
    return hr;
}

typedef struct { const Guid *iid; void *object; uint32_t hr; } InterfaceQuery; // MULTI_QI
uint32_t WIN(CoCreateInstanceEx, 24)
CoCreateInstanceEx(const Guid *id, void *outer, uint32_t context, void *server, uint32_t count,
                   InterfaceQuery *queries) {
    static const Guid unknown = {{[8] = 0xc0, [15] = 0x46}};
    if (!count || !queries) return INVALID_ARG;
    for (uint32_t i = 0; i < count; ++i) {
        if (!queries[i].iid || queries[i].object) return INVALID_ARG;
        queries[i].hr = 0x80004002u;
    }
    if (server) return NOT_IMPL; // another computer or identity
    // An aggregated object hands out nothing but its own IUnknown first.
    void *made = NULL;
    uint32_t hr = CoCreateInstance(id, outer, context, &unknown, &made), found = 0;
    if (hr >> 31) {
        for (uint32_t i = 0; i < count; ++i) queries[i].hr = hr;
        return hr;
    }
    Object *object = made;
    for (uint32_t i = 0; i < count; ++i) {
        queries[i].hr = object->vt->query(object, queries[i].iid, &queries[i].object);
        if (queries[i].hr >> 31) queries[i].object = NULL;
        else ++found;
    }
    object->vt->release(object);
    return found == count ? 0 : found ? 0x00080012u : 0x80004002u; // CO_S_NOTALLINTERFACES
}

// The class ID occupies exactly 16 bytes at the current stream position.
// Keep the original COM object's lifetime independent from its persistence view.
typedef struct {
    const struct StreamMethods {
        void *unknown[3];
        uint32_t (API *read)(void *, void *, uint32_t, uint32_t *);
        uint32_t (API *write)(void *, const void *, uint32_t, uint32_t *);
        uint32_t (API *seek)(void *, int64_t, uint32_t, uint64_t *);
    } *vt;
} ClassStream;
typedef struct Persist Persist;
struct Persist {
    const struct PersistMethods {
        uint32_t (API *query)(Persist *, const Guid *, void **);
        uint32_t (API *retain)(Persist *);
        uint32_t (API *release)(Persist *);
        uint32_t (API *class_id)(Persist *, Guid *);
        uint32_t (API *dirty)(Persist *);
        uint32_t (API *load)(Persist *, ClassStream *);
        uint32_t (API *save)(Persist *, ClassStream *, int);
    } *vt;
};

uint32_t WIN(ReadClassStm, 8) ReadClassStm(ClassStream *stream, Guid *id) {
    if (!stream || !id) return BAD_PTR;
    uint32_t n = 0;
    Guid value;
    uint32_t hr = stream->vt->read(stream, &value, sizeof value, &n);
    if ((int32_t)hr < 0) return hr;
    if (n != sizeof value) return 0x8003001eu; // STG_E_READFAULT
    *id = value;
    return 0;
}

uint32_t WIN(WriteClassStm, 8) WriteClassStm(ClassStream *stream, const Guid *id) {
    if (!stream || !id) return BAD_PTR;
    uint32_t n = 0;
    uint32_t hr = stream->vt->write(stream, id, sizeof *id, &n);
    if ((int32_t)hr < 0) return hr;
    return n == sizeof *id ? 0 : 0x8003001du; // STG_E_WRITEFAULT
}

#include "win32/com_stream.h"
#include "win32/agile_reference.h"
#ifdef _M_IX86
#include "win32/typeinfo.h"
#endif

uint32_t WIN(OleSaveToStream, 8) OleSaveToStream(Persist *obj, ClassStream *stream) {
    if (!obj || !stream) return BAD_PTR;
    Guid id;
    uint32_t hr = obj->vt->class_id(obj, &id);
    if (!hr) hr = WriteClassStm(stream, &id);
    return hr ? hr : obj->vt->save(obj, stream, 1);
}

uint32_t WIN(OleLoadFromStream, 12)
OleLoadFromStream(ClassStream *stream, const Guid *iid, void **out) {
    static const Guid persist = {{9, 1, 0, 0, 0, 0, 0, 0, 0xc0, 0, 0, 0, 0, 0, 0, 0x46}};
    static const Guid nil = {{0}};
    if (!out) return BAD_PTR;
    *out = NULL;
    if (!iid || !stream) return BAD_PTR;
    Guid id;
    uint32_t hr = ReadClassStm(stream, &id);
    if (hr || equal_id(&id, &nil)) return hr;
    void *result = NULL;
    hr = CoCreateInstance(&id, NULL, INPROC_SERVER, iid, &result);
    if (hr) return hr;
    if (!result) return 0x80004002u;
    Object *obj = result;
    void *view = NULL;
    hr = obj->vt->query(obj, &persist, &view);
    if (!hr && !view) hr = 0x80004002u;
    if (!hr) {
        Persist *p = view;
        hr = p->vt->load(p, stream);
        p->vt->release(p);
    }
    if ((int32_t)hr < 0) obj->vt->release(obj);
    else *out = result;
    return hr;
}

// COM class names are resolved through the WXE registry in this process's
// architecture view. Lookup never writes a CLSID or activates a server.
long API RegGetValueW(uintptr_t, const uint16_t *, const uint16_t *, unsigned,
                      unsigned *, void *, unsigned *);
enum { BAD_CLASS = 0x800401f3u, PROGID_LIMIT = 39 };

static int digit(uint16_t c) {
    if (c >= '0' && c <= '9')
        return c - '0';
    if (c >= 'A' && c <= 'F')
        return c - 'A' + 10;
    if (c >= 'a' && c <= 'f')
        return c - 'a' + 10;
    return -1;
}

static uint32_t parse_class(const uint16_t *text, Guid *out) {
    static const uint8_t order[] = {3, 2, 1, 0, 5, 4, 7, 6, 8, 9, 10, 11, 12, 13, 14, 15};
    Guid value;
    if (*text++ != '{')
        return BAD_CLASS;
    for (unsigned i = 0; i < 16; ++i) {
        if ((i == 4 || i == 6 || i == 8 || i == 10) && *text++ != '-')
            return BAD_CLASS;
        int high = digit(*text++);
        if (high < 0)
            return BAD_CLASS;
        int low = digit(*text++);
        if (low < 0)
            return BAD_CLASS;
        value.bytes[order[i]] = (uint8_t)(high * 16 + low);
    }
    if (*text++ != '}' || *text)
        return BAD_CLASS;
    *out = value;
    return 0;
}

static void null_class(Guid *out) {
    for (unsigned i = 0; i < 16; ++i)
        out->bytes[i] = 0;
}

static const struct {
    const uint16_t *name;
    const Guid *id;
} builtin_progids[] = {
    {L"Microsoft.XMLDOM", &dom_document},
    {L"MSXML.DOMDocument", &dom_document},
    {L"Msxml2.DOMDocument", &dom_document26},
    {L"Msxml2.DOMDocument.3.0", &dom_document30},
    {L"Msxml2.DOMDocument.6.0", &dom_document60},
    {L"Msxml2.FreeThreadedDOMDocument.6.0", &free_document60},
    {L"Msxml2.XMLSchemaCache.6.0", &schema_cache60},
    {L"Msxml2.XSLTemplate.6.0", &xsl_template60},
    {L"Msxml2.SAXXMLReader.6.0", &sax_reader60},
    {L"Msxml2.SAXAttributes.6.0", &sax_attributes60},
    {L"Msxml2.MXXMLWriter.6.0", &sax_writer60}
};
static const uint32_t class_roots[] = {0x80000001u, 0x80000000u, 0x80000002u};

static int progid_char(uint16_t c, unsigned at) {
    return (c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z') ||
           (at && ((c >= '0' && c <= '9') || c == '.'));
}

int API StringFromGUID2(const uint8_t *, uint16_t *, int);
#include "win32/com_service.h"

void *API GetProcAddress(uintptr_t, const char *);

static int model_is(const uint16_t *value, const char *lower) {
    while (*value && *lower) {
        unsigned c = *value++;
        if (c >= 'A' && c <= 'Z') c += 'a' - 'A';
        if (c != (unsigned)*lower++) return 0;
    }
    return !*value && !*lower;
}

// Keep one loader reference per successful server. Returned factories and
// their objects may outlive this call. Never hold the COM lock over DLL code.
typedef enum { MODEL_MAIN, MODEL_APARTMENT, MODEL_FREE } ClassModel;
static u32 inproc_elsewhere(const Guid *, const Guid *, void **, ClassModel);
static u32 inproc_class(const Guid *id, const Guid *iid, void **out, u32 apt) {
    static uintptr_t pinned[128];
    uint16_t key[64] = L"CLSID\\", path[512], model[32];
    ManifestClass declared;
    const int manifest = wxe_manifest_class(id, &declared); // comes before the registry
    if (StringFromGUID2(id->bytes, key + 6, 39) != 39) return INVALID_ARG;
    __builtin_memcpy(key + 44, L"\\InprocServer32", sizeof L"\\InprocServer32");
    long err = manifest ? 0 : class_string(key, NULL, path, 512);
    if (err == 2 || err == 3) return CLASS_NOT_REG;
    if (err) return activation_error(err);
    if (manifest) {
        unsigned n = 0;
        while (n < 511 && (path[n] = declared.path[n])) ++n;
        path[n] = 0;
        for (n = 0; (model[n] = declared.model[n]); ++n) {}
    }
    if (!((path[0] >= 'A' && path[0] <= 'Z') || (path[0] >= 'a' && path[0] <= 'z')) ||
        path[1] != ':' || (path[2] != '\\' && path[2] != '/') || !path[3])
        return 0x800401f8; // CO_E_DLLNOTFOUND
    if (!manifest) err = class_string(key, L"ThreadingModel", model, 32);
    if (err && err != 2 && err != 3) return activation_error(err);
    if (err || !model[0]) {
        int type, qualifier;
        if (CoGetApartmentType(&type, &qualifier) || type != 3) return inproc_elsewhere(id, iid, out, MODEL_MAIN);
    } else if (model_is(model, "apartment")) {
        if (!apt) return inproc_elsewhere(id, iid, out, MODEL_APARTMENT);
    } else if (model_is(model, "free")) {
        if (apt) return inproc_elsewhere(id, iid, out, MODEL_FREE);
    } else if (!model_is(model, "both")) return NOT_IMPL;

    uintptr_t module = LoadLibraryW(path);
    if (!module) return 0x800401f8;
    typedef u32 (API *Factory)(const Guid *, const Guid *, void **);
    Factory factory = (Factory)GetProcAddress(module, "DllGetClassObject");
    if (!factory) { FreeLibrary(module); return 0x800401f9; }
    void *result = NULL;
    u32 hr = factory(id, iid, &result);
    if (hr || !result) { FreeLibrary(module); return hr ? hr : 0x80004002u; }
    enter();
    unsigned i = 0;
    while (i < 128 && pinned[i] && pinned[i] != module) ++i;
    int retain = i < 128 && !pinned[i];
    if (retain) pinned[i] = module;
    leave();
    if (i == 128) ((Object *)result)->vt->release(result);
    if (!retain) FreeLibrary(module);
    if (i == 128) return 0x8007000eu;
    *out = result;
    return 0;
}
#include "custom_marshal.h"
#include "remote.h"
#include "apartment_host.h"
uint32_t API SHStrDupW(const uint16_t *, uint16_t **);

// Look up the class's versioned ProgID, without activating a server,
// scanning the registry or inventing a version-independent registration.
uint32_t WIN(ProgIDFromCLSID, 8) ProgIDFromCLSID(const Guid *id, uint16_t **out) {
    if (!out)
        return INVALID_ARG;
    *out = NULL;
    if (!id)
        return INVALID_ARG;
    static const uint16_t prefix[] = L"Software\\Classes\\CLSID\\";
    static const uint16_t suffix[] = L"\\ProgID";
    enum { PREFIX = sizeof(prefix) / 2 - 1, HKCR_SKIP = sizeof(L"Software\\Classes\\") / 2 - 1,
           READ_REGDB = 0x80040150u };
    uint16_t path[PREFIX + 38 + sizeof(suffix) / 2];
    for (unsigned i = 0; i < PREFIX; ++i)
        path[i] = prefix[i];
    if (StringFromGUID2(id->bytes, path + PREFIX, 39) != 39)
        return INVALID_ARG;
    for (unsigned i = 0; i < sizeof(suffix) / 2; ++i)
        path[PREFIX + 38 + i] = suffix[i];

    for (unsigned i = 0; i < sizeof class_roots / sizeof class_roots[0]; ++i) {
        uint16_t text[PROGID_LIMIT + 1];
        unsigned bytes = sizeof text;
        const uint16_t *subkey = path + (class_roots[i] == 0x80000000u ? HKCR_SKIP : 0);
        long err = RegGetValueW(class_roots[i], subkey, NULL, 2, NULL, text, &bytes);
        if (err == 2 || err == 3)
            continue;
        if (err || (bytes & 1) || !bytes || bytes > sizeof text)
            return READ_REGDB;
        unsigned n = bytes / 2;
        if (!text[n - 1])
            --n;
        if (!n || n > PROGID_LIMIT || text[n - 1] == '.')
            return READ_REGDB;
        for (unsigned j = 0; j < n; ++j)
            if (!progid_char(text[j], j))
                return READ_REGDB;
        text[n] = 0;
        return SHStrDupW(text, out);
    }
    for (unsigned i = 0; i < sizeof builtin_progids / sizeof builtin_progids[0]; ++i)
        if (equal_id(id, builtin_progids[i].id))
            return SHStrDupW(builtin_progids[i].name, out);
    return CLASS_NOT_REG;
}

uint32_t WIN(CLSIDFromProgID, 8) CLSIDFromProgID(const uint16_t *name, Guid *out) {
    if (!out)
        return INVALID_ARG;
    null_class(out);
    if (!name)
        return INVALID_ARG;
    static const uint16_t prefix[] = L"Software\\Classes\\";
    static const uint16_t suffix[] = L"\\CLSID";
    enum { PREFIX = sizeof(prefix) / 2 - 1 };
    uint16_t path[PREFIX + PROGID_LIMIT + sizeof(suffix) / 2];
    for (unsigned i = 0; i < PREFIX; ++i)
        path[i] = prefix[i];
    unsigned n = 0;
    while (*name) {
        uint16_t c = *name++;
        if (n == PROGID_LIMIT || !progid_char(c, n))
            return BAD_CLASS;
        path[PREFIX + n++] = c;
    }
    if (!n || path[PREFIX + n - 1] == '.')
        return BAD_CLASS;
    for (unsigned i = 0; i < sizeof(suffix) / 2; ++i)
        path[PREFIX + n + i] = suffix[i];

    // HKCU takes precedence over machine defaults. WXE can also hold
    // registrations written directly to its classes root.
    for (unsigned i = 0; i < sizeof(class_roots) / sizeof(class_roots[0]); ++i) {
        uint16_t text[39];
        unsigned bytes = sizeof(text);
        const uint16_t *subkey = path + (class_roots[i] == 0x80000000u ? PREFIX : 0);
        long err = RegGetValueW(class_roots[i], subkey, NULL, 2, NULL, text, &bytes); // REG_SZ only
        if (err == 2 || err == 3)
            continue;
        if (err == 234 || err == 1630)
            return BAD_CLASS;
        if (err)
            return 0x80070000u | ((uint32_t)err & 0xffff);
        if (bytes != 76 && (bytes != 78 || text[38]))
            return BAD_CLASS;
        text[38] = 0;
        return parse_class(text, out);
    }
    for (unsigned j = 0; j < sizeof builtin_progids / sizeof builtin_progids[0]; ++j) {
        const uint16_t *key = builtin_progids[j].name;
        unsigned i = 0;
        for (; i < n && key[i]; ++i) {
            uint16_t c = path[PREFIX + i], d = key[i];
            if ((c >= 'A' && c <= 'Z' ? c + 32 : c) != (d >= 'A' && d <= 'Z' ? d + 32 : d))
                break;
        }
        if (i == n && !key[i]) {
            *out = *builtin_progids[j].id;
            return 0;
        }
    }
    // There is no OLE 1 registration service in WXE.
    return CLASS_NOT_REG;
}

uint32_t WIN(IIDFromString, 8) IIDFromString(const uint16_t *text, Guid *out) {
    if (!out)
        return INVALID_ARG;
    if (!text) {
        null_class(out);
        return 0;
    }
    // Interface identifiers never fall back to a ProgID registry lookup.
    return parse_class(text, out) ? 0x800401f4u : 0; // CO_E_IIDSTRING
}

uint32_t WIN(CLSIDFromString, 8) CLSIDFromString(const uint16_t *text, Guid *out) {
    if (!out)
        return INVALID_ARG;
    if (text && *text != '{')
        return CLSIDFromProgID(text, out);
    null_class(out);
    return text ? parse_class(text, out) : 0;
}

#include "moniker.h"
#include "running_table.h"
#include "bind_context.h"
#include "shell_items.h"
#include "storage_probe.h"
#include "shell_properties.h"
#include "window_store.h"
#ifndef _M_IX86
#include "open_dialog.h"
#endif
