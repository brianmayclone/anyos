// SPDX-License-Identifier: MIT
// CreateSortedAddressPairs: the local address for each destination, with the
// destinations in the order of RFC 6724. WXE has IPv4 only, so a pair is made
// of IPv4-mapped addresses, and other IPv6 destinations have no source.
#include "dispatcher.h"
#include <stddef.h>
#ifdef _M_IX86
#define WxeNetworkInfo(cmd, out) wxe_call(0x2ae, cmd, U(out), 0, 0)
#else
DISPATCH_IMPORT u32 WxeNetworkInfo(u32, void *);
#endif
DISPATCH_IMPORT uintptr_t __stdcall GetProcessHeap(void);
DISPATCH_IMPORT void *__stdcall HeapAlloc(uintptr_t, u32, size_t);
DISPATCH_IMPORT int __stdcall HeapFree(uintptr_t, u32, void *);

typedef struct {
    u16 family, port;
    u32 flow;
    unsigned char address[16];
    u32 scope;
} Address6;
_Static_assert(sizeof(Address6) == 28, "SOCKADDR_IN6");
typedef struct { Address6 *source, *destination; } AddressPair;
enum { INET6 = 23, MOST_DESTINATIONS = 500, UNREACHABLE = 4 };

static int is_ipv4(const unsigned char *a) {
    for (unsigned i = 0; i < 10; ++i)
        if (a[i]) return 0;
    return a[10] == 0xff && a[11] == 0xff;
}
static int is_loopback(const unsigned char *ip) { return ip[0] == 127; }
// RFC 6724, 3.2: loopback and 169.254/16 have link-local scope.
static int is_local(const unsigned char *ip) { return is_loopback(ip) || (ip[0] == 169 && ip[1] == 254); }

// Smaller is better: rule 2 prefers a source of the same scope, rule 8 a
// smaller scope. Equal ranks keep the order of the caller (rule 10).
static u32 rank(const unsigned char *to, const unsigned char *live, int has_live) {
    if (!is_ipv4(to)) return UNREACHABLE;
    to += 12;
    if (is_loopback(to)) return 0;
    if (!has_live) return UNREACHABLE;
    return (is_local(to) != is_local(live) ? 2u : 0u) + (is_local(to) ? 0u : 1u);
}
static void source_address(Address6 *out, const unsigned char *to, const unsigned char *live) {
    static const unsigned char loopback[4] = {127, 0, 0, 1};
    const unsigned char *ip = is_loopback(to + 12) ? loopback : live;
    *out = (Address6){.family = INET6};
    out->address[10] = out->address[11] = 0xff;
    for (unsigned i = 0; i < 4; ++i) out->address[12 + i] = ip[i];
}

u32 WIN(CreateSortedAddressPairs, 28)
CreateSortedAddressPairs(const Address6 *sources, u32 source_count, const Address6 *to, u32 count, u32 options,
                         AddressPair **out, u32 *out_count) {
    (void)options; // Reserved
    if (sources || source_count || !to || count > MOST_DESTINATIONS || !out || !out_count) return 87;
    for (u32 i = 0; i < count; ++i)
        if (to[i].family != INET6) return 87;
    unsigned char live[24] = {0};
    int has_live = !WxeNetworkInfo(0, live) && (live[0] | live[1] | live[2] | live[3]);
    // One block, so that FreeMibTable frees the addresses, too.
    AddressPair *pairs = HeapAlloc(GetProcessHeap(), 0, (count + 1) * (sizeof *pairs + 2 * sizeof(Address6)));
    if (!pairs) return 8;
    Address6 *next = (Address6 *)(pairs + count + 1);
    u32 made = 0;
    for (u32 wanted = 0; wanted < UNREACHABLE; ++wanted)
        for (u32 i = 0; i < count; ++i) {
            if (rank(to[i].address, live, has_live) != wanted) continue;
            pairs[made].source = next++;
            pairs[made].destination = next++;
            source_address(pairs[made].source, to[i].address, live);
            *pairs[made++].destination = to[i];
        }
    *out = pairs;
    *out_count = made;
    return 0;
}

void WIN(FreeMibTable, 4) FreeMibTable(void *table) {
    if (table) HeapFree(GetProcessHeap(), 0, table);
}
