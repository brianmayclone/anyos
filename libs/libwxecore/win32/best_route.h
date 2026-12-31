// SPDX-License-Identifier: MIT
// GetBestRoute2: over which interface and router a destination is reached.
// Included by adapter.c, for both widths. c-ares, and so every program with
// Node.js, sorts its name servers by the metric. There is no IPv6 route.
#pragma once
typedef struct { _Alignas(4) uint16_t family; uint16_t port; uint8_t v4[4], rest[20]; } InetAddress;
typedef struct {
    uint64_t luid;
    u32 index;
    InetAddress prefix;
    uint8_t prefix_length;
    InetAddress next;
    uint8_t site_length;
    u32 valid, preferred, metric, protocol;
    uint8_t loopback, autoconfigured, publish, immortal;
    u32 age, origin;
} RouteRow;
_Static_assert(sizeof(InetAddress) == 28 && sizeof(RouteRow) == 104 && offsetof(RouteRow, prefix) == 12 &&
               offsetof(RouteRow, next) == 44 && offsetof(RouteRow, metric) == 84, "MIB_IPFORWARD_ROW2");

u32 WIN(GetBestRoute2, 28) GetBestRoute2(const uint64_t *luid, u32 index, const InetAddress *source,
                                         const InetAddress *dest, u32 sort, RouteRow *route, InetAddress *best) {
    enum { INET = 2, INET6 = 23, UNREACHABLE = 1231 };
    (void)sort; // One address is always in order.
    if (!dest || !route || !best || (dest->family != INET && dest->family != INET6) ||
        (source && source->family && source->family != dest->family)) return 87;
    // Callers can reuse an input address or the interface ID as output.
    const uint64_t requested = luid ? *luid : 0;
    const uint16_t family = dest->family;
    uint8_t src[4], dst[4];
    for (unsigned i = 0; i < 4; ++i) {
        src[i] = source ? source->v4[i] : 0;
        dst[i] = dest->v4[i];
    }
    for (unsigned i = 0; i < sizeof *route; ++i) ((volatile uint8_t *)route)[i] = 0;
    for (unsigned i = 0; i < sizeof *best; ++i) ((volatile uint8_t *)best)[i] = 0;
    Adapter info;
    unsigned char live[24];
    u32 error = interface_info(&info, live);
    if (error) return error == 2 ? UNREACHABLE : error;
    if (requested ? requested != interface_luid(&info) : index && index != info.index) return 2;
    if (family == INET6 || !nonzero_ip(live)) return UNREACHABLE;
    int direct = 1, own = 1, any = 1;
    unsigned bits = 0;
    for (unsigned i = 0; i < 4; ++i) {
        if ((dst[i] ^ live[i]) & live[i + 4]) direct = 0;
        if (src[i] != live[i]) own = 0;
        if (src[i]) any = 0;
        for (unsigned mask = 128; mask; mask >>= 1) bits += (live[i + 4] & mask) != 0;
    }
    // Packets to this computer itself never take the network adapter.
    if (dst[0] == 127 && info.type != SOFTWARE_LOOPBACK) return UNREACHABLE;
    if ((!direct && !nonzero_ip(live + 8)) || (!own && !any)) return UNREACHABLE;
    route->luid = interface_luid(&info);
    route->index = info.index;
    route->prefix.family = route->next.family = best->family = INET;
    for (unsigned i = 0; i < 4; ++i) {
        best->v4[i] = live[i];
        if (direct) route->prefix.v4[i] = live[i] & live[i + 4];
        else route->next.v4[i] = live[8 + i]; // stays zero without a router
    }
    route->prefix_length = direct ? bits : 0;
    route->valid = route->preferred = UINT32_MAX;
    route->metric = direct ? 256 : 0; // as Windows sets them up
    route->protocol = direct ? 2 : 3; // local or by management
    route->loopback = info.type == SOFTWARE_LOOPBACK;
    route->immortal = 1;
    route->origin = !direct && info.dhcp ? 2 : 0;
    return 0;
}
