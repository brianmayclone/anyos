// SPDX-License-Identifier: MIT
// Run the WXE IP Helper code against the records supplied by SYS_NET_CONFIG.
// clang -O2 -ffunction-sections -Wl,--gc-sections adapter_host.c -o adapter-test
#include <assert.h>
#include <stdio.h>
#include <string.h>
#define __declspec(x)
#define __stdcall
#include "../../libs/libwxecore/win32/adapter.c"

static u32 hardware, count = 2;
static uint8_t configs[2][128] = {
    {2, 2, 'l', 'o', [18] = 127, [21] = 1, [22] = 255},
    {0, 4, 'e', 't', 'h', '0'}
};
u32 WxeNetworkInfo(u32 cmd, void *out) {
    switch (cmd) {
    case 5: return hardware;
    case 7: memcpy(out, configs, sizeof configs); return count;
    case 9: memcpy(out, "Ethernet", 9); return 8;
    case 0:
        assert(hardware);
        memcpy(out, (uint8_t[24]){10,0,2,15, 255,255,255,0, 10,0,2,2, 10,0,2,3, [22] = 1}, 24);
        return 0;
    default: assert(0);
    }
}

int main(void) {
    AdapterResult result;
    AdapterAddresses *a = &result.adapter;
    u32 size = 0;
    u32 status = GetAdaptersAddresses(0, 0, NULL, NULL, &size);
    printf("offline size query: %u, %u bytes\n", status, size);
    fflush(stdout);
    assert(status == 111 && size == sizeof result);
    a->index = 42;
    --size;
    assert(GetAdaptersAddresses(2, 0, NULL, &result, &size) == 111);
    assert(a->index == 42 && size == sizeof result);
    assert(!GetAdaptersAddresses(2, 0x90, NULL, &result, &size));
    assert(a->type == 24 && a->status == 1 && a->index == 1 && !strcmp(a->name, "lo"));
    assert(!a->next && !a->physical_len && !a->dns && !a->gateway && !(a->flags & 4));
    assert(a->unicast == &result.unicast && a->unicast->prefix_length == 8);
    assert(!memcmp(a->unicast->node.address, (uint8_t[16]){2,0,0,0,127,0,0,1}, 16));
    assert(a->prefix == &result.prefix && a->prefix->bits == 8);
    assert(!memcmp(a->prefix->node.address, (uint8_t[16]){2,0,0,0,127}, 16));
    uint64_t luid;
    assert(!ConvertInterfaceIndexToLuid(a->index, &luid) && luid == a->luid);
    InterfaceRow row = {.luid = luid};
    assert(!GetIfEntry2(&row) && row.type == 24 && row.index == 1 && !row.flags);
    assert(!GetAdaptersAddresses(0, 0x21, NULL, &result, &size));
    assert(!a->friendly && !a->unicast && !a->prefix);
    assert(GetAdaptersAddresses(23, 0, NULL, &result, &size) == 232);
    u32 old = 0;
    assert(GetAdaptersInfo(NULL, &old) == 232 && !old);
    IpRoute route;
    assert(GetBestRoute(0x08080808, 0, &route) == 1231);
    RouteRow way;
    InetAddress to = {.family = 2, .v4 = {8, 8, 8, 8}}, from;
    assert(GetBestRoute2(NULL, 0, NULL, &to, 0, &way, &from) == 1231);
    count = 0;
    assert(GetAdaptersAddresses(2, 0, NULL, &result, &size) == 232);
    count = UINT32_MAX;
    assert(GetAdaptersAddresses(2, 0, NULL, &result, &size) == 5);
    count = 2;
    hardware = UINT32_MAX;
    assert(GetAdaptersAddresses(2, 0, NULL, &result, &size) == 5);
    hardware = 1;
    assert(!GetAdaptersAddresses(0, 0x90, NULL, &result, &size));
    assert(a->type == 6 && a->index == 2 && !strcmp(a->name, "eth0"));
    assert(a->physical_len == 6 && a->gateway && a->dns && (a->flags & 4));
    assert(a->unicast->prefix_length == 24);
    // The router leads out, the own network is reached directly.
    luid = a->luid;
    assert(!GetBestRoute2(&luid, 0, NULL, &to, 0, &way, &from) && way.luid == luid && way.index == 2);
    assert(!way.prefix_length && !way.prefix.v4[0] && way.next.v4[0] == 10 && way.next.v4[3] == 2 && !way.metric);
    assert(from.family == 2 && from.v4[0] == 10 && from.v4[3] == 15 && way.prefix.family == 2);
    memcpy(to.v4, (uint8_t[4]){10, 0, 2, 3}, 4);
    assert(!GetBestRoute2(NULL, 2, &from, &to, 0, &way, &from) && way.prefix_length == 24 && way.metric == 256);
    assert(way.prefix.v4[2] == 2 && !way.prefix.v4[3] && !way.next.v4[0] && way.next.family == 2);
    assert(GetBestRoute2(NULL, 3, NULL, &to, 0, &way, &from) == 2 && !from.family);
    ++luid;
    assert(GetBestRoute2(&luid, 2, NULL, &to, 0, &way, &from) == 2);
    InetAddress other = {.family = 2, .v4 = {10, 0, 2, 99}};
    assert(GetBestRoute2(NULL, 0, &other, &to, 0, &way, &from) == 1231);
    RouteRow separate = way;
    assert(GetBestRoute2(NULL, 0, &other, &to, 0, &way, &other) == 1231);
    assert(!memcmp(&other, &from, sizeof from) && !memcmp(&way, &separate, sizeof way));
    InetAddress same = to;
    assert(!GetBestRoute2(NULL, 0, NULL, &to, 0, &separate, &from));
    assert(!GetBestRoute2(&separate.luid, 0, NULL, &same, 0, &separate, &same));
    assert(!memcmp(&same, &from, sizeof from) && separate.prefix_length == 24);
    separate.luid = luid; // An invalid LUID must not turn into the default interface.
    assert(GetBestRoute2(&separate.luid, 0, NULL, &to, 0, &separate, &from) == 2);
    to.v4[0] = 127;
    assert(GetBestRoute2(NULL, 0, NULL, &to, 0, &way, &from) == 1231);
    to.family = 23;
    assert(GetBestRoute2(NULL, 0, NULL, &to, 0, &way, &from) == 1231);
    to.family = 7;
    assert(GetBestRoute2(NULL, 0, NULL, &to, 0, &way, &from) == 87);
    assert(GetBestRoute2(NULL, 0, NULL, NULL, 0, &way, &from) == 87);
    puts("IP Helper OK");
}
