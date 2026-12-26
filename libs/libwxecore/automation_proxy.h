// SPDX-License-Identifier: MIT
// PE32 early binding for dual interfaces. Never transfer server pointers.
// Only local metadata selects the caller's stack layout and server method.
#pragma once
#include "automation_server.h"

typedef struct {
    void **vt;
    LocalProxy *root;
    Guid iid;
    WxeInterface shape;
    void *slots[WXE_ABI_MAX_SLOTS];
} AutomationProxy;

enum { LOCAL_CALLBACK = 3 };
int wxe_pump_activation(void);
static u32 sta_call(AutomationProxy *, u32, const u32 *);
static u32 automation_exchange(LocalProxy *p, LocalQuery *req, LocalResult *reply, u32 capacity) {
    u32 ticket = p->ticket;
    u32 hr = local_call(13, U(req), ticket);
    if (hr) return hr;
    u32 start = GetTickCount(), limit = 30000;
    do {
        u32 seen = news_number();
        reply->size = capacity;
        hr = local_call(16, U(reply), ticket);
        if (!hr) return reply->size >= 4 ? reply->status : 0x8001000f;
        if (hr != 0x8000000a) break;
        int served = wxe_pump_activation();
        // Interactive methods can outlive the dispatch timeout. Extend
        // only after the server has actually taken this invocation.
        u32 elapsed = GetTickCount() - start;
        if (elapsed >= limit) {
            if (limit != 30000 || (req->operation != LOCAL_INVOKE && req->operation != LOCAL_CALLBACK &&
                                    req->operation != LOCAL_DISPATCH) ||
                local_call(17, ticket, 0) != 0)
                break;
            limit = 30u * 60u * 1000u;
        }
        if (!served) news_wait(seen, 0, NULL, NEWS_ANSWER);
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
// One late-bound call. The reply is parsed from the same allocation.
static LocalQuery *late_request(AutomationProxy *self, u32 operation, LateBuffer *b) {
    LocalQuery *req = malloc(LOCAL_CAP + 4);
    if (!req) return NULL;
    req->operation = operation;
    req->iid = self->iid;
    *b = (LateBuffer){req->payload, (u8 *)req + LOCAL_CAP + 4, 0};
    return req;
}
static u32 late_exchange(AutomationProxy *self, LocalQuery *req, LateBuffer *b) {
    if (b->error) return b->error;
    req->size = (u32)(b->at - (u8 *)req) - 4;
    LocalResult *reply = (LocalResult *)req;
    u32 hr = automation_exchange(self->root, req, reply, LOCAL_CAP);
    *b = (LateBuffer){reply->payload, (u8 *)reply + 4 + reply->size, 0};
    return hr;
}
static u32 API automation_names(AutomationProxy *self, const Guid *id, u16 **names,
                                u32 n, u32 locale, int32_t *ids) {
    (void)id;
    if (!self->root) return NOT_IMPL;
    if (!names || !ids) return BAD_PTR;
    if (!n || n > LATE_ARGS) return INVALID_ARG;
    LateBuffer b;
    LocalQuery *req = late_request(self, LOCAL_NAMES, &b);
    if (!req) return 0x8007000e;
    late_word(&b, locale);
    late_word(&b, n);
    for (u32 i = 0; i < n; ++i) {
        u32 units = 0;
        while (names[i] && units <= LATE_NAME && names[i][units]) ++units;
        if (!units || units > LATE_NAME) b.error = INVALID_ARG;
        late_word(&b, units * 2);
        if (!b.error) late_put(&b, names[i], units * 2);
    }
    automation_add(self);
    u32 hr = late_exchange(self, req, &b);
    if (!hr) {
        int32_t found[LATE_ARGS];
        hr = late_number(&b);
        late_get(&b, found, n * 4);
        if (b.error || b.at != b.end) hr = 0x8001000f;
        else for (u32 i = 0; i < n; ++i) ids[i] = found[i];
    }
    automation_release(self);
    free(req);
    return hr;
}
static u32 API automation_dispatch(AutomationProxy *self, u32 memid, const Guid *id, u32 locale,
                                   u16 flags, LateParams *args, Variant *result, LateError *ex, u32 *bad) {
    static const Guid none = {{0}};
    if (!self->root) return NOT_IMPL;
    if (id && !equal_id(id, &none)) return 0x80020001; // DISP_E_UNKNOWNINTERFACE
    if (!args) return BAD_PTR;
    if (args->count > LATE_ARGS || args->names > args->count ||
        (args->count && !args->args) || (args->names && !args->named)) return INVALID_ARG;
    LateBuffer b;
    LocalQuery *req = late_request(self, LOCAL_DISPATCH, &b);
    if (!req) return 0x8007000e;
    late_word(&b, memid);
    late_word(&b, locale);
    late_word(&b, flags);
    late_word(&b, args->count);
    late_word(&b, args->names);
    late_word(&b, result != NULL);
    late_put(&b, args->named, args->names * 4);
    for (u32 i = 0; i < args->count; ++i) late_put_variant(&b, &args->args[i]);
    automation_add(self);
    u32 hr = late_exchange(self, req, &b);
    if (!hr) {
        Variant values[LATE_ARGS], value = {0};
        u32 made = 0, index[LATE_ARGS];
        LateError error = {0};
        hr = late_number(&b);
        u32 wrong = late_number(&b);
        if (hr == 0x80020009) {
            error.code = (u16)late_number(&b);
            error.status = late_number(&b);
            error.source = late_get_text(&b);
            error.text = late_get_text(&b);
        } else if (!(hr >> 31)) {
            for (u32 i = 0; i < args->count && !b.error; ++i) {
                if (!(args->args[i].type & VT_BYREF)) continue;
                index[made] = i;
                u32 type = late_get_variant(&b, &values[made++]);
                if (type != args->args[i].type && !b.error) b.error = 0x8001000f;
            }
            if (result && !b.error && (late_get_variant(&b, &value) & VT_BYREF)) b.error = 0x8001000f;
        }
        // Change nothing of the caller before the whole reply is checked.
        if (b.error || b.at != b.end) {
            hr = b.error ? b.error : 0x8001000f;
        } else {
            for (u32 i = 0; i < made; ++i) late_commit(&args->args[index[i]], &values[i]);
            if (result && !(hr >> 31)) {
                *result = value;
                value.type = VT_EMPTY;
            }
            if (bad) *bad = wrong;
            if (ex && hr == 0x80020009) {
                *ex = error;
                error.source = error.text = NULL;
            }
        }
        SysFreeString(error.source);
        SysFreeString(error.text);
        VariantClear(&value);
        while (made) VariantClear(&values[--made]);
    }
    automation_release(self);
    free(req);
    return hr;
}

// Single typed callback per invocation. The ordinary wire format continues
// to require null for interface words. A separate trailer names a broker
// ticket and parameter index, never an address or a peer-supplied vtable.
typedef struct { u32 ticket, index; } CallbackRef;
static u32 offer_callback(AutomationProxy *, u32, u32, Object *, u32 *);
static void finish_callback(u32);

static __declspec(noinline) u32 automation_call(AutomationProxy *self, u32 slot, const u32 *args) {
    if (!self->root) return sta_call(self, slot, args);
    const WxeMethod *method = wxe_abi_method(&self->shape, slot);
    if (!method) return INVALID_ARG;
    // op 13 copies the request before op 16 uses the same buffer for the reply.
    LocalQuery *req = malloc(LOCAL_CAP + 4);
    if (!req) return 0x8007000e;
    req->operation = LOCAL_INVOKE;
    req->iid = self->iid;
    u32 length = LOCAL_CAP + 4 - sizeof(*req);
    CallbackRef ref = {0};
    u32 values[WXE_ABI_MAX_ARGS];
    u32 hr = 0;
    automation_add(self);
    for (u32 i = 0; i < method->count; ++i) {
        values[i] = args[i];
        if (method->args[i].vt != 29 || !args[i]) continue;
        if (ref.ticket) { hr = NOT_IMPL; goto done; }
        ref.index = i;
        hr = offer_callback(self, slot, i, PTR(args[i]), &ref.ticket);
        if (hr) goto done;
        values[i] = 0;
        req->operation = LOCAL_CALLBACK;
        length -= sizeof ref;
    }
    hr = wxe_wire_encode_request(method, values, req->payload, &length);
    if (!hr) {
        if (ref.ticket) {
            __builtin_memcpy(req->payload + length, &ref, sizeof ref);
            length += sizeof ref;
        }
        req->size = sizeof(*req) - 4 + length;
        LocalResult *reply = (LocalResult *)req;
        hr = automation_exchange(self->root, req, reply, LOCAL_CAP);
        if (!hr) {
            u32 status;
            hr = wxe_wire_decode_reply(method, reply->payload, reply->size - 4, args, &status);
            if (!hr) hr = status;
        }
    }
done:
    if (ref.ticket) finish_callback(ref.ticket);
    automation_release(self);
    free(req);
    return hr;
}

// Statically typed stdcall entrypoints keep stack cleanup correct without
// executable memory, writable code or a stack-fixup trampoline.
#define AUTOMATION_SLOTS(F) \
    F(3) F(4) F(5) F(6) F(7) F(8) F(9) F(10) F(11) F(12) F(13) F(14) F(15) F(16) F(17) F(18) \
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

static u32 automation_attach(LocalProxy *p, const Guid *iid, LocalResult *reply, void **out, const WxeInterface *expected) {
    AutomationProxy *self = malloc(sizeof(*self));
    if (!self) return 0x8007000e;
    if (expected) self->shape = *expected;
    if (p->automation || (!expected && !late_shape(&self->shape, iid) && !wxe_abi_lookup(&self->shape, iid, 0)) ||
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

static u32 proxy_bound_query(LocalProxy *p, const Guid *iid, void **out, const WxeInterface *expected) {
    AutomationProxy *self = p->automation;
    // A bound dual interface is the object's IDispatch as well.
    if (self && (equal_id(&self->iid, iid) || equal_id(iid, &late_dispatch))) {
        proxy_add(&p->base);
        *out = self;
        return 0;
    }
    LocalQuery req = {sizeof(LocalQuery)-4, LOCAL_QUERY, *iid};
    LocalResult *reply = malloc(sizeof(LocalResult) + sizeof(WxeInterface));
    if (!reply) return 0x8007000e;
    proxy_add(&p->base);
    u32 hr = automation_exchange(p, &req, reply, 4 + sizeof(WxeInterface));
    if (!hr) hr = automation_attach(p, iid, reply, out, expected);
    free(reply);
    if (hr) proxy_release(&p->base);
    return hr;
}

static u32 proxy_item_query(LocalProxy *p, const Guid *iid, void **out) {
    return proxy_bound_query(p, iid, out, NULL);
}
