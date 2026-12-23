// SPDX-License-Identifier: MIT
// The standard IAccessible of a window. Annotations of the program take
// precedence over the values that follow from the window itself.
__declspec(dllimport) int GetWindowTextW(uintptr_t, u16 *, int);
__declspec(dllimport) int GetWindowRect(uintptr_t, int *);
__declspec(dllimport) int GetClientRect(uintptr_t, int *);
__declspec(dllimport) int ClientToScreen(uintptr_t, int *);
__declspec(dllimport) int IsWindowVisible(uintptr_t);
int IsWindow(uintptr_t);
int IsWindowEnabled(uintptr_t);
uintptr_t GetAncestor(uintptr_t, u32);
uintptr_t GetFocus(void);
enum { OBJ_WINDOW = 0, OBJ_CLIENT = 0xfffffffcu };
static const Guid iid_accessible =
    {0x618736e0, 0x3c3d, 0x11cf, {0x81,0x0c,0,0xaa,0,0x38,0x9b,0x71}};

static int is_self(const Variant *child) { return child->type == VT_I4 && !child->number; }

static u32 get_role(Object *o, Variant child, Variant *out) {
    u32 hr = read_value(o, child, ROLE, out);
    if (hr == 1 && is_self(&child)) {
        // ROLE_SYSTEM_WINDOW and ROLE_SYSTEM_CLIENT
        *out = (Variant){.type = VT_I4, .number = o->id.object == OBJ_WINDOW ? 9 : 10};
        hr = 0;
    }
    return hr;
}
static u32 get_state(Object *o, Variant child, Variant *out) {
    enum { UNAVAILABLE = 1, FOCUSED = 4, INVISIBLE = 0x8000, FOCUSABLE = 0x100000 };
    u32 hr = read_value(o, child, STATE, out);
    if (hr == 1 && is_self(&child)) {
        uintptr_t h = o->id.hwnd;
        u32 state = IsWindowEnabled(h) ? FOCUSABLE : UNAVAILABLE;
        if (!IsWindowVisible(h)) state |= INVISIBLE;
        if (GetFocus() == h) state |= FOCUSED;
        *out = (Variant){.type = VT_I4, .number = (int32_t)state};
        hr = 0;
    }
    return hr;
}
static u32 get_window_name(Object *o, Variant child, u16 **out) {
    u32 hr = get_name(o, child, out);
    if (hr != 1 || !is_self(&child)) return hr;
    u16 text[256];
    int n = GetWindowTextW(o->id.hwnd, text, 256);
    if (n <= 0) return 1;
    return (*out = SysAllocStringLen(text, (u32)n)) ? 0 : OOM;
}
// The client area belongs to its window, the window to the parent's client.
static u32 get_parent(Object *o, void **out) {
    if (!out) return POINTER;
    *out = NULL;
    uintptr_t h = o->id.hwnd;
    u32 object = OBJ_WINDOW;
    if (o->id.object == OBJ_WINDOW) {
        h = GetAncestor(h, 1);
        object = OBJ_CLIENT;
    }
    Identity id;
    if (h <= 1 || identify(&id, h, object, 0)) return 1;
    return make(accessible_vt, id, (const u8 *)&iid_accessible, out);
}
static u32 get_child_count(Object *o, int32_t *out) {
    if (!out) return POINTER;
    *out = o->id.object == OBJ_WINDOW; // a window contains its client area
    return 0;
}
static u32 get_child(Object *o, Variant child, void **out) {
    if (!out) return POINTER;
    *out = NULL;
    if (child.type != VT_I4) return INVALID;
    if (o->id.object != OBJ_WINDOW || child.number != 1) return child.number ? INVALID : 1;
    Identity id;
    if (identify(&id, o->id.hwnd, OBJ_CLIENT, 0)) return INVALID;
    return make(accessible_vt, id, (const u8 *)&iid_accessible, out);
}
static u32 get_focus(Object *o, Variant *out) {
    if (!out) return POINTER;
    *out = (Variant){0};
    if (GetFocus() != o->id.hwnd) return 1;
    *out = (Variant){.type = VT_I4};
    return 0;
}
static u32 get_selection(Object *o, Variant *out) {
    (void)o;
    if (!out) return POINTER;
    *out = (Variant){0};
    return 1;
}
static u32 get_location(Object *o, int32_t *x, int32_t *y, int32_t *w, int32_t *h, Variant child) {
    if (!x || !y || !w || !h) return POINTER;
    *x = *y = *w = *h = 0;
    if (!is_self(&child)) return INVALID;
    int r[4], origin[2] = {0, 0};
    if (o->id.object == OBJ_WINDOW) {
        if (!GetWindowRect(o->id.hwnd, r)) return INVALID;
    } else {
        if (!GetClientRect(o->id.hwnd, r) || !ClientToScreen(o->id.hwnd, origin)) return INVALID;
        r[0] = origin[0], r[1] = origin[1];
        r[2] += origin[0], r[3] += origin[1];
    }
    *x = r[0], *y = r[1], *w = r[2] - r[0], *h = r[3] - r[1];
    return 0;
}
static u32 hit_test(Object *o, int32_t px, int32_t py, Variant *out) {
    if (!out) return POINTER;
    *out = (Variant){0};
    int32_t x, y, w, h;
    u32 hr = get_location(o, &x, &y, &w, &h, (Variant){.type = VT_I4});
    if (hr) return hr;
    if (px < x || py < y || px >= x + w || py >= y + h) return 1;
    *out = (Variant){.type = VT_I4};
    return 0;
}

// IOleWindow of the same object
#define OUTER(p) ((Object *)((char *)(p) - offsetof(Object, window)))
static u32 ow_query(void *p, const u8 *iid, void **out) { return query(OUTER(p), iid, out); }
static u32 ow_add_ref(void *p) { return add_ref(OUTER(p)); }
static u32 ow_release(void *p) { return release(OUTER(p)); }
static u32 ow_get(void *p, uintptr_t *out) {
    if (!out) return POINTER;
    *out = OUTER(p)->id.hwnd;
    return IsWindow(*out) ? 0 : 0x80004005u;
}
static u32 ow_help(void *p, int enter_mode) { (void)p; (void)enter_mode; return UNSUPPORTED; }
static const void *const ole_window_vt[] = {ow_query, ow_add_ref, ow_release, ow_get, ow_help};

u32 WIN(CreateStdAccessibleObject, 16)
CreateStdAccessibleObject(uintptr_t hwnd, u32 obj, const u8 *iid, void **out) {
    return AccessibleObjectFromWindow(hwnd, obj, iid, out);
}

typedef struct {
    u32 (*query)(void *, const void *, void **);
    u32 (*add_ref)(void *);
    u32 (*release)(void *);
} UnknownVt;
#define VT(p) (*(const void *const **)(p))

// The nearest object in the parent chain that knows its window.
u32 WIN(WindowFromAccessibleObject, 8) WindowFromAccessibleObject(void *object, uintptr_t *out) {
    static const Guid window = {0x00000114, 0, 0, {0xc0, [7] = 0x46}};
    if (!object || !out) return INVALID;
    *out = 0;
    ((const UnknownVt *)VT(object))->add_ref(object);
    u32 hr = 0x80004005u;
    for (unsigned depth = 0; object && depth < 64; ++depth) {
        void *found = NULL, *parent = NULL;
        if (!((const UnknownVt *)VT(object))->query(object, &window, &found) && found) {
            hr = ((u32 (*)(void *, uintptr_t *))VT(found)[3])(found, out);
            ((const UnknownVt *)VT(found))->release(found);
            break;
        }
        ((u32 (*)(void *, void **))VT(object)[7])(object, &parent);
        void *next = NULL;
        if (parent) {
            if (((const UnknownVt *)VT(parent))->query(parent, &iid_accessible, &next)) next = NULL;
            ((const UnknownVt *)VT(parent))->release(parent);
        }
        ((const UnknownVt *)VT(object))->release(object);
        object = next;
    }
    if (object) ((const UnknownVt *)VT(object))->release(object);
    return hr;
}

// Children as an array: IEnumVARIANT where the container offers it, else
// the simple child identifiers.
u32 WIN(AccessibleChildren, 20)
AccessibleChildren(void *container, int32_t start, int32_t count, Variant *out, int32_t *obtained) {
    static const Guid enum_variant = {0x00020404, 0, 0, {0xc0, [7] = 0x46}};
    if (!container || !out || !obtained || start < 0 || count < 0) return INVALID;
    *obtained = 0;
    for (int32_t i = 0; i < count; ++i) out[i] = (Variant){0};
    void *list = NULL;
    if (!((const UnknownVt *)VT(container))->query(container, &enum_variant, &list) && list) {
        u32 got = 0;
        ((u32 (*)(void *))VT(list)[5])(list); // Reset
        u32 hr = start ? ((u32 (*)(void *, u32))VT(list)[4])(list, (u32)start) : 0;
        if (!hr) hr = ((u32 (*)(void *, u32, Variant *, u32 *))VT(list)[3])(list, (u32)count, out, &got);
        ((const UnknownVt *)VT(list))->release(list);
        *obtained = (int32_t)got;
        return (int32_t)hr < 0 ? hr : (int32_t)got < count;
    }
    int32_t total = 0;
    u32 hr = ((u32 (*)(void *, int32_t *))VT(container)[8])(container, &total);
    if ((int32_t)hr < 0) return hr;
    while (*obtained < count && start + *obtained < total) {
        int32_t id = start + *obtained + 1;
        Variant *v = &out[(*obtained)++];
        void *child = NULL;
        if (!((u32 (*)(void *, Variant, void **))VT(container)[9])(container, (Variant){.type = VT_I4, .number = id}, &child) && child)
            *v = (Variant){.type = VT_DISPATCH, .object = child};
        else
            *v = (Variant){.type = VT_I4, .number = id};
    }
    return *obtained < count;
}

// The reply to WM_GETOBJECT. A reference waits here for one caller in this
// process. Programs in other processes cannot fetch the object.
enum { REPLIES = 64, REPLY_BASE = 0x10000 };
static void *replies[REPLIES];
intptr_t WIN(LresultFromObject, 12) LresultFromObject(const u8 *iid, uintptr_t w, void *object) {
    (void)w;
    if (!iid || !object) return (int32_t)INVALID;
    void *kept = NULL;
    u32 hr = ((const UnknownVt *)VT(object))->query(object, iid, &kept);
    if (hr) return (int32_t)hr;
    for (unsigned i = 0; i < REPLIES; ++i) {
        void *empty = NULL;
        if (__atomic_compare_exchange_n(&replies[i], &empty, kept, 0, __ATOMIC_ACQ_REL, __ATOMIC_RELAXED))
            return REPLY_BASE + (intptr_t)i;
    }
    ((const UnknownVt *)VT(kept))->release(kept);
    return (int32_t)OOM;
}
u32 WIN(ObjectFromLresult, 16) ObjectFromLresult(intptr_t reply, const u8 *iid, uintptr_t w, void **out) {
    (void)w;
    if (!out) return INVALID;
    *out = NULL;
    if (!iid || reply < REPLY_BASE || reply >= REPLY_BASE + REPLIES) return INVALID;
    void *kept = __atomic_exchange_n(&replies[reply - REPLY_BASE], NULL, __ATOMIC_ACQ_REL);
    if (!kept) return INVALID;
    u32 hr = ((const UnknownVt *)VT(kept))->query(kept, iid, out);
    ((const UnknownVt *)VT(kept))->release(kept);
    return hr;
}
