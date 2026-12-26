// SPDX-License-Identifier: MIT
// What a certificate may be used for, as its extensions say. This is metadata
// and never evidence of trust.
#include "wintrust.h"

typedef struct {
    u32 count;
    const u8 *data;
} Blob;
typedef struct {
    const char *id;
    u32 critical;
    Blob value;
} Extension;
typedef struct {
    Blob bytes;
    u32 unused;
} Bits;
// CERT_INFO up to its extensions, the same on both widths as in crypt.c.
typedef struct {
    u32 version;
    Blob serial;
    struct { const char *id; Blob parameters; } signature;
    Blob issuer;
    WxeFileTime start, end;
    Blob subject;
    struct { const char *id; Blob parameters; } key;
    Bits key_bits, issuer_id, subject_id;
    u32 count;
    const Extension *extensions;
} Info;
_Static_assert(sizeof(Info) == (sizeof(void *) == 4 ? 112 : 208), "CERT_INFO");
typedef struct {
    u32 count;
    char **ids;
} Usage;

enum { NOT_FOUND = 0x80092004u, MORE_DATA = 234, BAD_ARGUMENT = 0x80070057u };
extern int __stdcall CryptDecodeObject(u32, const char *, const u8 *, u32, u32, void *, u32 *);

typedef const Extension *Found;
Found WIN(CertFindExtension, 12) CertFindExtension(const char *id, u32 count, const Extension *list) {
    for (u32 i = 0; id && list && i < count; ++i) {
        const char *a = id, *b = list[i].id;
        while (b && *a && *a == *b) ++a, ++b;
        if (b && *a == *b) return &list[i];
    }
    return NULL;
}

// FLAGS choose between the extension (2) and a property that a user has set
// (4). There are no such properties in WXE. A certificate that names no use is
// good for all: an empty list and CRYPT_E_NOT_FOUND as the last error.
int WIN(CertGetEnhancedKeyUsage, 16)
    CertGetEnhancedKeyUsage(const WxeCertContext *context, u32 flags, Usage *usage, u32 *size) {
    if (!context || !context->info || !size || (flags & ~6u) || flags == 6) {
        SetLastError(BAD_ARGUMENT);
        return 0;
    }
    const Info *info = context->info;
    const Extension *found = flags == 4 ? NULL : CertFindExtension("2.5.29.37", info->count, info->extensions);
    if (found) {
        if (!CryptDecodeObject(1, found->id, found->value.data, found->value.count, 0, usage, size)) return 0;
        SetLastError(0);
        return 1;
    }
    u32 room = *size;
    *size = sizeof *usage;
    if (usage && room < sizeof *usage) {
        SetLastError(MORE_DATA);
        return 0;
    }
    if (usage) *usage = (Usage){0, NULL};
    SetLastError(NOT_FOUND);
    return 1;
}

// The first bytes of the key usage bits. No extension: 0 without an error.
int WIN(CertGetIntendedKeyUsage, 16) CertGetIntendedKeyUsage(u32 encoding, const Info *info, u8 *out, u32 size) {
    for (u32 i = 0; i < size; ++i) out[i] = 0;
    const Extension *found = info ? CertFindExtension("2.5.29.15", info->count, info->extensions) : NULL;
    if (!found) {
        SetLastError(0);
        return 0;
    }
    union { Bits bits; u8 room[64]; } value;
    u32 n = sizeof value;
    if (!CryptDecodeObject(encoding, found->id, found->value.data, found->value.count, 0, &value, &n)) return 0;
    for (u32 i = 0; i < size && i < value.bits.bytes.count; ++i) out[i] = value.bits.bytes.data[i];
    return 1;
}
