// SPDX-License-Identifier: MIT
// Contexts of the Text Services Framework: the text of a program as a text
// service sees it. WXE has no text services, so nothing reads or changes the
// text through a context: there are no edit sessions, and what needs one
// answers that there is no lock. The store of the program gets no sink
// because nobody waits for its changes. Typed characters arrive as WM_CHAR.
#include "text_services.h"
extern void *malloc(size_t);
extern void free(void *);

static const Guid context_id = TF_ID(0xaa80e7fd),
    edit_sink_id = {0x8127d409, 0xccd3, 0x4683, {0x96, 0x7a, 0xb4, 0x3d, 0x5b, 0x48, 0x2b, 0xf7}},
    store_id = {0x28888fe3, 0xc2a0, 0x483a, {0xa3, 0xea, 0x8c, 0xb1, 0xce, 0x51, 0xff, 0x3d}};
enum { NO_LOCK = 0x80040201u };
struct Context {
    const void *const *v, *const *source;
    u32 refs;
    int pushed;
    Document *document; // with a reference unless the document holds the context
    void *store;        // ITextStoreACP of the program or NULL
    Compartments compartments;
    TextSinks sinks;
};
static u32 __stdcall context_hold(Context *c) { return __atomic_add_fetch(&c->refs, 1, __ATOMIC_RELAXED); }
static u32 __stdcall context_drop(Context *c) {
    u32 n = __atomic_sub_fetch(&c->refs, 1, __ATOMIC_ACQ_REL);
    if (n) return n;
    text_sinks_clear(&c->sinks);
    text_compartments_end(&c->compartments);
    if (c->store) text_drop(c->store);
    if (c->document && !c->pushed) text_drop(c->document);
    free(c);
    return 0;
}
static u32 __stdcall context_query(Context *c, const Guid *iid, void **out) {
    if (!out || !iid) return TEXT_INVALID;
    *out = NULL;
    if (text_same(iid, &text_unknown_id) || text_same(iid, &context_id)) *out = c;
    else if (text_same(iid, &text_source_id)) *out = &c->source;
    else if (text_same(iid, &text_compartments_id)) *out = &c->compartments;
    else return TEXT_NO_INTERFACE;
    context_hold(c);
    return 0;
}
static u32 __stdcall edit_session(Context *c, u32 client, void *session, u32 flags, u32 *result) {
    (void)c; (void)client; (void)flags;
    if (!session || !result) return TEXT_INVALID;
    *result = TEXT_FAILED;
    return TEXT_NOT_THERE;
}
static u32 __stdcall in_write_session(Context *c, u32 client, int *out) {
    (void)c; (void)client;
    if (!out) return TEXT_INVALID;
    *out = 0;
    return 0;
}
static u32 __stdcall get_selection(Context *c, u32 cookie, u32 index, u32 count, void *selection, u32 *got) {
    (void)c; (void)cookie; (void)index; (void)count; (void)selection;
    if (!got) return TEXT_INVALID;
    *got = 0;
    return NO_LOCK;
}
static u32 __stdcall set_selection(Context *c, u32 cookie, u32 count, const void *selection) {
    (void)c; (void)cookie; (void)count; (void)selection;
    return NO_LOCK;
}
static u32 __stdcall edge(Context *c, u32 cookie, void **range) {
    (void)c; (void)cookie;
    if (!range) return TEXT_INVALID;
    *range = NULL;
    return NO_LOCK;
}
static u32 __stdcall missing(Context *c, void **out) {
    (void)c;
    if (!out) return TEXT_INVALID;
    *out = NULL;
    return TEXT_NOT_THERE;
}
// TF_STATUS is TS_STATUS, which the store of the program knows.
static u32 __stdcall status(Context *c, u32 *out) {
    if (!out) return TEXT_INVALID;
    out[0] = out[1] = 0;
    return c->store ? (*(u32(__stdcall ***)(void *, u32 *))c->store)[6](c->store, out) : 0;
}
static u32 __stdcall property(Context *c, const Guid *id, void **out) { return id ? missing(c, out) : TEXT_INVALID; }
static u32 __stdcall track(Context *c, void *a, u32 na, void *b, u32 nb, void **out) {
    (void)a; (void)na; (void)b; (void)nb;
    return missing(c, out);
}
static u32 __stdcall document(Context *c, Document **out) {
    if (!out) return TEXT_INVALID;
    if ((*out = c->document) == NULL) return TEXT_FALSE;
    text_hold(*out);
    return 0;
}
static u32 __stdcall backup(Context *c, u32 cookie, void *range, void **out) {
    (void)cookie; (void)range;
    return missing(c, out);
}
static const void *const context_table[] = {context_query, context_hold, context_drop, edit_session, in_write_session,
    get_selection, set_selection, edge, edge, missing, missing, status, property, property, track, missing, document, backup};

static Context *of_source(void *source) { return (Context *)((char *)source - offsetof(Context, source)); }
static u32 __stdcall source_query(void *s, const Guid *iid, void **out) { return context_query(of_source(s), iid, out); }
static u32 __stdcall source_hold(void *s) { return context_hold(of_source(s)); }
static u32 __stdcall source_drop(void *s) { return context_drop(of_source(s)); }
// ITfTextEditSink hears of edit sessions, and there are none to tell about.
static u32 __stdcall source_advise(void *s, const Guid *iid, void *object, u32 *cookie) {
    if (!iid) return TEXT_INVALID;
    return text_same(iid, &edit_sink_id) ? text_sink_add(&of_source(s)->sinks, iid, object, cookie) : TEXT_INVALID;
}
static u32 __stdcall source_unadvise(void *s, u32 cookie) { return text_sink_remove(&of_source(s)->sinks, cookie); }
static const void *const source_table[] = {source_query, source_hold, source_drop, source_advise, source_unadvise};

u32 text_context_make(Document *d, u32 client, void *object, Context **out, u32 *cookie) {
    static u32 cookies;
    (void)client;
    Context *c = malloc(sizeof *c);
    if (!c) return TEXT_NO_MEMORY;
    *c = (Context){.v = context_table, .source = source_table, .refs = 1, .document = d};
    text_compartments_begin(&c->compartments, c);
    text_hold(d);
    // The object may also be only an owner of compositions, without a store.
    if (object && text_ask(object, &store_id, &c->store) >> 31) c->store = NULL;
    *cookie = __atomic_add_fetch(&cookies, 1, __ATOMIC_RELAXED);
    *out = c;
    return 0;
}
Context *text_context(void *o) { return o && *(const void *const **)o == context_table ? o : NULL; }
Document *text_context_document(Context *c) { return c->document; }
// Pushed: the document keeps the context. Popped: the context has left it for
// good and lets the store of the program go.
void text_context_pushed(Context *c, int pushed) {
    if (pushed) {
        c->pushed = 1;
        context_hold(c);
        text_drop(c->document);
        return;
    }
    void *store = c->store;
    c->document = NULL;
    c->store = NULL;
    c->pushed = 0;
    if (store) text_drop(store);
    context_drop(c);
}
