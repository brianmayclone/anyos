// SPDX-License-Identifier: MIT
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

unsigned JOIN_API(NetApiBufferFree, 4) NetApiBufferFree(void *buffer) {
    free(buffer);
    return 0;
}
#undef JOIN_API
