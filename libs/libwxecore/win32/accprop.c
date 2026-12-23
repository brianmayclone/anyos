// SPDX-License-Identifier: MIT
// Process-local MSAA annotations live on the native WXE window owner.
// The early-bound IAccessible view reads the same annotations. No window
// handle or annotation is exposed to another Windows process.
#include "accprop.h"
#include "automation.h"

extern void *malloc(size_t);
extern void free(void *);
void *__stdcall CoTaskMemAlloc(size_t);
u32 __stdcall GetCurrentProcessId(void);
#ifdef _M_X64
#define WIN(name, bytes) __declspec(dllexport)
#define COM_CALL
#else
#define COM_CALL __stdcall
#endif

// WXE exposes process-local MSAA properties but does not yet support UIA
// event subscriptions. An MSAA property reader is not a UIA listener.
int WIN(UiaClientsAreListening, 0) UiaClientsAreListening(void) {
    return 0;
}

// Two values with an identity and nothing else: a provider returns them for
// "differs within the range" and "not supported". They live forever.
typedef struct { const void *const *methods; } UiaReserved;
static u32 COM_CALL reserved_query(UiaReserved *o, const u32 *iid, void **out) {
    if (!out) return 0x80004003u;
    *out = NULL;
    if (!iid) return 0x80070057u;
    if (iid[0] || iid[1] || iid[2] != 0xc0 || iid[3] != 0x46000000) return 0x80004002u;
    *out = o;
    return 0;
}
static u32 COM_CALL reserved_count(UiaReserved *o) { (void)o; return 1; }
static const void *const reserved_methods[] = {reserved_query, reserved_count, reserved_count};
static UiaReserved uia_mixed = {reserved_methods}, uia_unsupported = {reserved_methods};
u32 WIN(UiaGetReservedMixedAttributeValue, 4) UiaGetReservedMixedAttributeValue(void **out) {
    if (!out) return 0x80070057u;
    *out = &uia_mixed;
    return 0;
}
u32 WIN(UiaGetReservedNotSupportedValue, 4) UiaGetReservedNotSupportedValue(void **out) {
    if (!out) return 0x80070057u;
    *out = &uia_unsupported;
    return 0;
}

enum {
    POINTER = 0x80004003u, INVALID = 0x80070057u, UNSUPPORTED = 0x80004001u,
    NO_INTERFACE = 0x80004002u, OOM = 0x8007000eu, NO_AGGREGATION = 0x80040110u,
    MAX_ANNOTATIONS = 1024, MAX_TEXT = 4096
};
typedef struct {
    u32 a;
    u16 b, c;
    u8 d[8];
} Guid;
enum { NAME, VALUE, DESCRIPTION, ROLE, STATE, HELP, SHORTCUT, ACTION, PROPERTIES };
static const Guid properties[PROPERTIES] = {
    {0x608d3df8, 0x8128, 0x4aa7, {0xa4,0x28,0xf5,0x5e,0x49,0x26,0x72,0x91}},
    {0x123fe443, 0x211a, 0x4615, {0x95,0x27,0xc4,0x5a,0x7e,0x93,0x71,0x7a}},
    {0x4d48dfe4, 0xbd3f, 0x491f, {0xa6,0x48,0x49,0x2d,0x6f,0x20,0xc5,0x88}},
    {0xcb905ff2, 0x7bd1, 0x4c05, {0xb3,0xc8,0xe6,0xc2,0x41,0x36,0x4d,0x70}},
    {0xa8d4d5b0, 0x0a21, 0x42d0, {0xa5,0xc0,0x51,0x4e,0x98,0x4f,0x45,0x7b}},
    {0xc831e11f, 0x44db, 0x4a99, {0x97,0x68,0xcb,0x8f,0x97,0x8b,0x72,0x31}},
    {0x7d9bceee, 0x7d1e, 0x4979, {0x93,0x82,0x51,0x80,0xf4,0x17,0x2c,0x34}},
    {0x180c072b, 0xc27f, 0x43c7, {0x99,0x22,0xf6,0x35,0x62,0xa4,0x63,0x2b}}
};

static int same(const u8 *p, const Guid *g) {
    for (unsigned i = 0; i < sizeof *g; ++i)
        if (p[i] != ((const u8 *)g)[i])
            return 0;
    return 1;
}
static unsigned property(const Guid *g) {
    for (unsigned i = 0; i < PROPERTIES; ++i)
        if (same((const u8 *)g, &properties[i]))
            return i;
    return PROPERTIES;
}

// Identity strings are opaque and include both process and window lifetime.
typedef struct {
    u32 pid, hwnd, generation, object, child;
} Identity;
typedef struct {
    const void *const *vt;
    u32 refs;
    Identity id;
#ifdef _M_X64
    const void *const *window;
#endif
} Object;
#ifdef _M_X64
static const void *const ole_window_vt[5];
#endif
static const void *const factory_vt[5], *const service_vt[18], *const accessible_vt[28];

static u32 __stdcall add_ref(Object *o) { return __atomic_add_fetch(&o->refs, 1, __ATOMIC_RELAXED); }
static u32 __stdcall release(Object *o) {
    u32 n = __atomic_sub_fetch(&o->refs, 1, __ATOMIC_ACQ_REL);
    if (!n)
        free(o);
    return n;
}
static u32 __stdcall query(Object *o, const u8 *iid, void **out) {
    static const Guid unknown = {0, 0, 0, {0xc0, [7] = 0x46}};
    static const Guid factory = {1, 0, 0, {0xc0, [7] = 0x46}};
    static const Guid service = {0x6e26e776, 0x04f0, 0x495d, {0x80,0xe4,0x33,0x30,0x35,0x2e,0x31,0x69}};
    static const Guid accessible = {0x618736e0, 0x3c3d, 0x11cf, {0x81,0x0c,0,0xaa,0,0x38,0x9b,0x71}};
    if (!out)
        return POINTER;
    *out = NULL;
    if (!iid)
        return INVALID;
#ifdef _M_X64
    static const Guid dispatch = {0x00020400, 0, 0, {0xc0, [7] = 0x46}};
    static const Guid window = {0x00000114, 0, 0, {0xc0, [7] = 0x46}};
    if (o->vt == accessible_vt && same(iid, &window)) {
        add_ref(o);
        *out = &o->window; // IOleWindow, see WindowFromAccessibleObject
        return 0;
    }
    if (o->vt == accessible_vt && same(iid, &dispatch))
        iid = (const u8 *)&unknown; // IAccessible derives from IDispatch
#endif
    const Guid *supported = o->vt == service_vt ? &service : o->vt == factory_vt ? &factory : &accessible;
    if (!same(iid, &unknown) && !same(iid, supported))
        return NO_INTERFACE;
    add_ref(o);
    *out = o;
    return 0;
}
static u32 make(const void *const *vt, Identity id, const u8 *iid, void **out) {
    if (!out)
        return POINTER;
    *out = NULL;
    Object *o = malloc(sizeof *o);
    if (!o)
        return OOM;
    *o = (Object){.vt = vt, .refs = 1, .id = id};
#ifdef _M_X64
    o->window = ole_window_vt;
#endif
    u32 hr = query(o, iid, out);
    release(o);
    return hr;
}
static u32 __stdcall create(Object *factory, void *outer, const u8 *iid, void **out) {
    (void)factory;
    if (!out)
        return POINTER;
    *out = NULL;
    return outer ? NO_AGGREGATION : make(service_vt, (Identity){0}, iid, out);
}
u32 wxe_acc_factory(const u8 *iid, void **out) {
    return make(factory_vt, (Identity){0}, iid, out);
}

static u32 identify(Identity *id, uintptr_t hwnd, u32 obj, u32 child) {
    // OBJID_WINDOW and OBJID_CLIENT, including simple positive child IDs.
    if (!hwnd || (uintptr_t)(u32)hwnd != hwnd || (obj != 0 && obj != (u32)-4) || child > INT32_MAX)
        return INVALID;
    *id = (Identity){GetCurrentProcessId(), (u32)hwnd, 0, obj, child};
    if (!wxe_acc_lock(id->hwnd, &id->generation))
        return INVALID;
    wxe_acc_unlock();
    return 0;
}
static u32 __stdcall compose(Object *o, uintptr_t hwnd, u32 obj, u32 child, void **out, u32 *length) {
    (void)o;
    if (!out || !length)
        return POINTER;
    *out = NULL;
    *length = 0;
    Identity id;
    if (identify(&id, hwnd, obj, child))
        return INVALID;
    Identity *copy = CoTaskMemAlloc(sizeof id);
    if (!copy)
        return OOM;
    *copy = id;
    *out = copy;
    *length = sizeof id;
    return 0;
}
static u32 decode(Identity *id, const void *bytes, u32 length) {
    if (!bytes || length != sizeof *id)
        return INVALID;
    Identity src;
    __builtin_memcpy(&src, bytes, sizeof src);
    if (identify(id, src.hwnd, src.object, src.child) || id->pid != src.pid || id->generation != src.generation)
        return INVALID;
    return 0;
}
static u32 __stdcall decompose(Object *o, const void *bytes, u32 length, uintptr_t *h, u32 *obj, u32 *child) {
    (void)o;
    Identity id;
    if (!h || !obj || !child || decode(&id, bytes, length))
        return INVALID;
    *h = id.hwnd;
    *obj = id.object;
    *child = id.child;
    return 0;
}

struct Annotation {
    Annotation *next;
    u32 object, child, property;
    Variant value;
};
static u32 allocated;
void wxe_acc_destroy(Annotation *p) {
    while (p) {
        Annotation *next = p->next;
        // Only BSTR and I4 are stored. No user callbacks under the lock.
        if (p->value.type == VT_BSTR)
            SysFreeString(p->value.string);
        free(p);
        --allocated;
        p = next;
    }
}
static Annotation **lookup(Annotation **slot, Identity id, u32 key) {
    while (*slot && ((*slot)->object != id.object || (*slot)->child != id.child || (*slot)->property != key))
        slot = &(*slot)->next;
    return slot;
}
static u32 write_value(Identity id, Guid prop, Variant val, u32 length) {
    u32 key = property(&prop);
    if (key == PROPERTIES || (key == ROLE || key == STATE ? val.type != VT_I4 : val.type != VT_BSTR))
        return INVALID;
    if (val.type == VT_BSTR) {
        if (!val.string || length > MAX_TEXT)
            return INVALID;
        val.string = SysAllocStringLen(val.string, length);
        if (!val.string)
            return OOM;
    }
    Annotation **head = wxe_acc_lock(id.hwnd, &id.generation);
    if (!head) {
        VariantClear(&val);
        return INVALID;
    }
    Annotation **slot = lookup(head, id, key);
    if (!*slot && allocated < MAX_ANNOTATIONS) {
        *slot = malloc(sizeof **slot);
        if (*slot) {
            **slot = (Annotation){.object = id.object, .child = id.child, .property = key};
            ++allocated;
        }
    }
    if (!*slot) {
        wxe_acc_unlock();
        VariantClear(&val);
        return OOM;
    }
    Variant old = (*slot)->value;
    (*slot)->value = val;
    wxe_acc_unlock();
    VariantClear(&old);
    return 0;
}
static u32 store(Identity id, Guid prop, Variant v) {
    u32 bytes = v.type == VT_BSTR ? SysStringByteLen(v.string) : 0;
    return bytes & 1 ? INVALID : write_value(id, prop, v, bytes / 2);
}
static u32 __stdcall set_value(Object *o, const void *bytes, u32 len, Guid prop, Variant v) {
    (void)o;
    Identity id;
    return decode(&id, bytes, len) ? INVALID : store(id, prop, v);
}
static u32 __stdcall set_hwnd(Object *o, uintptr_t h, u32 obj, u32 child, Guid prop, Variant v) {
    (void)o;
    Identity id;
    return identify(&id, h, obj, child) ? INVALID : store(id, prop, v);
}
static u32 __stdcall set_text(Object *o, uintptr_t h, u32 obj, u32 child, Guid prop, u16 *s) {
    (void)o;
    Identity id;
    if (!s || identify(&id, h, obj, child))
        return INVALID;
    u32 n = 0;
    while (n <= MAX_TEXT && s[n])
        ++n;
    return write_value(id, prop, (Variant){.type = VT_BSTR, .string = s}, n);
}
static u32 clear(Identity id, const Guid *props, int n) {
    if (!props || n <= 0 || n > PROPERTIES)
        return INVALID;
    unsigned mask = 0;
    for (int i = 0; i < n; ++i) {
        unsigned key = property(&props[i]);
        if (key == PROPERTIES)
            return INVALID;
        mask |= 1u << key;
    }
    Annotation **head = wxe_acc_lock(id.hwnd, &id.generation);
    if (!head)
        return INVALID;
    while (*head) {
        Annotation *a = *head;
        if (a->object == id.object && a->child == id.child && (mask & (1u << a->property))) {
            *head = a->next;
            a->next = NULL;
            wxe_acc_destroy(a);
        } else {
            head = &a->next;
        }
    }
    wxe_acc_unlock();
    return 0;
}
static u32 __stdcall clear_value(Object *o, const void *bytes, u32 len, const Guid *props, int n) {
    (void)o;
    Identity id;
    return decode(&id, bytes, len) ? INVALID : clear(id, props, n);
}
static u32 __stdcall clear_hwnd(Object *o, uintptr_t h, u32 obj, u32 child, const Guid *props, int n) {
    (void)o;
    Identity id;
    return identify(&id, h, obj, child) ? INVALID : clear(id, props, n);
}

u32 WIN(AccessibleObjectFromWindow, 16)
AccessibleObjectFromWindow(uintptr_t hwnd, u32 obj, const u8 *iid, void **out) {
    if (!out)
        return POINTER;
    *out = NULL;
    Identity id;
    return identify(&id, hwnd, obj, 0) ? INVALID : make(accessible_vt, id, iid, out);
}
static u32 read_value(Object *o, Variant child, u32 key, Variant *out) {
    if (!out)
        return POINTER;
    *out = (Variant){0};
    if (child.type != VT_I4 || child.number < 0)
        return INVALID;
    Identity id = o->id;
    id.child = child.number;
    Annotation **head = wxe_acc_lock(id.hwnd, &id.generation);
    if (!head)
        return INVALID;
    Annotation *a = *lookup(head, id, key);
    if (a) {
        *out = a->value;
        if (out->type == VT_BSTR)
            out->string = SysAllocStringLen(a->value.string, SysStringLen(a->value.string));
    }
    wxe_acc_unlock();
    if (out->type == VT_BSTR && !out->string) {
        *out = (Variant){0};
        return OOM;
    }
    return out->type == VT_EMPTY ? 1 : 0;
}
#define TEXT_GETTER(name, key)                                          \
    static u32 __stdcall name(Object *o, Variant child, u16 **out) {     \
        if (!out)                                                       \
            return POINTER;                                             \
        Variant v;                                                      \
        u32 hr = read_value(o, child, key, &v);                         \
        *out = hr ? NULL : v.string;                                    \
        return hr;                                                      \
    }
TEXT_GETTER(get_name, NAME)
TEXT_GETTER(get_value, VALUE)
TEXT_GETTER(get_description, DESCRIPTION)
TEXT_GETTER(get_help, HELP)
TEXT_GETTER(get_shortcut, SHORTCUT)
TEXT_GETTER(get_action, ACTION)
#ifdef _M_IX86
static u32 __stdcall get_role(Object *o, Variant child, Variant *out) { return read_value(o, child, ROLE, out); }
static u32 __stdcall get_state(Object *o, Variant child, Variant *out) { return read_value(o, child, STATE, out); }
#else
#include "std_accessible64.h"
#endif

// Every unsupported PE32 slot must pop the exact stdcall footprint.
// A by-value VARIANT or MSAAPROPID consumes four DWORDs.
#define NO_IMPL(n)                                                         \
    typedef struct { u32 args[n]; } Words##n;                              \
    static u32 __stdcall no##n(Object *o, Words##n args) {                 \
        (void)o; (void)args;                                               \
        return UNSUPPORTED;                                                \
    }
NO_IMPL(1)
NO_IMPL(3)
NO_IMPL(4)
NO_IMPL(5)
NO_IMPL(6)
NO_IMPL(7)
NO_IMPL(8)
NO_IMPL(10)
static const void *const factory_vt[] = {query, add_ref, release, create, no1};
static const void *const service_vt[] = {
    query, add_ref, release, set_value, no6, clear_value,
    set_hwnd, set_text, no7, clear_hwnd, compose, decompose,
    no10, no7, no6, no4, no4, no4
};
#ifdef _M_X64
static const void *const accessible_vt[] = {
    query, add_ref, release, no1, no3, no5, no8,
    get_parent, get_child_count, get_child, get_window_name, get_value, get_description, get_role, get_state,
    get_help, no6, get_shortcut, get_focus, get_selection, get_action,
    no5, get_location, no6, hit_test, no4, no5, no5
};
#else
static const void *const accessible_vt[] = {
    query, add_ref, release, no1, no3, no5, no8,
    no1, no1, no5, get_name, get_value, get_description, get_role, get_state,
    get_help, no6, get_shortcut, no1, no1, get_action,
    no5, no8, no6, no3, no4, no5, no5
};
#endif
