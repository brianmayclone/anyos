// SPDX-License-Identifier: MIT
// Window-scoped IPropertyStore. One reference lives on the HWND binding.
// External references keep their own values if the HWND is destroyed or reused.
typedef struct WindowEntry {
    struct WindowEntry *next;
    FileProperty key;
    FileVariant value;
} WindowEntry;

typedef struct WindowStore {
    FileStore iface;
    WindowEntry *head;
    unsigned char busy;
} WindowStore;

WindowStore **wxe_window_store_lock(uintptr_t hwnd);
void wxe_window_store_unlock(void);

static void window_store_enter(WindowStore *s) {
    while (__atomic_test_and_set(&s->busy, __ATOMIC_ACQUIRE)) __builtin_ia32_pause();
}
static void window_store_leave(WindowStore *s) {
    __atomic_clear(&s->busy, __ATOMIC_RELEASE);
}

unsigned API wxe_release_window_store(WindowStore *s) {
    unsigned refs = __atomic_sub_fetch(&s->iface.refs, 1, __ATOMIC_ACQ_REL);
    if (!refs) {
        while (s->head) {
            WindowEntry *e = s->head;
            s->head = e->next;
            PropVariantClear(&e->value);
            CoTaskMemFree(e);
        }
        CoTaskMemFree(s);
    }
    return refs;
}

// Only accept variants that can be copied and destroyed without invoking COM
// callbacks, including during teardown while the window table is locked.
static unsigned window_variant_copy(FileVariant *out, const FileVariant *v) {
    unsigned type = (uint16_t)v->type;
    switch (type) {
    case 0: case 1: case 2: case 3: case 4: case 5: case 6: case 7:
    case 10: case 11: case 14: case 16: case 17: case 18: case 19:
    case 20: case 21: case 22: case 23: case 64:
        *out = *v;
        return 0;
    case 30: case 31: case 72: {
        const unsigned char *src = (const unsigned char *)(uintptr_t)v->value;
        if (!src) return INVALID_ARG;
        unsigned n = sizeof(Guid);
        if (type != 72) {
            unsigned width = type == 31 ? 2 : 1;
            n = 0;
            while (src[n] || (width == 2 && src[n+1])) {
                n += width;
                if (n >= 65536) return INVALID_ARG;
            }
            n += width;
        }
        unsigned char *dst = CoTaskMemAlloc(n);
        if (!dst) return 0x8007000e;
        for (unsigned i = 0; i < n; ++i) dst[i] = src[i];
        *out = (FileVariant){.type = type, .value = (uintptr_t)dst};
        return 0;
    }
    default:
        return NOT_IMPL;
    }
}

static WindowEntry **window_property(WindowStore *s, const FileProperty *key) {
    WindowEntry **p = &s->head;
    while (*p && ((*p)->key.pid != key->pid || !equal_id(&(*p)->key.fmt, &key->fmt)))
        p = &(*p)->next;
    return p;
}

static unsigned API window_store_count(WindowStore *s, unsigned *out) {
    if (!out) return BAD_PTR;
    unsigned n = 0;
    window_store_enter(s);
    for (WindowEntry *e = s->head; e; e = e->next) ++n;
    window_store_leave(s);
    *out = n;
    return 0;
}

static unsigned API window_store_at(WindowStore *s, unsigned i, FileProperty *out) {
    if (!out) return BAD_PTR;
    window_store_enter(s);
    WindowEntry *e = s->head;
    while (e && i--) e = e->next;
    unsigned hr = e ? 0 : INVALID_ARG;
    if (e) *out = e->key;
    window_store_leave(s);
    return hr;
}

static unsigned API window_store_get(WindowStore *s, const FileProperty *key, FileVariant *out) {
    if (!out || !key) return BAD_PTR;
    *out = (FileVariant){0};
    window_store_enter(s);
    WindowEntry *e = *window_property(s, key);
    unsigned hr = e ? window_variant_copy(out, &e->value) : 0;
    window_store_leave(s);
    return hr;
}

static unsigned API window_store_set(WindowStore *s, const FileProperty *key, const FileVariant *v) {
    if (!key || !v) return BAD_PTR;
    WindowEntry *item = NULL;
    if ((uint16_t)v->type) {
        item = CoTaskMemAlloc(sizeof *item);
        if (!item) return 0x8007000e;
        unsigned hr = window_variant_copy(&item->value, v);
        if (hr) {
            CoTaskMemFree(item);
            return hr;
        }
        item->key = *key;
    }
    window_store_enter(s);
    WindowEntry **pos = window_property(s, key);
    WindowEntry *old = *pos;
    WindowEntry *next = old ? old->next : NULL;
    if (item) item->next = next;
    *pos = item ? item : next;
    window_store_leave(s);
    if (old) {
        PropVariantClear(&old->value);
        CoTaskMemFree(old);
    }
    return 0;
}

static unsigned API window_store_commit(WindowStore *s) {
    (void)s;
    return 0; // A window store is in memory and updates are immediate.
}

uint32_t WIN(SHGetPropertyStoreForWindow, 12)
SHGetPropertyStoreForWindow(uintptr_t hwnd, const Guid *iid, void **out) {
    static const void *const methods[] = {store_query, store_add, wxe_release_window_store,
        window_store_count, window_store_at, window_store_get, window_store_set, window_store_commit};
    if (!out) return BAD_PTR;
    *out = NULL;
    if (!iid) return INVALID_ARG;
    WindowStore **slot = wxe_window_store_lock(hwnd);
    if (!slot) return 0x80070578; // ERROR_INVALID_WINDOW_HANDLE
    if (!*slot) {
        *slot = CoTaskMemAlloc(sizeof **slot);
        if (*slot) **slot = (WindowStore){.iface = {.methods = methods, .refs = 1}};
    }
    unsigned hr = *slot ? store_query(&(*slot)->iface, iid, out) : 0x8007000e;
    wxe_window_store_unlock();
    return hr;
}
