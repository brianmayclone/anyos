// SPDX-License-Identifier: MIT
// Compartments of the Text Services Framework: values under a GUID that the
// parts of a program share through a thread manager, a document or a context,
// with sinks that hear about each change. Also the lists of sinks.
#include "text_services.h"
#include "propvariant.h"
extern void *malloc(size_t);
extern void free(void *);
u32 WIN(PropVariantClear, 4) PropVariantClear(PropVariant *);
u32 WIN(PropVariantCopy, 8) PropVariantCopy(PropVariant *, const PropVariant *);

static const Guid cell_id = {0xbb08f7a9, 0x607a, 0x4384, {0x86, 0x23, 0x05, 0x68, 0x92, 0xb6, 0x43, 0x71}},
    cell_sink_id = {0x743abd5f, 0xf26d, 0x48df, {0x8c, 0xc5, 0x23, 0x84, 0x92, 0x41, 0x9b, 0x64}};
static volatile int guard;
static void lock(void) {
    while (__atomic_exchange_n(&guard, 1, __ATOMIC_ACQUIRE)) Sleep(0);
}
static void unlock(void) { __atomic_store_n(&guard, 0, __ATOMIC_RELEASE); }

// A value that several threads read. Copying it runs code of the program when
// it is an object, which must not happen under the lock. So a reader takes a
// reference to the value itself there and copies it afterwards.
struct TextValue { u32 refs; PropVariant value; };
static TextValue *value_make(const PropVariant *v) { // takes over what `v` owns
    TextValue *t = malloc(sizeof *t);
    if (t) t->refs = 1, t->value = *v;
    return t;
}
static TextValue *value_read(TextValue **place) {
    lock();
    TextValue *t = *place;
    if (t) ++t->refs;
    unlock();
    return t;
}
static void value_drop(TextValue *t) {
    if (!t) return;
    lock();
    u32 left = --t->refs;
    unlock();
    if (left) return;
    PropVariantClear(&t->value);
    free(t);
}

u32 text_sink_add(TextSinks *s, const Guid *iid, void *object, u32 *cookie) {
    static u32 cookies;
    void *sink = NULL;
    if (!object || !cookie) return TEXT_INVALID;
    *cookie = UINT32_MAX;
    if (text_ask(object, iid, &sink) >> 31 || !sink) return TEXT_UNEXPECTED;
    TextValue *kept = value_make(&(PropVariant){.type = VT_UNKNOWN, .data = sink});
    if (!kept) return text_drop(sink), TEXT_NO_MEMORY;
    lock();
    for (unsigned i = 0; i < TEXT_SINKS; ++i)
        if (!s->sink[i]) {
            s->sink[i] = kept;
            *cookie = s->cookie[i] = ++cookies;
            unlock();
            return 0;
        }
    unlock();
    value_drop(kept);
    return TEXT_CONNECTIONS_FULL;
}
u32 text_sink_remove(TextSinks *s, u32 cookie) {
    TextValue *sink = NULL;
    lock();
    for (unsigned i = 0; i < TEXT_SINKS; ++i)
        if (s->sink[i] && s->cookie[i] == cookie) sink = s->sink[i], s->sink[i] = NULL;
    unlock();
    value_drop(sink);
    return sink ? 0 : TEXT_NO_CONNECTION;
}
u32 text_sinks_copy(TextSinks *s, void *out[TEXT_SINKS]) {
    u32 n = 0;
    for (unsigned i = 0; i < TEXT_SINKS; ++i) {
        TextValue *sink = value_read(&s->sink[i]);
        if (sink) text_hold(out[n++] = sink->value.data);
        value_drop(sink);
    }
    return n;
}
void text_sinks_clear(TextSinks *s) {
    for (unsigned i = 0; i < TEXT_SINKS; ++i) value_drop(s->sink[i]), s->sink[i] = NULL;
}

struct Cell {
    const void *const *v, *const *source;
    u32 refs;
    int telling; // SetValue is not allowed inside OnChange
    Guid id;
    TextValue *value; // NULL until somebody sets one
    TextSinks sinks;
    Cell *next;
};
static u32 __stdcall cell_hold(Cell *c) { return __atomic_add_fetch(&c->refs, 1, __ATOMIC_RELAXED); }
static u32 __stdcall cell_drop(Cell *c) {
    u32 n = __atomic_sub_fetch(&c->refs, 1, __ATOMIC_ACQ_REL);
    if (n) return n;
    text_sinks_clear(&c->sinks);
    value_drop(c->value);
    free(c);
    return 0;
}
static u32 __stdcall cell_query(Cell *c, const Guid *iid, void **out) {
    if (!out || !iid) return TEXT_INVALID;
    *out = NULL;
    if (text_same(iid, &text_unknown_id) || text_same(iid, &cell_id)) *out = c;
    else if (text_same(iid, &text_source_id)) *out = &c->source;
    else return TEXT_NO_INTERFACE;
    cell_hold(c);
    return 0;
}
static u32 __stdcall cell_set(Cell *c, u32 client, const PropVariant *value) {
    (void)client;
    PropVariant copy = {0};
    void *sink[TEXT_SINKS];
    if (!value || (value->type != VT_I4 && value->type != VT_BSTR && value->type != VT_UNKNOWN)) return TEXT_INVALID;
    if (__atomic_load_n(&c->telling, __ATOMIC_RELAXED)) return TEXT_UNEXPECTED;
    u32 hr = PropVariantCopy(&copy, value);
    if (hr) return hr;
    TextValue *fresh = value_make(&copy);
    if (!fresh) return PropVariantClear(&copy), TEXT_NO_MEMORY;
    lock();
    TextValue *old = c->value;
    c->value = fresh;
    unlock();
    value_drop(old);
    cell_hold(c); // a sink may release the last reference
    u32 n = text_sinks_copy(&c->sinks, sink);
    __atomic_store_n(&c->telling, 1, __ATOMIC_RELAXED);
    for (u32 i = 0; i < n; ++i) {
        (*(u32(__stdcall ***)(void *, const Guid *))sink[i])[3](sink[i], &c->id);
        text_drop(sink[i]);
    }
    __atomic_store_n(&c->telling, 0, __ATOMIC_RELAXED);
    cell_drop(c);
    return 0;
}
// S_FALSE and VT_EMPTY as long as nobody has set a value.
static u32 __stdcall cell_get(Cell *c, PropVariant *value) {
    if (!value) return TEXT_INVALID;
    __builtin_memset(value, 0, sizeof *value);
    TextValue *now = value_read(&c->value);
    u32 hr = now ? PropVariantCopy(value, &now->value) : TEXT_FALSE;
    value_drop(now);
    return hr;
}
static const void *const cell_table[] = {cell_query, cell_hold, cell_drop, cell_set, cell_get};

static Cell *of_source(void *source) { return (Cell *)((char *)source - offsetof(Cell, source)); }
static u32 __stdcall source_query(void *s, const Guid *iid, void **out) { return cell_query(of_source(s), iid, out); }
static u32 __stdcall source_hold(void *s) { return cell_hold(of_source(s)); }
static u32 __stdcall source_drop(void *s) { return cell_drop(of_source(s)); }
static u32 __stdcall source_advise(void *s, const Guid *iid, void *object, u32 *cookie) {
    if (!iid) return TEXT_INVALID;
    return text_same(iid, &cell_sink_id) ? text_sink_add(&of_source(s)->sinks, iid, object, cookie) : TEXT_INVALID;
}
static u32 __stdcall source_unadvise(void *s, u32 cookie) { return text_sink_remove(&of_source(s)->sinks, cookie); }
static const void *const source_table[] = {source_query, source_hold, source_drop, source_advise, source_unadvise};

static u32 __stdcall group_query(Compartments *g, const Guid *iid, void **out) {
    if (g->owner) return text_ask(g->owner, iid, out);
    if (!out || !iid) return TEXT_INVALID;
    *out = text_same(iid, &text_unknown_id) || text_same(iid, &text_compartments_id) ? g : NULL;
    return *out ? 0 : TEXT_NO_INTERFACE;
}
static u32 __stdcall group_hold(Compartments *g) { return g->owner ? text_hold(g->owner) : 2; }
static u32 __stdcall group_drop(Compartments *g) { return g->owner ? text_drop(g->owner) : 1; }
static u32 __stdcall group_get(Compartments *g, const Guid *id, Cell **out) {
    if (!out || !id) return TEXT_INVALID;
    Cell *fresh = malloc(sizeof *fresh), *c;
    lock();
    for (c = g->cells; c && !text_same(id, &c->id); c = c->next) {}
    if (!c && fresh) {
        *fresh = (Cell){.v = cell_table, .source = source_table, .refs = 1, .id = *id, .next = g->cells};
        g->cells = c = fresh;
        fresh = NULL;
    }
    if (c) cell_hold(c);
    unlock();
    free(fresh);
    *out = c;
    return c ? 0 : TEXT_NO_MEMORY;
}
static u32 __stdcall group_clear(Compartments *g, u32 client, const Guid *id) {
    (void)client;
    Cell *c = NULL;
    if (!id) return TEXT_INVALID;
    lock();
    for (Cell **p = &g->cells; *p; p = &(*p)->next)
        if (text_same(id, &(*p)->id)) { c = *p; *p = c->next; break; }
    unlock();
    if (!c) return TEXT_NO_CONNECTION;
    cell_drop(c);
    return 0;
}
static u32 __stdcall group_list(Compartments *g, void **out) {
    (void)g;
    if (!out) return TEXT_INVALID;
    *out = NULL;
    return TEXT_NOT_THERE;
}
static const void *const group_table[] = {group_query, group_hold, group_drop, group_get, group_clear, group_list};

void text_compartments_begin(Compartments *g, void *owner) { *g = (Compartments){group_table, owner, NULL}; }
void text_compartments_end(Compartments *g) {
    for (Cell *c = g->cells, *next; c; c = next) next = c->next, cell_drop(c);
    g->cells = NULL;
}
