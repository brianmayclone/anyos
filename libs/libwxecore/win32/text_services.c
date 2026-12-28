// SPDX-License-Identifier: MIT
// Text Services Framework (msctf.dll): the thread manager and its document
// managers with their focus and their contexts. No text service such as an
// input method is installed in WXE, so there are no function providers.
#include "text_services.h"
extern void *malloc(size_t);
extern void free(void *);
DISPATCH_IMPORT u32 __stdcall GetCurrentThreadId(void);
uintptr_t WIN(GetFocus, 0) GetFocus(void);
int WIN(IsWindow, 4) IsWindow(uintptr_t);

enum { WINDOWS_MAX = 32, POP_ALL = 1, CONTEXTS_MAX = 2, STACK_FULL = 0x80040501u };
static const Guid factory_id = {1, 0, 0, {0xc0, 0, 0, 0, 0, 0, 0, 0x46}},
    manager_id = TF_ID(0xaa80e801), document_id = TF_ID(0xaa80e7f4), documents_id = TF_ID(0xaa80e808),
    manager_ex_id = {0x3e90ade3, 0x7594, 0x4cb0, {0xbb, 0x58, 0x69, 0x62, 0x8f, 0x5f, 0x45, 0x8c}},
    contexts_id = {0x8f1a7ea6, 0x1654, 0x4502, {0xa8, 0x6e, 0xb2, 0x90, 0x23, 0x44, 0xd5, 0x07}},
    providers_id = {0xe4b24db0, 0x0990, 0x11d3, {0x8d, 0xf0, 0x00, 0x10, 0x5a, 0x27, 0x99, 0xb5}},
    class_id = {0x529a9e6b, 0x6587, 0x4f23, {0xab, 0x9e, 0x9c, 0x7d, 0x68, 0x3e, 0x3c, 0x50}},
    profiles_class = {0x33c53a50, 0xf456, 0x4884, {0xb0, 0x49, 0x85, 0xfd, 0x64, 0x3e, 0xcf, 0xed}};

typedef struct Manager Manager;
struct Document {
    const void *const *v;
    u32 refs;
    Manager *owner; // cleared when the manager ends first
    Document *next;
    Context *stack[CONTEXTS_MAX]; // the last one is on top
    u32 pushed;
    Compartments compartments;
};
struct Manager {
    const void *const *v;
    u32 refs, tid, client, active, flags;
    Manager *next;
    Document *documents, *focus;
    uintptr_t window; // whose association was applied last
    struct { uintptr_t window; Document *document; } associated[WINDOWS_MAX];
    Compartments compartments;
};
static Manager *managers;
static u32 clients;
static volatile int guard;
static void lock(void) {
    while (__atomic_exchange_n(&guard, 1, __ATOMIC_ACQUIRE)) Sleep(0);
}
static void unlock(void) { __atomic_store_n(&guard, 0, __ATOMIC_RELEASE); }

static u32 __stdcall add_ref(Document *o) { return __atomic_add_fetch(&o->refs, 1, __ATOMIC_RELAXED); }

// Enumerations. Those of function providers and profiles are always empty.
typedef struct {
    const void *const *v;
    u32 refs, count, at;
    const Guid *iid;
    void *item[];
} List;
static const void *const list_table[];
u32 text_list(const Guid *iid, void *const *items, u32 count, u32 at, void **out) {
    List *l = malloc(sizeof *l + count * sizeof *items);
    if (!l) return TEXT_NO_MEMORY;
    *l = (List){list_table, 1, count, at, iid};
    for (u32 i = 0; i < count; ++i) text_hold(l->item[i] = items[i]);
    *out = l;
    return 0;
}
static u32 __stdcall list_query(List *l, const Guid *iid, void **out) {
    if (!out || !iid) return TEXT_INVALID;
    *out = NULL;
    if (!text_same(iid, &text_unknown_id) && !text_same(iid, l->iid)) return TEXT_NO_INTERFACE;
    __atomic_add_fetch(&l->refs, 1, __ATOMIC_RELAXED);
    *out = l;
    return 0;
}
static u32 __stdcall list_release(List *l) {
    u32 n = __atomic_sub_fetch(&l->refs, 1, __ATOMIC_ACQ_REL);
    if (n) return n;
    for (u32 i = 0; i < l->count; ++i) text_drop(l->item[i]);
    free(l);
    return 0;
}
static u32 __stdcall list_clone(List *l, void **out) {
    return out ? text_list(l->iid, l->item, l->count, l->at, out) : TEXT_INVALID;
}
static u32 __stdcall list_next(List *l, u32 count, void **out, u32 *got) {
    u32 n = 0;
    if (!out && count) return TEXT_INVALID;
    while (n < count && l->at < l->count) text_hold(out[n++] = l->item[l->at++]);
    if (got) *got = n;
    return n == count ? 0 : TEXT_FALSE;
}
static u32 __stdcall list_reset(List *l) { l->at = 0; return 0; }
static u32 __stdcall list_skip(List *l, u32 count) {
    u32 left = l->count - l->at;
    l->at += count < left ? count : left;
    return count <= left ? 0 : TEXT_FALSE;
}
static const void *const list_table[] = {list_query, add_ref, list_release, list_clone, list_next, list_reset, list_skip};

static u32 __stdcall document_query(Document *d, const Guid *iid, void **out) {
    if (!out || !iid) return TEXT_INVALID;
    *out = NULL;
    if (text_same(iid, &text_unknown_id) || text_same(iid, &document_id)) *out = d;
    else if (text_same(iid, &text_compartments_id)) *out = &d->compartments;
    else return TEXT_NO_INTERFACE;
    add_ref(d);
    return 0;
}
static u32 document_release(Document *d) {
    lock();
    u32 n = __atomic_sub_fetch(&d->refs, 1, __ATOMIC_ACQ_REL);
    if (!n && d->owner) {
        Manager *m = d->owner;
        for (Document **p = &m->documents; *p; p = &(*p)->next)
            if (*p == d) { *p = d->next; break; }
        // Neither the focus nor an association keeps a document alive.
        if (m->focus == d) m->focus = NULL;
        for (unsigned i = 0; i < WINDOWS_MAX; ++i)
            if (m->associated[i].document == d) m->associated[i].window = 0, m->associated[i].document = NULL;
    }
    unlock();
    if (n) return n;
    while (d->pushed) text_context_pushed(d->stack[--d->pushed], 0);
    text_compartments_end(&d->compartments);
    free(d);
    return 0;
}
static u32 __stdcall document_drop(Document *d) { return document_release(d); }
static u32 __stdcall create_context(Document *d, u32 client, u32 flags, void *store, Context **out, u32 *cookie) {
    (void)flags;
    if (!out || !cookie) return TEXT_INVALID;
    *out = NULL;
    *cookie = UINT32_MAX;
    return text_context_make(d, client, store, out, cookie);
}
// A context belongs to the document that made it and is pushed once.
static u32 __stdcall push(Document *d, void *object) {
    Context *c = text_context(object);
    if (!c || text_context_document(c) != d) return TEXT_INVALID;
    for (u32 i = 0; i < d->pushed; ++i)
        if (d->stack[i] == c) return TEXT_INVALID;
    if (d->pushed == CONTEXTS_MAX) return STACK_FULL;
    d->stack[d->pushed++] = c;
    text_context_pushed(c, 1);
    return 0;
}
// The lowest context leaves only together with all others.
static u32 __stdcall pop(Document *d, u32 flags) {
    if (flags & ~(u32)POP_ALL) return TEXT_INVALID;
    if (d->pushed < (flags ? 1u : 2u)) return TEXT_FAILED;
    add_ref(d);
    do text_context_pushed(d->stack[--d->pushed], 0); while (flags && d->pushed);
    document_release(d);
    return 0;
}
static u32 get_context(Document *d, u32 at, Context **out) {
    if (!out) return TEXT_INVALID;
    if ((*out = at < d->pushed ? d->stack[at] : NULL) != NULL) text_hold(*out);
    return 0;
}
static u32 __stdcall top_context(Document *d, Context **out) { return get_context(d, d->pushed - 1, out); }
static u32 __stdcall base_context(Document *d, Context **out) { return get_context(d, 0, out); }
static u32 __stdcall contexts(Document *d, void **out) {
    void *item[CONTEXTS_MAX];
    for (u32 i = 0; i < d->pushed; ++i) item[i] = d->stack[d->pushed - 1 - i];
    return out ? text_list(&contexts_id, item, d->pushed, 0, out) : TEXT_INVALID;
}
static const void *const document_table[] = {document_query, add_ref, document_drop, create_context, push, pop,
                                             top_context, base_context, contexts};

static u32 __stdcall manager_query(Manager *m, const Guid *iid, void **out) {
    if (!out || !iid) return TEXT_INVALID;
    *out = NULL;
    if (text_same(iid, &text_unknown_id) || text_same(iid, &manager_id) || text_same(iid, &manager_ex_id)) *out = m;
    else if (text_same(iid, &text_compartments_id)) *out = &m->compartments;
    else return TEXT_NO_INTERFACE;
    add_ref((Document *)m);
    return 0;
}
_Static_assert(offsetof(Manager, refs) == offsetof(Document, refs), "shared add_ref");
static u32 __stdcall manager_release(Manager *m) {
    lock();
    u32 n = __atomic_sub_fetch(&m->refs, 1, __ATOMIC_ACQ_REL);
    if (!n) {
        for (Manager **p = &managers; *p; p = &(*p)->next)
            if (*p == m) { *p = m->next; break; }
        for (Document *d = m->documents; d; d = d->next) d->owner = NULL;
    }
    unlock();
    if (n) return n;
    text_compartments_end(&m->compartments);
    free(m);
    return 0;
}
static u32 __stdcall activate_ex(Manager *m, u32 *client, u32 flags) {
    if (!client) return TEXT_INVALID;
    lock();
    if (!m->active++) m->client = ++clients, m->flags = flags;
    *client = m->client;
    unlock();
    return 0;
}
static u32 __stdcall activate(Manager *m, u32 *client) { return activate_ex(m, client, 0); }
static u32 __stdcall deactivate(Manager *m) {
    lock();
    int was = m->active != 0;
    if (was) m->active--;
    unlock();
    return was ? 0 : TEXT_UNEXPECTED;
}
static u32 __stdcall active_flags(Manager *m, u32 *out) {
    if (!out) return TEXT_INVALID;
    *out = m->active ? m->flags : 0;
    return 0;
}
static u32 __stdcall create_document(Manager *m, Document **out) {
    if (!out) return TEXT_INVALID;
    Document *d = *out = malloc(sizeof *d);
    if (!d) return TEXT_NO_MEMORY;
    lock();
    *d = (Document){.v = document_table, .refs = 1, .owner = m, .next = m->documents};
    text_compartments_begin(&d->compartments, d);
    m->documents = d;
    unlock();
    return 0;
}
static u32 __stdcall documents(Manager *m, void **out) {
    void *item[64];
    u32 count = 0;
    if (!out) return TEXT_INVALID;
    lock();
    for (Document *d = m->documents; d && count < 64; d = d->next)
        if (__atomic_load_n(&d->refs, __ATOMIC_RELAXED)) add_ref(d), item[count++] = d;
    unlock();
    u32 hr = text_list(&documents_id, item, count, 0, out);
    while (count) document_release(item[--count]);
    return hr;
}
// The document of an associated window has the focus as soon as the window
// has it. A document set by the program stays until the window changes.
static void follow_window(Manager *m) {
    uintptr_t window = m->tid == GetCurrentThreadId() ? GetFocus() : 0;
    if (!window || window == m->window) return;
    m->window = window;
    for (unsigned i = 0; i < WINDOWS_MAX; ++i)
        if (m->associated[i].window == window) m->focus = m->associated[i].document;
}
static u32 __stdcall get_focus(Manager *m, Document **out) {
    if (!out) return TEXT_INVALID;
    lock();
    follow_window(m);
    if ((*out = m->focus) != NULL) add_ref(m->focus);
    unlock();
    return *out ? 0 : TEXT_FALSE;
}
// Programs also pass NULL to take the focus away from every document.
static u32 __stdcall set_focus(Manager *m, Document *d) {
    if (d && (d->v != document_table || d->owner != m)) return TEXT_INVALID;
    lock();
    follow_window(m);
    m->focus = d;
    unlock();
    return 0;
}
static u32 __stdcall associate(Manager *m, uintptr_t window, Document *d, Document **previous) {
    if (!previous) return TEXT_INVALID;
    *previous = NULL;
    if (!IsWindow(window) || (d && (d->v != document_table || d->owner != m))) return TEXT_INVALID;
    int slot = -1, found = 0;
    lock();
    for (int i = 0; i < WINDOWS_MAX && !found; ++i) {
        uintptr_t h = m->associated[i].window;
        if (h == window) slot = i, found = 1;
        else if (slot < 0 && (!h || !IsWindow(h))) slot = i;
    }
    if (slot >= 0) {
        if (found && (*previous = m->associated[slot].document) != NULL) add_ref(*previous);
        m->associated[slot].window = window;
        m->associated[slot].document = d;
        if (m->window == window) m->window = 0; // look again
    }
    unlock();
    return slot < 0 ? TEXT_NO_MEMORY : 0;
}
static u32 __stdcall thread_focus(Manager *m, int *out) {
    if (!out) return TEXT_INVALID;
    *out = m->tid == GetCurrentThreadId() && GetFocus() != 0;
    return 0;
}
static u32 __stdcall provider(Manager *m, const Guid *id, void **out) {
    (void)m;
    if (!out || !id) return TEXT_INVALID;
    *out = NULL;
    return TEXT_FAILED;
}
static u32 __stdcall providers(Manager *m, void **out) {
    (void)m;
    return out ? text_list(&providers_id, NULL, 0, 0, out) : TEXT_INVALID;
}
// The values that all threads of the program share.
static u32 __stdcall global_compartments(Manager *m, void **out) {
    static Compartments global;
    (void)m;
    if (!out) return TEXT_INVALID;
    lock();
    if (!global.v) text_compartments_begin(&global, NULL);
    unlock();
    *out = &global;
    return 0;
}
static const void *const manager_table[] = {manager_query, add_ref, manager_release, activate, deactivate, create_document,
    documents, get_focus, set_focus, associate, thread_focus, provider, providers, global_compartments, activate_ex, active_flags};

// Each thread has one manager for as long as anybody holds it.
static u32 thread_manager(int create, Manager **out) {
    if (!out) return TEXT_INVALID;
    u32 tid = GetCurrentThreadId();
    Manager *fresh = create ? malloc(sizeof *fresh) : NULL, *m;
    lock();
    for (m = managers; m && m->tid != tid; m = m->next) {}
    if (m) add_ref((Document *)m);
    else if (fresh) {
        *fresh = (Manager){.v = manager_table, .refs = 1, .tid = tid, .next = managers};
        text_compartments_begin(&fresh->compartments, fresh);
        m = managers = fresh;
        fresh = NULL;
    }
    unlock();
    free(fresh);
    *out = m;
    return m ? 0 : create ? TEXT_NO_MEMORY : TEXT_FALSE;
}
u32 WIN(TF_CreateThreadMgr, 4) TF_CreateThreadMgr(Manager **out) { return thread_manager(1, out); }
u32 WIN(TF_GetThreadMgr, 4) TF_GetThreadMgr(Manager **out) { return thread_manager(0, out); }

// CLSID_TF_ThreadMgr and CLSID_TF_InputProcessorProfiles for CoCreateInstance
// and CoGetClassObject.
typedef struct { const void *const *v; int profiles; } Factory;
static u32 __stdcall factory_query(Factory *f, const Guid *iid, void **out) {
    if (!out || !iid) return TEXT_INVALID;
    *out = text_same(iid, &text_unknown_id) || text_same(iid, &factory_id) ? f : NULL;
    return *out ? 0 : TEXT_NO_INTERFACE;
}
static u32 __stdcall factory_ref(Factory *f) { (void)f; return 2; }
static u32 __stdcall factory_create(Factory *f, void *outer, const Guid *iid, void **out) {
    if (!out || !iid) return TEXT_INVALID;
    *out = NULL;
    if (outer) return TEXT_NO_AGGREGATION;
    if (f->profiles) return text_profiles(iid, out);
    Manager *m;
    u32 hr = thread_manager(1, &m);
    if (hr) return hr;
    hr = manager_query(m, iid, out);
    manager_release(m);
    return hr;
}
static u32 __stdcall factory_lock(Factory *f, int on) { (void)f; (void)on; return 0; }
static const void *const factory_table[] = {factory_query, factory_ref, factory_ref, factory_create, factory_lock};
static const Factory factories[2] = {{factory_table, 0}, {factory_table, 1}};
int wxe_text_services_class(const void *id) { return text_same(id, &class_id) || text_same(id, &profiles_class); }
u32 wxe_text_services_factory(const void *id, const void *iid, void **out) {
    return factory_query((Factory *)&factories[text_same(id, &profiles_class)], iid, out);
}
