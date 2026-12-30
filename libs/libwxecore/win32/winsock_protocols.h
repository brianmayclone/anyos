// SPDX-License-Identifier: MIT
// The protocols that socket() offers, as the Winsock catalog describes them.
// Flags name only what works here: a socket is no file for ReadFile, and there
// is no urgent data and no multicast. The kernel sends datagrams in one packet.
typedef struct { int length; unsigned entries[7]; } ProtocolChain;
#define PROTOCOL_INFO(Name, Text)                                                            \
    typedef struct {                                                                         \
        unsigned services[4], provider;                                                      \
        uint8_t id[16];                                                                      \
        unsigned entry;                                                                      \
        ProtocolChain chain;                                                                 \
        int version, family, max_address, min_address, type, protocol, max_offset, order;    \
        int security;                                                                        \
        unsigned message_size, reserved;                                                     \
        Text name[256];                                                                      \
    } Name
PROTOCOL_INFO(ProtocolInfoW, Unit);
PROTOCOL_INFO(ProtocolInfoA, char);
_Static_assert(sizeof(ProtocolInfoW) == 628 && offsetof(ProtocolInfoW, family) == 76 &&
               offsetof(ProtocolInfoW, name) == 116, "WSAPROTOCOL_INFOW");
_Static_assert(sizeof(ProtocolInfoA) == 372, "WSAPROTOCOL_INFOA");

enum {
    XP_CONNECTIONLESS = 1, XP_DELIVERY = 2, XP_ORDER = 4, XP_MESSAGES = 8, XP_GRACEFUL = 0x20,
    XP_BROADCAST = 0x200, MATCHES_ZERO = 8, FIRST_ENTRY = 1001
};
static const struct { int type, protocol; unsigned flags, message_size; const char *name; } protocols[] = {
    {STREAM, TCP, XP_DELIVERY | XP_ORDER | XP_GRACEFUL, 0, "MSAFD Tcpip [TCP/IP]"},
    {DGRAM, UDP, XP_CONNECTIONLESS | XP_MESSAGES | XP_BROADCAST, 1472, "MSAFD Tcpip [UDP/IP]"},
};
enum { PROTOCOLS = sizeof protocols / sizeof *protocols };

// Both forms are the same up to the name.
static const uint8_t protocol_provider[16] = {0xa0, 0x1a, 0x0f, 0xe7, 0x8b, 0xab, 0xcf, 0x11,
                                              0x8c, 0xa3, 0x00, 0x80, 0x5f, 0x48, 0xa1, 0x92};
static void describe_protocol(unsigned i, uint8_t *out, unsigned bytes, int wide) {
    for (unsigned n = 0; n < bytes; ++n) ((volatile uint8_t *)out)[n] = 0;
    ProtocolInfoW *info = (ProtocolInfoW *)out;
    info->services[0] = protocols[i].flags;
    info->provider = MATCHES_ZERO;
    for (unsigned n = 0; n < sizeof protocol_provider; ++n) info->id[n] = protocol_provider[n];
    info->entry = FIRST_ENTRY + i;
    info->chain.length = 1;
    info->version = 2;
    info->family = INET;
    info->max_address = info->min_address = 16;
    info->type = protocols[i].type;
    info->protocol = protocols[i].protocol;
    info->message_size = protocols[i].message_size;
    for (unsigned c = 0; protocols[i].name[c]; ++c)
        if (wide) info->name[c] = (uint8_t)protocols[i].name[c];
        else ((ProtocolInfoA *)out)->name[c] = protocols[i].name[c];
}

// `wanted` ends with 0. Without it every protocol is meant.
static int enumerate_protocols(const int *wanted, uint8_t *out, unsigned *bytes, int wide) {
    if (!__atomic_load_n(&references, __ATOMIC_RELAXED)) return socket_error(WSANOTINITIALISED);
    if (!bytes) return socket_error(WSAEFAULT);
    unsigned chosen[PROTOCOLS], count = 0;
    for (unsigned i = 0; i < PROTOCOLS; ++i) {
        int fits = !wanted;
        for (const int *w = wanted; w && *w && !fits; ++w) fits = *w == protocols[i].protocol;
        if (fits) chosen[count++] = i;
    }
    unsigned each = wide ? sizeof(ProtocolInfoW) : sizeof(ProtocolInfoA);
    if (!out || *bytes < count * each) {
        *bytes = count * each;
        return socket_error(NO_BUFFERS);
    }
    for (unsigned n = 0; n < count; ++n) describe_protocol(chosen[n], out + n * each, each, wide);
    return (int)count;
}
int API WSAEnumProtocolsW(const int *wanted, void *out, unsigned *bytes) {
    return enumerate_protocols(wanted, out, bytes, 1);
}
int API WSAEnumProtocolsA(const int *wanted, void *out, unsigned *bytes) {
    return enumerate_protocols(wanted, out, bytes, 0);
}

// A program may hand an entry of the list to WSASocket. FROM_PROTOCOL_INFO
// takes a value from there. Entries of WSADuplicateSocket have `reserved` set.
static int use_protocol(const void *entry, int *family, int *kind, int *protocol) {
    const ProtocolInfoW *info = entry; // The same up to the name
    const unsigned i = info->entry - FIRST_ENTRY;
    if (info->reserved || i >= PROTOCOLS || info->family != INET || info->type != protocols[i].type ||
        info->protocol != protocols[i].protocol) return 0;
    for (unsigned n = 0; n < sizeof protocol_provider; ++n)
        if (info->id[n] != protocol_provider[n]) return 0;
    if (*family == -1) *family = info->family;
    if (*kind == -1) *kind = info->type;
    if (*protocol == -1) *protocol = info->protocol;
    return 1;
}
