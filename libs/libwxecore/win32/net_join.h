// SPDX-License-Identifier: MIT
#include "administrator.h"
// WXE runs in the local anyOS account namespace. No domain or workgroup
// join provider is installed. Restrict this API to the actual local host.
#ifdef _M_IX86
#define JOIN_API(name, bytes) WIN(name, bytes)
int __stdcall GetComputerNameW(uint16_t *, unsigned *);
#else
#define JOIN_API(name, bytes) EXPORT
IMPORT int GetComputerNameW(uint16_t *, unsigned *);
extern void *malloc(size_t);
extern void free(void *);
#endif

static int local_machine(const uint16_t *server) {
    if (!server || !*server)
        return 1;
    if (server[0] == '\\' && server[1] == '\\')
        server += 2;
    if (server[0] == '.' && !server[1])
        return 1;
    uint16_t name[257];
    unsigned n = 257;
    if (!GetComputerNameW(name, &n))
        return 0;
    for (unsigned i = 0; i < n; ++i) {
        uint16_t c = server[i];
        if (c >= 'a' && c <= 'z')
            c -= 32;
        if (c != name[i])
            return 0;
    }
    return !server[n];
}

// Local anyOS users have neither an Entra device registration nor a
// connected work account. A tenant filter cannot add a registration.
unsigned JOIN_API(NetGetAadJoinInformation, 8)
NetGetAadJoinInformation(const uint16_t *tenant, void **info) {
    (void)tenant;
    if (!info)
        return 0x80070057u; // E_INVALIDARG
    *info = NULL;
    return 0; // S_OK, no matching registration
}

void JOIN_API(NetFreeAadJoinInformation, 4) NetFreeAadJoinInformation(void *info) {
    // No registration records are allocated. NULL is a valid argument.
    (void)info;
}

unsigned JOIN_API(NetGetJoinInformation, 12)
NetGetJoinInformation(const uint16_t *server, uint16_t **out, unsigned *status) {
    if (!out || !status)
        return 87;
    *out = NULL;
    *status = 0; // NetSetupUnknownStatus
    if (!local_machine(server))
        return 50;
    uint16_t *name = malloc(sizeof *name);
    if (!name)
        return 8;
    *name = 0;
    *out = name;
    *status = 1; // NetSetupUnjoined
    return 0;
}

// WKSTA_INFO_100, _101 and _102 with the texts behind them in one buffer.
unsigned JOIN_API(NetWkstaGetInfo, 12)
NetWkstaGetInfo(const uint16_t *server, unsigned level, void **out) {
    static const uint16_t group[] = L"WORKGROUP"; // of a computer without a domain
    typedef struct {
        unsigned platform;
        uint16_t *computer, *group;
        unsigned major, minor;
        uint16_t *root;
        unsigned users;
    } Info;
    if (!out) return 87;
    *out = NULL;
    if (level < 100 || level > 102) return 124; // ERROR_INVALID_LEVEL
    if (!local_machine(server)) return 53;      // ERROR_BAD_NETPATH
    uint16_t name[257];
    unsigned n = 257;
    if (!GetComputerNameW(name, &n)) return 50;
    Info *info = malloc(sizeof *info + (n + 2) * sizeof *name + sizeof group);
    if (!info) return 8;
    uint16_t *text = (uint16_t *)(info + 1);
    *info = (Info){.platform = 500, .computer = text, .group = text + n + 1, .major = 10, .users = 1};
    for (unsigned i = 0; i < n; ++i) text[i] = name[i];
    text[n] = 0;
    for (unsigned i = 0; i < sizeof group / sizeof *group; ++i) info->group[i] = group[i];
    info->root = info->group + sizeof group / sizeof *group;
    *info->root = 0;
    *out = info;
    return 0;
}

unsigned JOIN_API(NetApiBufferFree, 4) NetApiBufferFree(void *buffer) {
    free(buffer);
    return 0;
}

#ifdef _WIN64
IMPORT int GetUserNameW(uint16_t *, unsigned *);
IMPORT int WxeCurrentPrincipal(unsigned *);
// The local account of the caller. Other accounts are not visible to it.
unsigned JOIN_API(NetUserGetInfo, 16)
NetUserGetInfo(const uint16_t *server, const uint16_t *user, unsigned level, void **out) {
    enum { NAME = 257, NOT_FOUND = 2221, NORMAL = 0x201, USER_PRIV = 1, ADMIN_PRIV = 2 };
    if (!user || !out) return 87;
    *out = NULL;
    if (!local_machine(server)) return 50;
    uint16_t name[NAME];
    unsigned n = NAME, uid;
    if (!GetUserNameW(name, &n) || !WxeCurrentPrincipal(&uid)) return 5;
    n = 0;
    for (; name[n] && user[n]; ++n) {
        uint16_t a = name[n], b = user[n];
        if (a >= 'a' && a <= 'z') a -= 32;
        if (b >= 'a' && b <= 'z') b -= 32;
        if (a != b) return NOT_FOUND;
    }
    if (name[n] || user[n]) return NOT_FOUND;
    if (level > 1 && level != 10) return 124; // ERROR_INVALID_LEVEL
    // USER_INFO_0, _1 and _10 with the texts behind them
    enum { FIXED = 64 };
    uint8_t *data = malloc(FIXED + (n + 2) * 2);
    if (!data) return 8;
    for (unsigned i = 0; i < FIXED; ++i) data[i] = 0;
    uint16_t *text = (uint16_t *)(data + FIXED), *empty = text + n + 1;
    for (unsigned i = 0; i <= n; ++i) text[i] = name[i];
    *empty = 0;
    uint16_t **field = (uint16_t **)data;
    field[0] = text;
    if (level == 1) {
        ((unsigned *)data)[5] = administrator(uid) ? ADMIN_PRIV : USER_PRIV; // behind password and its age
        field[3] = field[4] = field[6] = empty; // home, comment, script
        ((unsigned *)data)[10] = NORMAL;
    } else if (level == 10) {
        field[1] = field[2] = field[3] = empty;
    }
    *out = data;
    return 0;
}

static int dav_separator(uint16_t c) { return c == '\\' || c == '/'; }

// Only translate the WebDAV redirector's UNC syntax. No network request.
unsigned JOIN_API(DavGetHTTPFromUNCPath, 12)
DavGetHTTPFromUNCPath(const uint16_t *path, uint16_t *out, unsigned *size) {
    if (!path || !size) return 87;
    if (!dav_separator(path[0]) || !dav_separator(path[1])) return 67;
    unsigned i = 2;
    while (path[i] && !dav_separator(path[i]) && path[i] != '@') {
        if (path[i] <= 32 || path[i] == ':' || path[i] == '?' || path[i] == '#') return 67;
        if (++i > 32767) return 67;
    }
    unsigned host = i - 2;
    if (!host || (host == 1 && path[2] == '.')) return 67;
    int secure = 0;
    if (path[i] == '@' && (path[i+1] | 32) == 's' && (path[i+2] | 32) == 's' &&
        (path[i+3] | 32) == 'l') {
        i += 4;
        secure = 1;
    }
    unsigned port = 0, start = 0, digits = 0;
    if (path[i] == '@') {
        start = ++i;
        while (path[i] >= '0' && path[i] <= '9') {
            port = 10 * port + path[i++] - '0';
            if (port > 65535 || i > 32767) return 87;
        }
        if (!port) return 87;
        if (port != (secure ? 443u : 80u)) digits = i - start;
    }
    if (path[i] && !dav_separator(path[i])) return 87;
    unsigned end = i;
    while (path[end]) {
        if (path[end] == ':' || (dav_separator(path[end]) && dav_separator(path[end+1])))
            return 67;
        if (++end > 32767) return 67;
    }
    if (end > i && dav_separator(path[end-1])) --end;
    const uint16_t *scheme = secure ? L"https://" : L"http://";
    unsigned prefix = secure ? 8 : 7, capacity = *size;
    *size = prefix + host + (digits ? digits + 1 : 0) + (end - i) + 1;
    if (!out || capacity < *size) return 122;
    unsigned n = 0;
    for (unsigned j = 0; j < prefix; ++j) out[n++] = scheme[j];
    for (unsigned j = 0; j < host; ++j) out[n++] = path[2+j];
    if (digits) {
        out[n++] = ':';
        for (unsigned j = 0; j < digits; ++j) out[n++] = path[start+j];
    }
    for (; i < end; ++i) out[n++] = dav_separator(path[i]) ? '/' : path[i];
    out[n] = 0;
    return 0;
}
#endif
#undef JOIN_API
