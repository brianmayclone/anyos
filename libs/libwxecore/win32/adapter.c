// SPDX-License-Identifier: MIT
// IP Helper exposes the active IPv4 adapter, or the configured loopback
// interface when offline. GetAdaptersInfo and connectivity queries stay
// limited to hardware.
#include "dispatcher.h"
#include <stddef.h>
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

static u32 adapter_info(Adapter *out, u32 *bytes, unsigned char live[24]) {
    if (!bytes)
        return 87;
    u32 available = WxeNetworkInfo(5, NULL);
    if (available == UINT32_MAX)
        return 5;
    if (!available) {
        *bytes = 0;
        return 232;
    }
    unsigned char configs[8 * 128];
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

// SYS_NET_CONFIG command 5 counts hardware only. Command 7 also describes
// the local link, including on an isolated network stack.
enum { SOFTWARE_LOOPBACK = 24 };
static u32 address_info(Adapter *out, uint8_t live[24]) {
    u32 bytes = sizeof *out;
    u32 error = adapter_info(out, &bytes, live);
    if (error != 232) return error;
    uint8_t configs[8][128];
    u32 count = WxeNetworkInfo(7, configs);
    if (count > 8) return 5;
    for (u32 i = 0; i < count; ++i) {
        const uint8_t *cfg = configs[i];
        if (cfg[0] != 2 || cfg[18] != 127) continue;
        if (!cfg[1] || cfg[1] > 16) return 13;
        for (size_t j = 0; j < sizeof *out; ++j) ((uint8_t *)out)[j] = 0;
        out->index = i + 1;
        out->type = SOFTWARE_LOOPBACK;
        for (unsigned j = 0; j < cfg[1]; ++j) out->name[j] = (char)cfg[2 + j];
        __builtin_memcpy(out->description, "Loopback", sizeof "Loopback");
        // Only address and netmask. No router, name server or MAC.
        for (unsigned j = 0; j < 24; ++j) live[j] = j < 8 ? cfg[18 + j] : 0;
        live[22] = 1;
        return 0;
    }
    return 232;
}

// An interface has three names: its index, a LUID (type and number) and a
// GUID. WXE derives the GUID from the index, so that it stays the same.
typedef struct { u32 a; uint16_t b, c; uint8_t d[8]; } InterfaceGuid;
typedef struct {
    uint64_t luid;
    u32 index;
    InterfaceGuid guid;
    uint16_t alias[257], description[257];
    u32 address_length;
    uint8_t address[32], permanent[32];
    u32 mtu, type, tunnel, media, physical_medium, access, direction;
    uint8_t flags;
    u32 status, admin, connected;
    InterfaceGuid network;
    u32 connection;
    uint64_t send_speed, receive_speed, counters[18];
} InterfaceRow;
_Static_assert(sizeof(InterfaceRow) == 1352 && offsetof(InterfaceRow, media) == 1136, "MIB_IF_ROW2");

static InterfaceGuid interface_guid(u32 index) {
    return (InterfaceGuid){0x57584500u + index, 0x6e65, 0x4c01, {0x9a, 0x6f, 'a', 'n', 'y', 'O', 'S', 0}};
}
static uint64_t interface_luid(const Adapter *a) {
    return ((uint64_t)a->type << 48) | ((uint64_t)a->index << 24);
}
static u32 interface_info(Adapter *info, unsigned char live[24]) {
    u32 error = address_info(info, live);
    return error == 232 ? 2 : error; // no adapter: ERROR_FILE_NOT_FOUND
}
int wxe_network_guid(void *out) {
    Adapter info;
    unsigned char live[24];
    u32 bytes = sizeof info;
    if (adapter_info(&info, &bytes, live)) return 0;
    *(InterfaceGuid *)out = interface_guid(info.index);
    return 1;
}
u32 WIN(ConvertInterfaceGuidToLuid, 8) ConvertInterfaceGuidToLuid(const InterfaceGuid *guid, uint64_t *luid) {
    Adapter info;
    unsigned char live[24];
    if (!guid || !luid) return 87;
    *luid = 0;
    u32 error = interface_info(&info, live);
    if (error) return error == 2 ? 87 : error;
    InterfaceGuid own = interface_guid(info.index);
    if (__builtin_memcmp(guid, &own, sizeof own)) return 87;
    *luid = interface_luid(&info);
    return 0;
}
u32 WIN(ConvertInterfaceLuidToGuid, 8) ConvertInterfaceLuidToGuid(const uint64_t *luid, InterfaceGuid *guid) {
    Adapter info;
    unsigned char live[24];
    if (!guid || !luid) return 87;
    u32 error = interface_info(&info, live);
    if (error) return error == 2 ? 87 : error;
    if (*luid != interface_luid(&info)) return 87;
    *guid = interface_guid(info.index);
    return 0;
}
u32 WIN(ConvertInterfaceIndexToLuid, 8) ConvertInterfaceIndexToLuid(u32 index, uint64_t *luid) {
    Adapter info;
    unsigned char live[24];
    if (!luid) return 87;
    *luid = 0;
    u32 error = interface_info(&info, live);
    if (error || index != info.index) return error ? error : 2;
    *luid = interface_luid(&info);
    return 0;
}
u32 WIN(ConvertInterfaceLuidToIndex, 8) ConvertInterfaceLuidToIndex(const uint64_t *luid, u32 *index) {
    Adapter info;
    unsigned char live[24];
    if (!luid || !index) return 87;
    *index = 0;
    u32 error = interface_info(&info, live);
    if (error || *luid != interface_luid(&info)) return error == 2 || !error ? 87 : error;
    *index = info.index;
    return 0;
}
// The caller names the interface by LUID or, with a zero LUID, by index.
// Traffic counters stay zero.
u32 WIN(GetIfEntry2, 4) GetIfEntry2(InterfaceRow *row) {
    Adapter info;
    unsigned char live[24];
    if (!row || (!row->luid && !row->index)) return 87;
    u32 error = interface_info(&info, live);
    if (error) return error;
    if (row->luid ? row->luid != interface_luid(&info) : row->index != info.index) return 2;
    for (unsigned i = 0; i < sizeof *row; ++i) ((volatile uint8_t *)row)[i] = 0;
    row->luid = interface_luid(&info);
    row->index = info.index;
    row->guid = row->network = interface_guid(info.index);
    for (unsigned i = 0; i < 256 && info.name[i]; ++i) row->alias[i] = (uint8_t)info.name[i];
    for (unsigned i = 0; i < 131 && info.description[i]; ++i) row->description[i] = (uint8_t)info.description[i];
    row->address_length = info.address_length;
    for (unsigned i = 0; i < info.address_length && i < 8; ++i) row->address[i] = row->permanent[i] = info.mac[i];
    row->mtu = 1500;
    row->type = info.type;
    if (info.type == SOFTWARE_LOOPBACK) {
        row->media = 17; // NdisMediumLoopback
        row->access = 1; // loopback
    } else {
        row->physical_medium = 14; // NdisPhysicalMedium802_3, media type 802.3
        row->access = 2;           // broadcast
        row->flags = 0x05;         // hardware interface with a connector
    }
    row->status = row->connected = live[22] ? 1 : 2;
    row->admin = 1;
    row->connection = 1; // dedicated
    row->send_speed = row->receive_speed = UINT64_MAX; // unknown
    return 0;
}

#include "interface_table.h"

// WinRT uses the same capability-checked interface inventory as IP Helper.
// Changes in link, IPv4 address or gateway are observable without probing
// external hosts. A configured route does not establish Internet access.
// values: address, gateway, link, name server.
u32 wxe_network_state(u32 values[4], uint16_t *name) {
    unsigned char live[24];
    values[0] = values[1] = values[2] = values[3] = 0;
    if (name) {
        Adapter info;
        u32 bytes = sizeof info;
        u32 error = adapter_info(&info, &bytes, live);
        if (error == 232) return 0;
        if (error) return error;
        for (unsigned i = 0; i <= 16; ++i) name[i] = (uint8_t)info.name[i];
    } else if (WxeNetworkInfo(0, live)) return 5;
    for (unsigned i = 0; i < 4; ++i) {
        values[0] |= (u32)live[i] << (8 * i);
        values[1] |= (u32)live[i + 8] << (8 * i);
        values[3] |= (u32)live[i + 12] << (8 * i);
    }
    values[2] = live[22];
    return 0;
}

// RASCONNW is packed on a four-byte boundary even for a 64-bit HANDLE.
// The entry size distinguishes the layouts, each with more members than the
// one before. WXE has no dialer or connected RAS sessions. In particular an
// active IP adapter is not a remote access connection.
#pragma pack(push, 4)
typedef struct {
    u32 size;
    uintptr_t connection;
    uint16_t entry[257], device_type[17], device[129], phonebook[260];
    u32 subentry, guid[4], flags, luid[2], correlation[4];
} RasConnection;
#pragma pack(pop)
_Static_assert(sizeof(RasConnection) == 1380 + sizeof(uintptr_t), "RASCONNW ABI");

u32 WIN(RasEnumConnectionsW, 12) RasEnumConnectionsW(RasConnection *buffer, u32 *bytes, u32 *count) {
    if (!bytes || !count || (!buffer && *bytes)) return 87;
    if (buffer) {
        if (*bytes < sizeof(u32)) {
            *bytes = sizeof *buffer;
            return 603; // ERROR_BUFFER_TOO_SMALL
        }
        u32 size = buffer->size;
        if (size != sizeof *buffer && size != offsetof(RasConnection, correlation) &&
            size != offsetof(RasConnection, flags) && size != offsetof(RasConnection, guid) &&
            size != ((offsetof(RasConnection, phonebook) + 3) & ~3u)) return 632; // ERROR_INVALID_SIZE
        if (*bytes < size) {
            *bytes = size;
            return 603;
        }
    }
    *bytes = *count = 0;
    return 0;
}
// No connection handle can exist. INVALID_HANDLE_VALUE asks about all
// connections; without a dialer the event is never signaled.
u32 WIN(RasConnectionNotificationW, 12) RasConnectionNotificationW(uintptr_t connection, uintptr_t event, u32 flags) {
    if (connection != UINTPTR_MAX) return 6;
    return !event || !flags || (flags & ~15u) ? 87 : 0;
}
u32 WIN(RasGetConnectStatusW, 8) RasGetConnectStatusW(uintptr_t connection, void *status) {
    (void)connection;
    return status ? 6 : 87;
}

// MIB_IPADDRROW and MIB_IPFORWARDROW. Addresses keep their network order.
typedef struct { u32 address, index, mask, broadcast, reassembly; uint16_t unused, type; } IpAddressRow;
typedef struct { u32 count; IpAddressRow row[1]; } IpAddressTable;
_Static_assert(sizeof(IpAddressRow) == 24 && sizeof(IpAddressTable) == 28, "MIB_IPADDRTABLE");
u32 WIN(GetIpAddrTable, 12) GetIpAddrTable(IpAddressTable *out, u32 *bytes, int sorted) {
    (void)sorted; // One row is always in order.
    Adapter info;
    unsigned char live[24];
    if (!bytes) return 87;
    u32 error = interface_info(&info, live);
    if (error) return error == 2 ? 232 : error; // ERROR_NO_DATA
    if (!out || *bytes < sizeof *out) {
        *bytes = sizeof *out;
        return 122; // ERROR_INSUFFICIENT_BUFFER
    }
    *bytes = sizeof *out;
    *out = (IpAddressTable){.count = 1, .row = {{.index = info.index, .broadcast = 1, .reassembly = 65535,
                                                .type = (uint16_t)(info.dhcp ? 5 : 1)}}};
    __builtin_memcpy(&out->row[0].address, live, 4);
    __builtin_memcpy(&out->row[0].mask, live + 4, 4);
    return 0;
}
typedef struct { u32 dest, mask, policy, next, index, type, protocol, age, system, metric[5]; } IpRoute;
_Static_assert(sizeof(IpRoute) == 56, "MIB_IPFORWARDROW");
u32 WIN(GetBestRoute, 12) GetBestRoute(u32 dest, u32 source, IpRoute *out) {
    (void)source;
    Adapter info;
    unsigned char live[24];
    u32 ip, mask, gateway;
    if (!out) return 87;
    u32 bytes = sizeof info;
    if (adapter_info(&info, &bytes, live)) return 1231; // ERROR_NETWORK_UNREACHABLE
    __builtin_memcpy(&ip, live, 4), __builtin_memcpy(&mask, live + 4, 4), __builtin_memcpy(&gateway, live + 8, 4);
    int direct = !((dest ^ ip) & mask);
    if (!ip || (!direct && !gateway)) return 1231;
    *out = (IpRoute){.dest = direct ? ip & mask : 0, .mask = direct ? mask : 0, .next = direct ? ip : gateway,
                     .index = info.index, .type = direct ? 3 : 4, .protocol = direct ? 2 : 3,
                     .metric = {1, UINT32_MAX, UINT32_MAX, UINT32_MAX, UINT32_MAX}};
    return 0;
}

u32 WIN(GetAdaptersInfo, 8) GetAdaptersInfo(Adapter *out, u32 *bytes) {
    unsigned char live[24];
    return adapter_info(out, bytes, live);
}

// A single IP_ADAPTER_ADDRESSES_LH and its linked records share the
// caller's buffer. None of the returned pointers reference temporary data.
typedef struct {
    u32 length, flags;
    void *next;
    void *address;
    int address_length;
#ifndef _M_IX86
    u32 pad;
#endif
} IpNode;
typedef struct {
    IpNode node;
    u32 origin, suffix_origin, dad, valid, preferred, lease;
    uint8_t prefix_length;
} UnicastNode;
typedef struct { IpNode node; u32 bits; } PrefixNode;
typedef union { IpNode node; uint64_t align; } ServerNode;
typedef struct {
    u32 length, index;
    void *next;
    char *name;
    UnicastNode *unicast;
    IpNode *anycast, *multicast, *dns;
    u16 *suffix, *description, *friendly;
    uint8_t physical[8];
    u32 physical_len, flags, mtu, type, status, ipv6_index, zones[16];
    PrefixNode *prefix;
    uint64_t tx_speed, rx_speed;
    IpNode *wins, *gateway;
    u32 metric4, metric6;
    uint64_t luid;
    uint8_t remaining[sizeof(void *) == 4 ? 192 : 216];
} AdapterAddresses;
typedef struct {
    AdapterAddresses adapter;
    _Alignas(8) UnicastNode unicast;
    ServerNode dns, gateway;
    _Alignas(8) PrefixNode prefix;
    uint8_t addr[4][16];
    char name[17];
    u16 description[65], friendly[17], suffix;
} AdapterResult;
_Static_assert(sizeof(AdapterAddresses) == (sizeof(void *) == 4 ? 376 : 448) &&
               offsetof(AdapterAddresses, gateway) == (sizeof(void *) == 4 ? 164 : 208), "IP_ADAPTER_ADDRESSES_LH");
_Static_assert(sizeof(UnicastNode) == (sizeof(void *) == 4 ? 48 : 64) &&
               sizeof(PrefixNode) == (sizeof(void *) == 4 ? 24 : 40), "IPv4 address node ABI");

static int nonzero_ip(const uint8_t *ip) {
    return ip[0] | ip[1] | ip[2] | ip[3];
}
#include "best_route.h"
static void fill_node(IpNode *node, u32 length, uint8_t *addr, const uint8_t *ip) {
    node->length = length;
    node->address = addr;
    node->address_length = 16;
    addr[0] = 2; // AF_INET
    for (unsigned i = 0; i < 4; ++i) addr[i+4] = ip[i];
}

u32 WIN(GetAdaptersAddresses, 20)
GetAdaptersAddresses(u32 family, u32 flags, void *reserved, AdapterResult *out, u32 *bytes) {
    if (!bytes || reserved || (family && family != 2 && family != 23)) return 87;
    if (family == 23) return 232; // no IPv6 adapter on this bridge
    if (flags & ~0xbffu) return 50; // 0x800 skips the DNS suffix, which is empty
    Adapter info;
    uint8_t live[24];
    u32 error = address_info(&info, live);
    if (error) return error;
    if (!out || *bytes < sizeof *out) {
        *bytes = sizeof *out;
        return 111;
    }
    *bytes = sizeof *out;
    for (size_t i = 0; i < sizeof *out; ++i) ((uint8_t *)out)[i] = 0;
    AdapterAddresses *a = &out->adapter;
    a->length = sizeof *a;
    a->index = info.index;
    a->name = out->name;
    a->description = out->description;
    a->suffix = &out->suffix;
    if (!(flags & 32)) a->friendly = out->friendly;
    for (unsigned i = 0; i < 16 && info.name[i]; ++i) {
        out->name[i] = info.name[i];
        out->friendly[i] = (uint8_t)info.name[i];
    }
    for (unsigned i = 0; i < 64 && info.description[i]; ++i)
        out->description[i] = (uint8_t)info.description[i];
    a->physical_len = info.address_length;
    for (unsigned i = 0; i < a->physical_len; ++i) a->physical[i] = info.mac[i];
    a->type = info.type;
    a->status = live[22] ? 1 : 2;
    a->flags = 0x80 | (info.dhcp ? 4 : 0); // IPv4 enabled, optional DHCP
    a->luid = interface_luid(&info);
    if (nonzero_ip(live)) {
        uint8_t network[4];
        unsigned bits = 0;
        for (unsigned i = 0; i < 4; ++i) {
            network[i] = live[i] & live[i+4];
            for (unsigned mask = 128; mask; mask >>= 1)
                if (live[i+4] & mask) ++bits;
        }
        if (!(flags & 1)) {
            UnicastNode *u = a->unicast = &out->unicast;
            fill_node(&u->node, sizeof *u, out->addr[0], live);
            u->origin = u->suffix_origin = info.dhcp ? 3 : 1;
            u->dad = 4;
            u->prefix_length = bits;
        }
        if (flags & 16) {
            a->prefix = &out->prefix;
            fill_node(&out->prefix.node, sizeof out->prefix, out->addr[1], network);
            out->prefix.bits = bits;
        }
    }
    if (!(flags & 8) && nonzero_ip(live + 12)) {
        a->dns = &out->dns.node;
        fill_node(a->dns, sizeof out->dns, out->addr[2], live + 12);
    }
    if ((flags & 128) && nonzero_ip(live + 8)) {
        a->gateway = &out->gateway.node;
        fill_node(a->gateway, sizeof out->gateway, out->addr[3], live + 8);
    }
    return 0;
}

// FIXED_INFO. The lists hold the one name server of the active interface.
typedef struct {
    char host[132], domain[132];
    Address *current;
    Address servers;
    u32 node_type;
    char scope[260];
    u32 routing, proxy, dns;
} NetworkParams;
_Static_assert(sizeof(NetworkParams) == (sizeof(void *) == 4 ? 584 : 600), "FIXED_INFO");
extern int __stdcall GetComputerNameA(char *, u32 *);
u32 WIN(GetNetworkParams, 8) GetNetworkParams(NetworkParams *out, u32 *bytes) {
    unsigned char live[24];
    if (!bytes) return 87;
    if (!out || *bytes < sizeof *out) {
        *bytes = sizeof *out;
        return 111;
    }
    if (WxeNetworkInfo(0, live)) return 5;
    for (size_t i = 0; i < sizeof *out; ++i) ((volatile unsigned char *)out)[i] = 0;
    u32 size = sizeof out->host;
    if (!GetComputerNameA(out->host, &size)) out->host[0] = 0;
    out->node_type = 1; // Broadcast
    if (nonzero_ip(live + 12)) ipv4(out->servers.address, live + 12);
    *bytes = sizeof *out;
    return 0;
}

// IP_PER_ADAPTER_INFO: the name server of one interface.
typedef struct {
    u32 configured, active; // automatic private addresses, which WXE does not give
    Address *current;
    Address servers;
} PerAdapter;
_Static_assert(sizeof(PerAdapter) == (sizeof(void *) == 4 ? 52 : 64), "IP_PER_ADAPTER_INFO");
u32 WIN(GetPerAdapterInfo, 12) GetPerAdapterInfo(u32 index, PerAdapter *out, u32 *bytes) {
    Adapter info;
    unsigned char live[24];
    u32 n = sizeof info;
    if (!bytes) return 87;
    u32 error = adapter_info(&info, &n, live);
    if (error) return error;
    if (index != info.index) return 87;
    if (!out || *bytes < sizeof *out) {
        *bytes = sizeof *out;
        return 111;
    }
    *out = (PerAdapter){0};
    if (nonzero_ip(live + 12)) ipv4(out->servers.address, live + 12);
    *bytes = sizeof *out;
    return 0;
}

#ifndef _M_IX86
// Win64 DHCP client queries share the same capability checks and live
// interface as IP Helper. No persistent requests or outbound DHCPINFORM.
typedef struct {
    u32 flags, option, vendor;
    unsigned char *data;
    u32 size;
} DhcpParameter;
typedef struct {
    u32 count;
    DhcpParameter *parameters;
} DhcpArray;
_Static_assert(sizeof(DhcpParameter) == 32 && sizeof(DhcpArray) == 16, "DHCP API");
static u32 dhcp_users;

u32 WIN(DhcpCApiInitialize, 4) DhcpCApiInitialize(u32 *version) {
    if (!version)
        return 87;
    *version = 1;
    __atomic_add_fetch(&dhcp_users, 1, __ATOMIC_RELAXED);
    return 0;
}
void WIN(DhcpCApiCleanup, 0) DhcpCApiCleanup(void) {
    u32 users = __atomic_load_n(&dhcp_users, __ATOMIC_RELAXED);
    while (users && !__atomic_compare_exchange_n(&dhcp_users, &users, users - 1, 0,
                                                  __ATOMIC_RELAXED, __ATOMIC_RELAXED)) {}
}
static const unsigned char *dhcp_value(const unsigned char *live, const DhcpParameter *p) {
    if (p->vendor || p->flags)
        return NULL;
    unsigned off = p->option == 1 ? 4 : p->option == 3 ? 8 : p->option == 6 ? 12 : 0;
    if (!off || !(live[off] | live[off+1] | live[off+2] | live[off+3]))
        return NULL;
    return live + off;
}
u32 WIN(DhcpRequestParams, 36)
DhcpRequestParams(u32 flags, void *reserved, const uint16_t *name, void *class_id,
                  DhcpArray send, DhcpArray receive, unsigned char *buffer,
                  u32 *size, const uint16_t *request_id) {
    if (!__atomic_load_n(&dhcp_users, __ATOMIC_RELAXED))
        return 21; // ERROR_NOT_READY
    if (!size || !name || reserved || !receive.count || !receive.parameters || receive.count > 256)
        return 87;
    if (flags != 2 || class_id || send.count || request_id)
        return 50;
    Adapter adapter;
    unsigned char live[24];
    u32 n = sizeof adapter;
    u32 result = adapter_info(&adapter, &n, live);
    if (result)
        return result;
    for (unsigned i = 0; i < sizeof adapter.name; i++) {
        if (name[i] != (unsigned char)adapter.name[i])
            return 1168;
        if (!name[i])
            break;
    }
    if (!adapter.dhcp)
        return 232;
    u32 available = *size, required = 0;
    for (u32 i = 0; i < receive.count; i++) {
        DhcpParameter *p = &receive.parameters[i];
        p->data = NULL;
        p->size = 0;
        if (dhcp_value(live, p))
            required += 4;
    }
    *size = required;
    if (required && (!buffer || available < required))
        return 234;
    for (u32 i = 0; i < receive.count; i++) {
        DhcpParameter *p = &receive.parameters[i];
        const unsigned char *src = dhcp_value(live, p);
        if (!src)
            continue;
        for (u32 j = 0; j < 4; j++)
            buffer[j] = src[j];
        p->data = buffer;
        p->size = 4;
        buffer += 4;
    }
    return 0;
}
#endif

#ifndef _M_IX86
// Address changes. One thread compares the live address while somebody waits.
DISPATCH_IMPORT uintptr_t CreateThread(const void *, uintptr_t, u32 (*)(void *), void *, u32, u32 *);
DISPATCH_IMPORT int SetEvent(uintptr_t);
DISPATCH_IMPORT int ResetEvent(uintptr_t);
enum { ADDRESS_WAITS = 32, PENDING = 0x103, CANCELLED = (int)0xc0000120, IO_PENDING = 997 };
static uintptr_t *address_waits[ADDRESS_WAITS]; // OVERLAPPED of each request
static u32 address_lock, address_watcher;
static void address_enter(void) { while (__atomic_exchange_n(&address_lock, 1, __ATOMIC_ACQUIRE)) Sleep(0); }
static void address_leave(void) { __atomic_store_n(&address_lock, 0, __ATOMIC_RELEASE); }
static u32 live_address(void) {
    unsigned char live[24];
    u32 address = 0;
    if (!WxeNetworkInfo(0, live))
        for (unsigned i = 0; i < 4; ++i) address |= (u32)live[i] << (8 * i);
    return address;
}
static void address_finish(unsigned slot, u32 status) {
    uintptr_t *overlap = address_waits[slot], event = overlap[3];
    address_waits[slot] = NULL;
    __atomic_store_n(overlap, (uintptr_t)status, __ATOMIC_RELEASE);
    if (event) SetEvent(event);
}
static u32 watch_address(void *arg) {
    u32 before = (u32)(uintptr_t)arg;
    for (;;) {
        Sleep(500);
        u32 now = live_address();
        int waiting = 0;
        address_enter();
        for (unsigned i = 0; i < ADDRESS_WAITS; ++i) {
            if (!address_waits[i]) continue;
            if (now != before) address_finish(i, 0);
            else waiting = 1;
        }
        before = now;
        if (!waiting) address_watcher = 0;
        address_leave();
        if (!waiting) return 0;
    }
}
u32 WIN(NotifyAddrChange, 8) NotifyAddrChange(uintptr_t *handle, uintptr_t *overlap) {
    if (!overlap) { // Synchronous form
        for (u32 before = live_address(); live_address() == before;) Sleep(500);
        return 0;
    }
    if (!handle) return 87;
    if (overlap[3] && !ResetEvent(overlap[3])) return 6;
    u32 result = 8;
    address_enter();
    for (unsigned i = 0; i < ADDRESS_WAITS; ++i) {
        if (address_waits[i]) continue;
        if (!address_watcher) {
            uintptr_t thread = CreateThread(NULL, 0, watch_address, (void *)(uintptr_t)live_address(), 0, NULL);
            if (!thread) break;
            dispatch_close(thread);
            address_watcher = 1;
        }
        overlap[1] = 0;
        overlap[0] = PENDING;
        address_waits[i] = overlap;
        *handle = (uintptr_t)overlap; // Only names this request.
        result = IO_PENDING;
        break;
    }
    address_leave();
    return result;
}
int WIN(CancelIPChangeNotify, 4) CancelIPChangeNotify(const uintptr_t *overlap) {
    int found = 0;
    address_enter();
    for (unsigned i = 0; i < ADDRESS_WAITS && overlap; ++i) {
        if (address_waits[i] != overlap) continue;
        address_finish(i, (u32)CANCELLED);
        found = 1;
    }
    address_leave();
    if (!found) SetLastError(87);
    return found;
}
#endif
