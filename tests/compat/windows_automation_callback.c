// SPDX-License-Identifier: MIT
// cc -std=c11 -Wall -Wextra -Werror tests/compat/windows_automation_callback.c -o /tmp/callback
// Host test of callback leases and checked ABI decoding. No OS, IPC or guest required.
#undef NDEBUG
#include <assert.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
#include "../../libs/libwxecore/automation_abi.h"

typedef uint32_t u32;
typedef uint8_t u8;
typedef struct { u8 bytes[16]; } Guid;
typedef struct Object Object;
typedef struct {
    u32 (*query)(Object *, const Guid *, void **);
    u32 (*add_ref)(Object *);
    u32 (*release)(Object *);
    void *create;
} Vtable;
struct Object { const Vtable *vt; };
typedef struct { Object base; u32 ticket, refs, factory; void *automation; } LocalProxy;
typedef struct { LocalProxy *root; Guid iid; WxeInterface shape; } AutomationProxy;
typedef struct { Object *obj; Guid iid; WxeInterface shape; } AutomationServer;
typedef struct { u32 ticket, apt, owner; Object *obj; AutomationServer *automation; } RotLease;
typedef struct { u32 ticket, index; } CallbackRef;
enum { MAX_CLASSES = 1, LOCAL_NO_IID = 0x80004002u, NOT_IMPL = 0x80004001u,
       INVALID_ARG = 0x80070057u, DENIED = 0x80070005u };
static RotLease class_clients[MAX_CLASSES];
static u32 class_client_count, locked, apartment = 42, offered = 88, retained;
static u32 principal = 4, teardown;
static u32 bad_metadata, query_error, bind_error, claims, drops, finishes;
static const Guid parent = {{13}}, child = {{17}};
static void enter(void) { assert(!locked); locked = 1; }
static void leave(void) { assert(locked); locked = 0; }
static u32 caller(u32 *apt, u32 *owner) { *apt = apartment; *owner = principal; return 0; }

// Keep separate counters for the original object and its queried interface.
static Object identity, typed;
static u32 identities = 1, interfaces;
static u32 add(Object *o) {
    assert(!locked && o == &identity);
    return ++identities;
}
static u32 release(Object *o) {
    assert(!locked && (o == &identity || o == &typed));
    u32 *refs = o == &identity ? &identities : &interfaces;
    assert(*refs);
    return --*refs;
}
static u32 query(Object *o, const Guid *iid, void **out) {
    assert(!locked && o == &identity && !memcmp(iid, &child, 16));
    if (query_error) return query_error;
    if (teardown == 1) apartment = 0;
    if (teardown == 2) ++principal;
    ++interfaces;
    *out = &typed;
    return 0;
}
static void rot_unbind(AutomationServer *s) {
    assert(s && s->obj == &typed);
    s->obj->vt->release(s->obj);
    free(s);
}

int wxe_callback_read(const void *iid, int embedded, unsigned slot, unsigned index,
                      void *out, unsigned capacity) {
    // One callback method at slot 7, with one LONG* [in,out].
    static const u8 blob[80] = {17, [16]='W','X','A',1,17, [36]=8,1,
                               [44]=7,1,1,1, 3,3,1,1};
    assert(!locked && capacity >= sizeof blob && !memcmp(iid, &parent, 16));
    assert(slot == 13 && index == 1);
    memcpy(out, blob, sizeof blob);
    if (bad_metadata == 1u + (unsigned)embedded) ((u8 *)out)[20] ^= 1;
    return sizeof blob;
}

static u32 local_call(u32 op, u32 arg, u32 ticket) {
    assert(!locked);
    if (op == 20) { assert(arg == 77 && !ticket); return offered; }
    if (op == 21) {
        ++claims;
        return arg == 88 && ticket == 77 ? 0 : DENIED;
    }
    assert(op == 22 && !ticket);
    ++finishes;
    return retained;
}
static u32 proxy_query(Object *o, const Guid *id, void **out) {
    (void)o; (void)id; (void)out;
    abort();
}
static u32 proxy_add(Object *o) { return ++((LocalProxy *)o)->refs; }
static u32 proxy_release(Object *o) {
    LocalProxy *p = (LocalProxy *)o;
    assert(p->refs);
    if (--p->refs) return p->refs;
    ++drops;
    free(p);
    return 0;
}
static AutomationProxy view;
static u32 proxy_bound_query(LocalProxy *p, const Guid *id, void **out,
                             const WxeInterface *expected) {
    assert(p->refs == 1 && p->ticket == 88 && !memcmp(id, &child, 16));
    assert(expected->slots == 8 && expected->methods[0].args[0].flags == 3);
    if (bind_error) return bind_error;
    view.root = p;
    proxy_add(&p->base);
    *out = &view;
    return 0;
}

#include "../../libs/libwxecore/automation_callback.h"

static void idle(void) {
    assert(!locked && identities == 1 && !interfaces && !class_client_count);
    assert(!class_clients[0].ticket && !class_clients[0].automation);
}

int main(void) {
    static const Vtable vt = {query, add, release, NULL};
    identity.vt = typed.vt = &vt;
    LocalProxy root = {.ticket = 77};
    AutomationProxy endpoint = {.root = &root, .iid = parent};
    WxeMethod method = {.slot = 13, .count = 2, .words = 2, .invoke = 1,
                        .args = {{3,1,0,1},{29,1,1,1}}};
    u32 t = 0;
    apartment = 0;
    assert(offer_callback(&endpoint, 13, 1, &identity, &t) == NOT_IMPL);
    apartment = 42;
    bad_metadata = 1;
    assert(offer_callback(&endpoint, 13, 1, &identity, &t) == LOCAL_NO_IID);
    bad_metadata = 0;
    query_error = DENIED;
    assert(offer_callback(&endpoint, 13, 1, &identity, &t) == DENIED);
    query_error = 0;
    for (teardown = 1; teardown <= 2; ++teardown) {
        assert(offer_callback(&endpoint, 13, 1, &identity, &t) == 0x80010108u);
        idle();
        apartment = 42;
        principal = 4;
    }
    teardown = 0;
    offered = DENIED;
    assert(offer_callback(&endpoint, 13, 1, &identity, &t) == DENIED);
    offered = 0;
    assert(offer_callback(&endpoint, 13, 1, &identity, &t) == LOCAL_NO_IID);
    idle();
    assert(!t);
    offered = 88;
    assert(!offer_callback(&endpoint, 13, 1, &identity, &t) && t == 88);
    RotLease *l = class_clients;
    assert(class_client_count == 1 && l->owner == 4 && l->apt == 42 && l->ticket == t);
    assert(l->obj == &identity && l->automation->obj == &typed);
    assert(identities == 2 && interfaces == 1);
    offered = 89;
    u32 extra = 0;
    assert(offer_callback(&endpoint, 13, 1, &identity, &extra) == 0x8007000eu);
    assert(!extra && finishes == 1 && identities == 2 && interfaces == 1);

    AutomationProxy *out = NULL;
    CallbackRef ref = {88,1};
    assert(accept_callback(77, &parent, &method, (CallbackRef){0,1}, &out) == INVALID_ARG);
    assert(accept_callback(77, &parent, &method, (CallbackRef){88,0}, &out) == INVALID_ARG);
    assert(accept_callback(77, &parent, &method, (CallbackRef){88,2}, &out) == INVALID_ARG);
    bad_metadata = 2;
    assert(accept_callback(77, &parent, &method, ref, &out) == LOCAL_NO_IID);
    bad_metadata = 0;
    assert(!claims);
    assert(accept_callback(11, &parent, &method, ref, &out) == DENIED);
    assert(accept_callback(77, &parent, &method, (CallbackRef){99,1}, &out) == DENIED);
    assert(claims == 2 && !drops && !out);
    bind_error = LOCAL_NO_IID;
    assert(accept_callback(77, &parent, &method, ref, &out) == LOCAL_NO_IID);
    assert(drops == 1 && !out);
    finish_callback(t);
    idle();

    offered = 88;
    assert(!offer_callback(&endpoint, 13, 1, &identity, &t));
    bind_error = 0;
    assert(!accept_callback(77, &parent, &method, ref, &out));
    assert(out == &view && out->root->refs == 1);
    retained = 1;
    finish_callback(t);
    assert(identities == 2 && interfaces == 1 && class_client_count == 1);
    assert(!proxy_release(&out->root->base) && drops == 2);
    retained = 0;
    finish_callback(t);
    idle();
    finish_callback(t); // stale completion cannot release twice
    idle();
    return 0;
}
