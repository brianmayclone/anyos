// SPDX-License-Identifier: MIT
// DNSAPI address queries through the anyOS resolver. It resolves host names
// only, so that other record types are reported as unsupported.
#include "dispatcher.h"
#define EXPORT __declspec(dllexport)
DISPATCH_IMPORT int WxeLookupAddress(const char *, u32, uint8_t *);
DISPATCH_IMPORT int WideCharToMultiByte(u32, u32, const u16 *, int, char *, int, const char *, int *);
DISPATCH_IMPORT uintptr_t GetProcessHeap(void);
DISPATCH_IMPORT void *HeapAlloc(uintptr_t, u32, uintptr_t);
DISPATCH_IMPORT int HeapFree(uintptr_t, u32, void *);

typedef struct Record {
    struct Record *next;
    void *name;
    u16 type, length;
    u32 flags, ttl, reserved;
    uint8_t data[16];
} Record;
_Static_assert(offsetof(Record, data) == 32, "DNS_RECORD");
enum { TYPE_A = 1, TYPE_AAAA = 28, INET = 2, INET6 = 23, NAME_ERROR = 9003, NO_RECORDS = 9501, NAME_BYTES = 512 };

static int query(const char *name, const void *shown, u32 bytes, u16 type, Record **out) {
    if (out) *out = NULL;
    if (!name || !*name) return 123; // ERROR_INVALID_NAME
    if (type != TYPE_A && type != TYPE_AAAA) return 50;
    uint8_t address[16];
    int status = WxeLookupAddress(name, type == TYPE_A ? INET : INET6, address);
    if (status) return status == 11001 ? NAME_ERROR : status == 11004 ? NO_RECORDS : status == 11002 ? 1460 : status;
    if (!out) return 0;
    Record *record = HeapAlloc(GetProcessHeap(), 8, sizeof *record + bytes);
    if (!record) return 8;
    record->name = record + 1;
    __builtin_memcpy(record->name, shown, bytes);
    record->type = type;
    record->length = type == TYPE_A ? 4 : 16;
    record->flags = 1; // Answer section, resource record names in the form of the call
    __builtin_memcpy(record->data, address, record->length);
    *out = record;
    return 0;
}
EXPORT int DnsQuery_UTF8(const char *name, u16 type, u32 options, void *extra, Record **out, void *reserved) {
    (void)options, (void)extra, (void)reserved; // The resolver has one server list and cache.
    u32 n = 0;
    while (name && name[n]) ++n;
    if (n > 253) return 123;
    return query(name, name, n + 1, type, out);
}
EXPORT int DnsQuery_A(const char *name, u16 type, u32 options, void *extra, Record **out, void *reserved) {
    return DnsQuery_UTF8(name, type, options, extra, out, reserved);
}
EXPORT int DnsQuery_W(const u16 *name, u16 type, u32 options, void *extra, Record **out, void *reserved) {
    char text[NAME_BYTES];
    u32 n = 0;
    (void)options, (void)extra, (void)reserved;
    if (out) *out = NULL;
    while (name && name[n]) ++n;
    if (!name || n > 253 || !WideCharToMultiByte(65001, 0, name, -1, text, sizeof text, NULL, NULL)) return 123;
    return query(text, name, 2 * n + 2, type, out);
}
EXPORT void DnsFree(void *data, int type) {
    enum { FLAT, RECORD_LIST };
    if (type == FLAT && data) HeapFree(GetProcessHeap(), 0, data);
    for (Record *record = type == RECORD_LIST ? data : NULL; record;) {
        Record *next = record->next;
        HeapFree(GetProcessHeap(), 0, record);
        record = next;
    }
}
EXPORT void DnsRecordListFree(Record *list, int type) {
    (void)type; // Only whole lists are allocated.
    DnsFree(list, 1);
}
