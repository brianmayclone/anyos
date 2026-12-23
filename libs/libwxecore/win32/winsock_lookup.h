// SPDX-License-Identifier: MIT
// WSALookupService for the network location namespace. It names the network
// of the active adapter. Other namespaces have no provider.
typedef struct {
    unsigned size;
    Unit *name;
    void *class_id, *version;
    Unit *comment;
    unsigned space;
    void *provider;
    Unit *context;
    unsigned protocol_count;
    void *protocols;
    Unit *query;
    unsigned address_count;
    void *addresses;
    unsigned output_flags;
    void *blob;
} QuerySet;
_Static_assert(sizeof(QuerySet) == 120, "WSAQUERYSETW");
IMPORT unsigned WxeNetworkInfo(unsigned, void *);

enum { NS_NLA = 15, LUP_RETURN_NAME = 0x10, LOOKUPS = 32, WSA_E_NO_MORE = 10110, WSASERVICE_NOT_FOUND = 10108 };
#define LOOKUP_TAG ((uintptr_t)0x5b00000000)
static struct { uintptr_t handle; unsigned done; } lookups[LOOKUPS];
static unsigned lookup_lock, lookup_generation;
static void lookup_enter(void) { while (__atomic_exchange_n(&lookup_lock, 1, __ATOMIC_ACQUIRE)) __builtin_ia32_pause(); }
static void lookup_leave(void) { __atomic_store_n(&lookup_lock, 0, __ATOMIC_RELEASE); }

int WSALookupServiceBeginW(const QuerySet *query, unsigned flags, uintptr_t *out) {
    (void)flags;
    uint8_t live[24];
    if (!__atomic_load_n(&references, __ATOMIC_RELAXED)) return socket_error(WSANOTINITIALISED);
    if (!query || !out) return socket_error(WSAEFAULT);
    if (query->size != sizeof *query) return socket_error(WSAEINVAL);
    // Bytes 0 to 3 hold the address, byte 22 the link.
    if (query->space != NS_NLA || WxeNetworkInfo(0, live) || !live[22] || !(live[0] | live[1] | live[2] | live[3]))
        return socket_error(WSASERVICE_NOT_FOUND);
    lookup_enter();
    for (unsigned i = 0; i < LOOKUPS; ++i) {
        if (lookups[i].handle) continue;
        *out = lookups[i].handle = LOOKUP_TAG | (++lookup_generation & 0xffffff) << 5 | i;
        lookups[i].done = 0;
        lookup_leave();
        return 0;
    }
    lookup_leave();
    return socket_error(NO_MEMORY);
}
int WSALookupServiceNextW(uintptr_t handle, unsigned flags, unsigned *bytes, QuerySet *out) {
    static const Unit name[] = L"Network";
    if (!bytes) return socket_error(WSAEFAULT);
    unsigned slot = handle % LOOKUPS, need = sizeof *out + sizeof name, error = 0;
    lookup_enter();
    if (!handle || lookups[slot].handle != handle) error = 6; // WSA_INVALID_HANDLE
    else if (lookups[slot].done) error = WSA_E_NO_MORE;
    else if (!out || *bytes < need) {
        *bytes = need;
        error = WSAEFAULT;
    } else lookups[slot].done = 1;
    lookup_leave();
    if (error) return socket_error(error);
    *out = (QuerySet){.size = sizeof *out, .space = NS_NLA};
    if (flags & LUP_RETURN_NAME) {
        out->name = (Unit *)(out + 1);
        for (unsigned i = 0; i < sizeof name / sizeof *name; ++i) out->name[i] = name[i];
    }
    return 0;
}
int WSALookupServiceEnd(uintptr_t handle) {
    unsigned slot = handle % LOOKUPS;
    lookup_enter();
    int valid = handle && lookups[slot].handle == handle;
    if (valid) lookups[slot].handle = 0;
    lookup_leave();
    return valid ? 0 : socket_error(6);
}
