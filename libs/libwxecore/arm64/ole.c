// SPDX-License-Identifier: MIT
// OLE32 owns apartments in this process. COMBASE imports the same entry points.
#include <stdint.h>
#include <stddef.h>
#define I __declspec(dllimport)
#define E __declspec(dllexport)
I void *GetProcessHeap(void);
I void *HeapAlloc(void *, unsigned, size_t);
I void *HeapReAlloc(void *, unsigned, void *, size_t);
I int HeapFree(void *, unsigned, void *);
I unsigned WxeCreateGuid(void *);
E unsigned CoCreateGuid(void *out) { return WxeCreateGuid(out); }
E void *CoTaskMemAlloc(size_t n) { return HeapAlloc(GetProcessHeap(), 0, n); }
E void CoTaskMemFree(void *p) { if (p) HeapFree(GetProcessHeap(), 0, p); }
E void *CoTaskMemRealloc(void *p, size_t n) {
    if (!p) return CoTaskMemAlloc(n);
    if (!n) { CoTaskMemFree(p); return NULL; }
    return HeapReAlloc(GetProcessHeap(), 0, p, n);
}

// Use the shared brace parser. There is no ProgID resolver in this subset.
typedef struct { uint8_t bytes[16]; } Guid;
#include "parse_guid.h"
E unsigned CLSIDFromString(const uint16_t *text, Guid *out) {
    if (!out) return 0x80070057;
    null_class(out);
    return text ? parse_class(text, out) : 0;
}
E unsigned IIDFromString(const uint16_t *text, Guid *out) {
    if (!out) return 0x80070057;
    return CLSIDFromString(text, out) ? 0x800401f4 : 0;
}
