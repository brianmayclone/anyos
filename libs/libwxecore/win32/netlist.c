// SPDX-License-Identifier: MIT
// Network List Manager (CLSID_NetworkListManager) and the WinINet
// connection state. WXE sees one adapter; its network is reported as
// connected to the Internet when it has an address, a gateway and a name
// server. No host outside of the machine is contacted to find out.
#include "dispatcher.h"
extern void *malloc(size_t);
extern void free(void *);
#ifndef _M_IX86
#undef WIN
#define WIN(name, bytes) __declspec(dllexport)
#endif
u32 wxe_network_state(u32 values[4], uint16_t *name);
int wxe_network_guid(void *out);

enum { POINTER = 0x80004003u, INVALID = 0x80070057u, UNSUPPORTED = 0x80004001u, NO_INTERFACE = 0x80004002u,
       OOM = 0x8007000eu, NO_AGGREGATION = 0x80040110u, NO_CONNECTION = 0x80040200u,
       NO_CONNECTION_POINT = 0x80040200u, ADVISE_LIMIT = 0x80040201u, NOT_FOUND = 0x80070490u };
typedef struct { u32 a; u16 b, c; uint8_t d[8]; } Guid;
#define COM_ID(n) {n, 0, 0, {0xc0, 0, 0, 0, 0, 0, 0, 0x46}}
#define NLM_ID(n) {n, 0x570f, 0x4a9b, {0x8d, 0x69, 0x19, 0x9f, 0xdb, 0xa5, 0x72, 0x3b}}
static const Guid unknown = COM_ID(0), class_factory = COM_ID(1), dispatch = COM_ID(0x20400);
static const Guid container = {0xb196b284, 0xbab4, 0x101a, {0xb6, 0x9c, 0, 0xaa, 0, 0x34, 0x1d, 7}};
static const Guid point = {0xb196b286, 0xbab4, 0x101a, {0xb6, 0x9c, 0, 0xaa, 0, 0x34, 0x1d, 7}};
static const Guid list_id = NLM_ID(0xdcb00000), list_events = NLM_ID(0xdcb00001), cost_id = NLM_ID(0xdcb00008),
                  cost_events = NLM_ID(0xdcb00009), class_id = NLM_ID(0xdcb00c01);

static int same(const void *a, const Guid *b) { return !__builtin_memcmp(a, b, sizeof *b); }
int wxe_netlist_class(const void *id) { return same(id, &class_id); }

typedef struct { const void *const *v; } Sink;
static void drop(Sink *s) { ((u32(__stdcall *)(void *))s->v[2])(s); }
typedef struct List List;
typedef struct { const void *const *v; List *owner; } Face;
enum { LIST, COST, CONTAINER, POINT, COST_POINT, FACES, SINKS = 8 };
struct List {
    Face face[FACES];
    u32 refs;
    // Subscribers are held until Unadvise or the last release.
    void *sinks[2][SINKS];
};
static const void *const *const tables[FACES];

static u32 __stdcall add_ref(Face *f) { return __atomic_add_fetch(&f->owner->refs, 1, __ATOMIC_RELAXED); }
static u32 __stdcall release(Face *f) {
    List *l = f->owner;
    u32 n = __atomic_sub_fetch(&l->refs, 1, __ATOMIC_ACQ_REL);
    if (n) return n;
    for (unsigned i = 0; i < 2 * SINKS; ++i) {
        Sink *s = l->sinks[0][i];
        if (s) drop(s);
    }
    free(l);
    return 0;
}
static u32 __stdcall query(Face *f, const Guid *iid, void **out) {
    if (!out) return POINTER;
    *out = NULL;
    if (!iid) return INVALID;
    unsigned i = f - f->owner->face;
    if (i >= POINT) {
        if (!same(iid, &unknown) && !same(iid, &point)) return NO_INTERFACE;
    } else if (same(iid, &unknown) || same(iid, &dispatch) || same(iid, &list_id)) i = LIST;
    else if (same(iid, &cost_id)) i = COST;
    else if (same(iid, &container)) i = CONTAINER;
    else return NO_INTERFACE;
    *out = &f->owner->face[i];
    add_ref(f);
    return 0;
}

// NLM_CONNECTIVITY: IPv4 subnet 0x10, local network 0x20, Internet 0x40.
static u32 connectivity(void) {
    u32 state[4];
    if (wxe_network_state(state, NULL) || !state[2] || !state[0]) return 0;
    return state[1] ? state[3] ? 0x40 : 0x20 : 0x10;
}
static u32 __stdcall get_connectivity(Face *f, u32 *out) {
    (void)f;
    if (!out) return POINTER;
    *out = connectivity();
    return 0;
}
static u32 __stdcall is_internet(Face *f, short *out) {
    (void)f;
    if (!out) return POINTER;
    *out = connectivity() == 0x40 ? -1 : 0;
    return 0;
}
static u32 __stdcall is_connected(Face *f, short *out) {
    (void)f;
    if (!out) return POINTER;
    *out = connectivity() ? -1 : 0;
    return 0;
}
// Automation clients can call neither late bound nor through type information.
static u32 __stdcall type_count(Face *f, u32 *out) {
    (void)f;
    if (!out) return POINTER;
    *out = 0;
    return 0;
}
static u32 __stdcall type_info(Face *f, u32 index, u32 locale, void **out) {
    (void)f, (void)index, (void)locale;
    if (!out) return POINTER;
    *out = NULL;
    return UNSUPPORTED;
}
static u32 __stdcall names(Face *f, const void *iid, void *list, u32 count, u32 locale, void *ids) {
    (void)f, (void)iid, (void)list, (void)count, (void)locale, (void)ids;
    return UNSUPPORTED;
}
static u32 __stdcall invoke(Face *f, u32 id, const void *iid, u32 locale, u32 flags, void *args, void *result,
                            void *error, void *index) {
    (void)f, (void)id, (void)iid, (void)locale, (void)flags, (void)args, (void)result, (void)error, (void)index;
    return UNSUPPORTED;
}
// Network objects (names, categories) are not available.
static u32 __stdcall networks(Face *f, u32 flags, void **out) {
    (void)f, (void)flags;
    if (!out) return POINTER;
    *out = NULL;
    return UNSUPPORTED;
}
static u32 __stdcall connections(Face *f, void **out) { return networks(f, 0, out); }
static u32 __stdcall by_id(Face *f, Guid id, void **out) {
    (void)f, (void)id;
    if (!out) return POINTER;
    *out = NULL;
    return NOT_FOUND;
}
static u32 __stdcall simulate(Face *f, const void *info) { return (void)f, (void)info, UNSUPPORTED; }
static u32 __stdcall simulate_end(Face *f) { return (void)f, 0; }

// NLM_CONNECTION_COST_UNRESTRICTED. A destination has the same single route.
static u32 __stdcall get_cost(Face *f, u32 *out, const void *address) {
    (void)f, (void)address;
    if (!out) return POINTER;
    *out = connectivity() ? 1 : 0;
    return 0;
}
typedef struct {
    Guid interface;
    u32 usage;
    int64_t synced __attribute__((packed, aligned(4)));
    u32 limit, in, out;
    int64_t next __attribute__((packed, aligned(4)));
    u32 transfer, reserved;
} DataPlan;
_Static_assert(sizeof(DataPlan) == 56, "NLM_DATAPLAN_STATUS");
static u32 __stdcall get_plan(Face *f, DataPlan *out, const void *address) {
    (void)f, (void)address;
    if (!out) return POINTER;
    for (unsigned i = 0; i < sizeof *out; ++i) ((volatile uint8_t *)out)[i] = 0;
    wxe_network_guid(&out->interface);
    out->usage = out->limit = out->in = out->out = out->transfer = UINT32_MAX; // unknown
    return 0;
}
static u32 __stdcall destinations(Face *f, u32 count, const void *list, short append) {
    (void)f, (void)append;
    return count && !list ? POINTER : 0;
}

static u32 __stdcall enum_points(Face *f, void **out) { return networks(f, 0, out); }
static u32 __stdcall find_point(Face *f, const Guid *iid, void **out) {
    if (!out) return POINTER;
    *out = NULL;
    if (!iid) return POINTER;
    int cost = same(iid, &cost_events);
    if (!cost && !same(iid, &list_events)) return NO_CONNECTION_POINT;
    *out = &f->owner->face[POINT + cost];
    add_ref(f);
    return 0;
}
static u32 __stdcall point_interface(Face *f, Guid *out) {
    if (!out) return POINTER;
    *out = f == &f->owner->face[POINT] ? list_events : cost_events;
    return 0;
}
static u32 __stdcall point_container(Face *f, void **out) {
    if (!out) return POINTER;
    *out = &f->owner->face[CONTAINER];
    add_ref(f);
    return 0;
}
// Subscriptions are accepted. Changes are visible to the next query; WXE does
// not raise ConnectivityChanged yet.
static u32 __stdcall advise(Face *f, Sink *sink, u32 *cookie) {
    if (!cookie || !sink) return POINTER;
    *cookie = 0;
    List *l = f->owner;
    int kind = f - l->face - POINT;
    void *target = NULL;
    u32 hr = ((u32(__stdcall *)(void *, const Guid *, void **))sink->v[0])(sink, kind ? &cost_events : &list_events,
                                                                         &target);
    if (hr || !target) return 0x80040202u; // CONNECT_E_CANNOTCONNECT
    for (u32 i = 0; i < SINKS; ++i) {
        void *empty = NULL;
        if (__atomic_compare_exchange_n(&l->sinks[kind][i], &empty, target, 0, __ATOMIC_ACQ_REL, __ATOMIC_RELAXED)) {
            *cookie = i + 1;
            return 0;
        }
    }
    drop(target);
    return ADVISE_LIMIT;
}
static u32 __stdcall unadvise(Face *f, u32 cookie) {
    List *l = f->owner;
    if (!cookie || cookie > SINKS) return NO_CONNECTION;
    Sink *s = __atomic_exchange_n(&l->sinks[f - l->face - POINT][cookie - 1], NULL, __ATOMIC_ACQ_REL);
    if (!s) return NO_CONNECTION;
    drop(s);
    return 0;
}
static u32 __stdcall enum_sinks(Face *f, void **out) { return networks(f, 0, out); }

static const void *const list_table[] = {
    query, add_ref, release, type_count, type_info, names, invoke, networks, by_id, connections, by_id,
    is_internet, is_connected, get_connectivity, simulate, simulate_end};
static const void *const cost_table[] = {query, add_ref, release, get_cost, get_plan, destinations};
static const void *const container_table[] = {query, add_ref, release, enum_points, find_point};
static const void *const point_table[] = {query,  add_ref,  release,   point_interface, point_container,
                                          advise, unadvise, enum_sinks};
static const void *const *const tables[FACES] = {list_table, cost_table, container_table, point_table, point_table};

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
    List *l = malloc(sizeof *l);
    if (!l) return OOM;
    for (unsigned i = 0; i < FACES; ++i) l->face[i] = (Face){tables[i], l};
    for (unsigned i = 0; i < 2 * SINKS; ++i) l->sinks[i / SINKS][i % SINKS] = NULL;
    l->refs = 1;
    u32 hr = query(&l->face[LIST], iid, out);
    release(&l->face[LIST]);
    return hr;
}
static u32 __stdcall factory_lock(void *o, int lock) { return (void)o, (void)lock, 0; }
static const void *const factory_table[] = {factory_query, factory_ref, factory_ref, factory_create, factory_lock};
u32 wxe_netlist_factory(const void *iid, void **out) {
    static const void *const *factory = factory_table;
    return factory_query(&factory, iid, out);
}

// INTERNET_CONNECTION_LAN 2, INTERNET_CONNECTION_OFFLINE 0x20.
int WIN(InternetGetConnectedState, 8) InternetGetConnectedState(u32 *flags, u32 reserved) {
    int up = !reserved && connectivity() >= 0x20;
    if (flags) *flags = up ? 2 : 0x20;
    if (!up) SetLastError(reserved ? 87 : 2250); // ERROR_NOT_CONNECTED
    return up;
}
u32 WIN(InternetAttemptConnect, 4) InternetAttemptConnect(u32 reserved) {
    return InternetGetConnectedState(NULL, reserved) ? 0 : reserved ? 87 : 2250;
}
// Answered from the state of the network; no packet is sent to the address.
int WIN(InternetCheckConnectionW, 12) InternetCheckConnectionW(const u16 *url, u32 flags, u32 reserved) {
    (void)url, (void)flags;
    return InternetGetConnectedState(NULL, reserved);
}
int WIN(InternetCheckConnectionA, 12) InternetCheckConnectionA(const char *url, u32 flags, u32 reserved) {
    (void)url, (void)flags;
    return InternetGetConnectedState(NULL, reserved);
}
