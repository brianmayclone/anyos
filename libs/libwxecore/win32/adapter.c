// SPDX-License-Identifier: MIT
// anyOS currently publishes one active IPv4 adapter. Loopback and stale
// configurations are not separate entries in GetAdaptersInfo.
#include "dispatcher.h"
#ifdef _M_IX86
#define WxeNetworkInfo(cmd, out) wxe_call(0x2ae, cmd, U(out), 0, 0)
#else
DISPATCH_IMPORT u32 WxeNetworkInfo(u32, void *);
#endif

typedef struct Address {
    struct Address *next;
    char address[16], mask[16];
    u32 context;
} Address;

typedef struct Adapter {
    struct Adapter *next;
    u32 combo;
    char name[260], description[132];
    u32 address_length;
    unsigned char mac[8];
    u32 index, type, dhcp;
    Address *current;
    Address ip, gateway, dhcp_server;
    u32 wins;
    Address primary, secondary;
    uintptr_t obtained, expires;
} Adapter;
_Static_assert(sizeof(Adapter) == (sizeof(void *) == 4 ? 640 : 704), "IP_ADAPTER_INFO");

static void ipv4(char *s, const unsigned char *bytes) {
    for (unsigned i = 0; i < 4; i++) {
        unsigned n = bytes[i];
        if (i)
            *s++ = '.';
        if (n >= 100)
            *s++ = '0' + n / 100;
        if (n >= 10)
            *s++ = '0' + n / 10 % 10;
        *s++ = '0' + n % 10;
    }
    *s = 0;
}

u32 WIN(GetAdaptersInfo, 8) GetAdaptersInfo(Adapter *out, u32 *bytes) {
    if (!bytes)
        return 87;
    u32 available = WxeNetworkInfo(5, NULL);
    if (available == UINT32_MAX)
        return 5;
    if (!available) {
        *bytes = 0;
        return 232;
    }
    unsigned char configs[8 * 128], live[24];
    unsigned count = WxeNetworkInfo(7, configs);
    if (count > 8 || WxeNetworkInfo(0, live))
        return 5;
    unsigned i = 0;
    while (i < count && configs[i * 128] == 2)
        i++;
    if (i == count) {
        *bytes = 0;
        return 232;
    }
    if (!out || *bytes < sizeof(Adapter)) {
        *bytes = sizeof(Adapter);
        return 111;
    }
    unsigned char *cfg = configs + i * 128;
    for (unsigned j = 0; j < sizeof(*out); j++)
        ((unsigned char *)out)[j] = 0;
    *bytes = sizeof(Adapter);
    out->index = i + 1;
    out->type = 6;
    out->dhcp = cfg[0] == 0;
    unsigned n = cfg[1];
    if (n > 16)
        return 13;
    for (unsigned j = 0; j < n; j++)
        out->name[j] = (char)cfg[2 + j];
    if (WxeNetworkInfo(9, out->description) > 64)
        return 5;
    out->address_length = 6;
    for (unsigned j = 0; j < 6; j++)
        out->mac[j] = live[16 + j];
    ipv4(out->ip.address, live);
    ipv4(out->ip.mask, live + 4);
    ipv4(out->gateway.address, live + 8);
    return 0;
}
