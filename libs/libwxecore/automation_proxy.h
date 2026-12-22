// SPDX-License-Identifier: MIT
// PE32 early binding for dual interfaces. Never transfer server pointers.
// Only local metadata selects the caller's stack layout and server method.
#pragma once
#include "win32/automation.h"
#include "automation_wire.h"

enum { LOCAL_QUERY = 1, LOCAL_INVOKE = 2, LOCAL_CAP = 16384, LOCAL_NO_IID = 0x80004002 };
typedef struct { u32 size, operation; Guid iid; u8 payload[]; } LocalQuery;
typedef struct { u32 size, status; u8 payload[]; } LocalResult;
typedef struct {
    void **vt;
    LocalProxy *root;
    Guid iid;
    WxeInterface shape;
    void *slots[WXE_ABI_MAX_SLOTS];
} AutomationProxy;
typedef struct {
    Object *obj;
    Guid iid;
    WxeInterface shape;
} AutomationServer;

static u32 shape_bytes(const WxeInterface *shape) {
    return offsetof(WxeInterface, methods) + shape->count * sizeof(WxeMethod);
}

int wxe_pump_activation(void);
static u32 automation_exchange(LocalProxy *p, LocalQuery *req, LocalResult *reply, u32 capacity) {
    u32 ticket = p->ticket;
    u32 hr = local_call(13, U(req), ticket);
    if (hr) return hr;
    u32 start = GetTickCount(), limit = 30000;
    do {
        reply->size = capacity;
        hr = local_call(16, U(reply), ticket);
        if (!hr) return reply->size >= 4 ? reply->status : 0x8001000f;
        if (hr != 0x8000000a) break;
        wxe_pump_activation();
        // Interactive methods can outlive the dispatch timeout. Extend
        // only after the server has actually taken this invocation.
        u32 elapsed = GetTickCount() - start;
        if (elapsed >= limit) {
            if (limit != 30000 || req->operation != LOCAL_INVOKE ||
                local_call(17, ticket, 0) != 0)
                break;
            limit = 30u * 60u * 1000u;
        }
        Sleep(elapsed < 1000 ? 1 : 10);
    } while (1);
    // A timed-out call may have run. Never reissue it or reuse the channel.
    local_call(7, ticket, 0);
    return hr == 0x8000000a ? 0x8001011f : hr;
}

static u32 API automation_qi(AutomationProxy *self, const Guid *iid, void **out) {
    return proxy_query(&self->root->base, iid, out);
}
static u32 API automation_add(AutomationProxy *self) {
    return proxy_add(&self->root->base);
}
static u32 API automation_release(AutomationProxy *self) {
    return proxy_release(&self->root->base);
}
// The metadata subset supplies neither names nor a full ITypeInfo.
static u32 API automation_count(AutomationProxy *self, u32 *count) {
    (void)self;
    if (!count) return BAD_PTR;
    *count = 0;
    return 0;
}
static u32 API automation_info(AutomationProxy *self, u32 index, u32 locale, void **out) {
    (void)self; (void)index; (void)locale;
    if (!out) return BAD_PTR;
    *out = NULL;
    return 0x8002000b; // DISP_E_BADINDEX
}
static u32 API automation_names(AutomationProxy *self, const Guid *id, void *names,
                                u32 n, u32 locale, void *ids) {
    (void)self; (void)id; (void)names; (void)n; (void)locale; (void)ids;
    return NOT_IMPL;
}
static u32 API automation_dispatch(AutomationProxy *self, u32 memid, const Guid *id, u32 locale,
                                   u16 flags, void *args, void *result, void *ex, u32 *bad) {
    (void)self; (void)memid; (void)id; (void)locale; (void)flags;
    (void)args; (void)result; (void)ex; (void)bad;
    return NOT_IMPL;
}

static __declspec(noinline) u32 automation_call(AutomationProxy *self, u32 slot, const u32 *args) {
    const WxeMethod *method = wxe_abi_method(&self->shape, slot);
    if (!method) return INVALID_ARG;
    // op 13 copies the request before op 16 uses the same buffer for the reply.
    LocalQuery *req = malloc(LOCAL_CAP + 4);
    if (!req) return 0x8007000e;
    req->operation = LOCAL_INVOKE;
    req->iid = self->iid;
    u32 length = LOCAL_CAP + 4 - sizeof(*req);
    u32 hr = wxe_wire_encode_request(method, args, req->payload, &length);
    if (!hr) {
        req->size = sizeof(*req) - 4 + length;
        LocalResult *reply = (LocalResult *)req;
        automation_add(self);
        hr = automation_exchange(self->root, req, reply, LOCAL_CAP);
        if (!hr) {
            u32 status;
            hr = wxe_wire_decode_reply(method, reply->payload, reply->size - 4, args, &status);
            if (!hr) hr = status;
        }
        automation_release(self);
    }
    free(req);
    return hr;
}

// Statically typed stdcall entrypoints keep stack cleanup correct without
// executable memory, writable code or a stack-fixup trampoline.
#define AUTOMATION_SLOTS(F) \
    F(7) F(8) F(9) F(10) F(11) F(12) F(13) F(14) F(15) F(16) F(17) F(18) \
    F(19) F(20) F(21) F(22) F(23) F(24) F(25) F(26) F(27) F(28) F(29) F(30) \
    F(31) F(32) F(33) F(34) F(35) F(36) F(37) F(38) F(39) F(40) F(41) F(42) \
    F(43) F(44) F(45) F(46) F(47) F(48) F(49) F(50) F(51) F(52) F(53) F(54) \
    F(55) F(56) F(57) F(58) F(59) F(60) F(61) F(62) F(63)
#define AUTOMATION_ENTRY(slot,n,params,...) \
    static u32 API entry_##slot##_##n params { \
        const u32 args[] = {__VA_ARGS__}; \
        return automation_call(self,slot,args); \
    }
#define AUTOMATION_ENTRIES(s) \
    AUTOMATION_ENTRY(s,0,(AutomationProxy *self),0) \
    AUTOMATION_ENTRY(s,1,(AutomationProxy *self,u32 a0),a0) \
    AUTOMATION_ENTRY(s,2,(AutomationProxy *self,u32 a0,u32 a1),a0,a1) \
    AUTOMATION_ENTRY(s,3,(AutomationProxy *self,u32 a0,u32 a1,u32 a2),a0,a1,a2) \
    AUTOMATION_ENTRY(s,4,(AutomationProxy *self,u32 a0,u32 a1,u32 a2,u32 a3),a0,a1,a2,a3) \
    AUTOMATION_ENTRY(s,5,(AutomationProxy *self,u32 a0,u32 a1,u32 a2,u32 a3,u32 a4),a0,a1,a2,a3,a4) \
    AUTOMATION_ENTRY(s,6,(AutomationProxy *self,u32 a0,u32 a1,u32 a2,u32 a3,u32 a4,u32 a5),a0,a1,a2,a3,a4,a5) \
    AUTOMATION_ENTRY(s,7,(AutomationProxy *self,u32 a0,u32 a1,u32 a2,u32 a3,u32 a4,u32 a5,u32 a6),a0,a1,a2,a3,a4,a5,a6) \
    AUTOMATION_ENTRY(s,8,(AutomationProxy *self,u32 a0,u32 a1,u32 a2,u32 a3,u32 a4,u32 a5,u32 a6,u32 a7),a0,a1,a2,a3,a4,a5,a6,a7)
AUTOMATION_SLOTS(AUTOMATION_ENTRIES)
#define AUTOMATION_ROW(s) [s] = {entry_##s##_0, entry_##s##_1, entry_##s##_2, entry_##s##_3, \
    entry_##s##_4, entry_##s##_5, entry_##s##_6, entry_##s##_7, entry_##s##_8},
static void *const automation_entries[64][9] = {AUTOMATION_SLOTS(AUTOMATION_ROW)};
#undef AUTOMATION_ROW
#undef AUTOMATION_ENTRIES
#undef AUTOMATION_ENTRY
#undef AUTOMATION_SLOTS

static u32 automation_invoke(Object *o, const WxeMethod *m, u32 *a) {
    void *fn = ((void *const *)o->vt)[m->slot];
    if (!fn) return NOT_IMPL;
    switch (m->words) {
    case 0: return ((u32 (API *)(Object *))fn)(o);
    case 1: return ((u32 (API *)(Object *,u32))fn)(o,a[0]);
    case 2: return ((u32 (API *)(Object *,u32,u32))fn)(o,a[0],a[1]);
    case 3: return ((u32 (API *)(Object *,u32,u32,u32))fn)(o,a[0],a[1],a[2]);
    case 4: return ((u32 (API *)(Object *,u32,u32,u32,u32))fn)(o,a[0],a[1],a[2],a[3]);
    case 5: return ((u32 (API *)(Object *,u32,u32,u32,u32,u32))fn)(o,a[0],a[1],a[2],a[3],a[4]);
    case 6: return ((u32 (API *)(Object *,u32,u32,u32,u32,u32,u32))fn)(o,a[0],a[1],a[2],a[3],a[4],a[5]);
    case 7: return ((u32 (API *)(Object *,u32,u32,u32,u32,u32,u32,u32))fn)(o,a[0],a[1],a[2],a[3],a[4],a[5],a[6]);
    case 8: return ((u32 (API *)(Object *,u32,u32,u32,u32,u32,u32,u32,u32))fn)(o,a[0],a[1],a[2],a[3],a[4],a[5],a[6],a[7]);
    default: return INVALID_ARG;
    }
}

static u32 automation_attach(LocalProxy *p, const Guid *iid, LocalResult *reply, void **out) {
    AutomationProxy *self = malloc(sizeof(*self));
    if (!self) return 0x8007000e;
    if (p->automation || !wxe_abi_lookup(&self->shape, iid, 0) ||
        reply->size != 4 + shape_bytes(&self->shape)) goto unsupported;
    const u8 *bytes = (const u8 *)&self->shape;
    for (u32 i = 0; i < reply->size - 4; ++i)
        if (bytes[i] != reply->payload[i]) goto unsupported;
    self->root = p;
    self->iid = *iid;
    self->vt = self->slots;
    self->slots[0] = automation_qi;
    self->slots[1] = automation_add;
    self->slots[2] = automation_release;
    self->slots[3] = automation_count;
    self->slots[4] = automation_info;
    self->slots[5] = automation_names;
    self->slots[6] = automation_dispatch;
    for (u32 slot = 7; slot < self->shape.slots; ++slot) {
        const WxeMethod *m = wxe_abi_method(&self->shape, slot);
        if (!m) goto unsupported;
        self->slots[slot] = automation_entries[slot][m->words];
    }
    *out = p->automation = self;
    return 0;
unsupported:
    free(self);
    return LOCAL_NO_IID;
}

static u32 proxy_item_query(LocalProxy *p, const Guid *iid, void **out) {
    AutomationProxy *self = p->automation;
    if (self && equal_id(&self->iid, iid)) {
        proxy_add(&p->base);
        *out = self;
        return 0;
    }
    LocalQuery req = {sizeof(LocalQuery)-4, LOCAL_QUERY, *iid};
    LocalResult *reply = malloc(sizeof(LocalResult) + sizeof(WxeInterface));
    if (!reply) return 0x8007000e;
    proxy_add(&p->base);
    u32 hr = automation_exchange(p, &req, reply, 4 + sizeof(WxeInterface));
    if (!hr) hr = automation_attach(p, iid, reply, out);
    free(reply);
    if (hr) proxy_release(&p->base);
    return hr;
}
