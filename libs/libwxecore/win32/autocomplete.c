// SPDX-License-Identifier: MIT
// The AutoComplete class of the shell: IAutoComplete2 and
// IAutoCompleteDropDown. It keeps the edit field, the source of its words and
// the options, like SHAutoComplete does. No list appears yet, so the drop-down
// is always reported as closed. Typing works as without it.
#include "dispatcher.h"
typedef struct { uint8_t bytes[16]; } Guid;
DISPATCH_IMPORT void *malloc(size_t);
DISPATCH_IMPORT void free(void *);
int __stdcall IsWindow(uintptr_t);

enum { INVALID = (int)0x80070057u, POINTER = (int)0x80004003u, NO_INTERFACE = (int)0x80004002u,
       NO_AGGREGATION = (int)0x80040110u, NO_MEMORY = (int)0x8007000eu, FAILED = (int)0x80004005u };
#define SHELL_ID(first, second, a, b, c, d, e, f, g, h) \
    {{(uint8_t)(first), (uint8_t)((first) >> 8), (uint8_t)((first) >> 16), (uint8_t)((first) >> 24), \
      (uint8_t)(second), (uint8_t)((second) >> 8), (uint8_t)((second) >> 16), (uint8_t)((second) >> 24), a, b, c, d, e, f, g, h}}
static const Guid unknown = {{[8] = 0xc0, [15] = 0x46}}, class_factory = {{1, [8] = 0xc0, [15] = 0x46}},
    complete_class = SHELL_ID(0x00bb2763u, 0x11d06a77u, 0xa5, 0x35, 0, 0xc0, 0x4f, 0xd7, 0xd0, 0x62),
    complete = SHELL_ID(0x00bb2762u, 0x11d06a77u, 0xa5, 0x35, 0, 0xc0, 0x4f, 0xd7, 0xd0, 0x62),
    complete2 = SHELL_ID(0xeac04bc0u, 0x11d23791u, 0xbb, 0x95, 0, 0x60, 0x97, 0x7b, 0x46, 0x4c),
    drop_down = SHELL_ID(0x3cd141f4u, 0x11d23c6au, 0xbc, 0xaa, 0, 0xc0, 0x4f, 0xd9, 0x29, 0xdb);
static int same(const Guid *a, const Guid *b) { return !__builtin_memcmp(a, b, sizeof *a); }

typedef struct Unknown Unknown;
struct Unknown {
    const struct {
        u32(__stdcall *query)(Unknown *, const Guid *, void **);
        u32(__stdcall *add)(Unknown *);
        u32(__stdcall *release)(Unknown *);
    } *vt;
};
typedef struct {
    const void *const *main, *const *list; // the two interfaces
    u32 refs, options;
    int enabled;
    uintptr_t edit;
    Unknown *words;
} Complete;
static Complete *of_list(void *face) { return (Complete *)((uint8_t *)face - offsetof(Complete, list)); }

static u32 __stdcall add_ref(Complete *c) { return __atomic_add_fetch(&c->refs, 1, __ATOMIC_RELAXED); }
static u32 __stdcall release(Complete *c) {
    u32 left = __atomic_sub_fetch(&c->refs, 1, __ATOMIC_ACQ_REL);
    if (!left) {
        if (c->words) c->words->vt->release(c->words);
        free(c);
    }
    return left;
}
static u32 __stdcall query(Complete *c, const Guid *iid, void **out) {
    if (!out) return POINTER;
    *out = NULL;
    if (!iid) return INVALID;
    if (same(iid, &unknown) || same(iid, &complete) || same(iid, &complete2)) *out = c;
    else if (same(iid, &drop_down)) *out = &c->list;
    else return NO_INTERFACE;
    add_ref(c);
    return 0;
}
static u32 __stdcall init(Complete *c, uintptr_t edit, Unknown *words, const u16 *key, const u16 *format) {
    (void)key, (void)format; // the text of Ctrl+Enter
    if (!IsWindow(edit) || !words) return INVALID;
    if (c->words) return FAILED; // one field for each object
    words->vt->add(words);
    c->words = words;
    c->edit = edit;
    c->enabled = 1;
    return 0;
}
static u32 __stdcall enable(Complete *c, int on) { return c->enabled = on != 0, 0; }
static u32 __stdcall set_options(Complete *c, u32 options) { return c->options = options, 0; }
static u32 __stdcall get_options(Complete *c, u32 *out) { return out ? *out = c->options, 0 : (u32)POINTER; }

static u32 __stdcall list_query(void *f, const Guid *iid, void **out) { return query(of_list(f), iid, out); }
static u32 __stdcall list_add(void *f) { return add_ref(of_list(f)); }
static u32 __stdcall list_release(void *f) { return release(of_list(f)); }
static u32 __stdcall list_status(void *f, u32 *flags, u16 **text) {
    (void)f;
    if (flags) *flags = 0; // not ACDD_VISIBLE
    if (text) *text = NULL;
    return 0;
}
static u32 __stdcall list_reset(void *f) { return (void)f, 0; }
static const void *const main_table[] = {query, add_ref, release, init, enable, set_options, get_options};
static const void *const list_table[] = {list_query, list_add, list_release, list_status, list_reset};

// The class object is immortal process state.
static u32 __stdcall factory_ref(void *o) { return (void)o, 1; }
static u32 __stdcall factory_query(void *o, const Guid *iid, void **out) {
    if (!out) return POINTER;
    *out = NULL;
    if (!iid) return INVALID;
    if (!same(iid, &unknown) && !same(iid, &class_factory)) return NO_INTERFACE;
    *out = o;
    return 0;
}
static u32 __stdcall factory_create(void *o, void *outer, const Guid *iid, void **out) {
    (void)o;
    if (!out) return POINTER;
    *out = NULL;
    if (outer) return NO_AGGREGATION;
    Complete *c = malloc(sizeof *c);
    if (!c) return NO_MEMORY;
    *c = (Complete){.main = main_table, .list = list_table, .refs = 1};
    u32 hr = query(c, iid, out);
    release(c);
    return hr;
}
static u32 __stdcall factory_lock(void *o, int lock) { return (void)o, (void)lock, 0; }
int wxe_complete_class(const void *id) { return same(id, &complete_class); }
u32 wxe_complete_factory(const void *iid, void **out) {
    static const void *const methods[] = {factory_query, factory_ref, factory_ref, factory_create, factory_lock};
    static const void *const *factory = methods;
    return factory_query(&factory, iid, out);
}
