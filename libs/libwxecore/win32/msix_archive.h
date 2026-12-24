// SPDX-License-Identifier: MIT
// The ZIP container of an MSIX package. Reading it proves nothing about its
// contents: compare the digests with the signature and the block map.
#pragma once
#include "winrt.h"

enum {
    MSIX_BLOCK = 65536,
    MSIX_CORRUPT = 0x80080206u,    // APPX_E_CORRUPT_CONTENT
    MSIX_MISSING = 0x80080203u,    // APPX_E_MISSING_REQUIRED_FILE
    MSIX_NO_MEMORY = 0x8007000eu,
};
typedef struct {
    uint64_t offset, packed, size; // offset of the local header
    u32 method, used;
    const u16 *name; // decoded, with backslashes
} MsixEntry;
typedef struct {
    uintptr_t file;
    uint64_t size;
    u8 *tail; // the central directory up to the end of the file
    u32 directory, tail_size, count;
    MsixEntry *entries, *signature;
    u16 *names;
} MsixArchive;
// Receives the contents in pieces of MSIX_BLOCK bytes, only the last is shorter.
typedef u32 (*MsixSink)(void *context, const u8 *data, u32 bytes);

u32 msix_open(const u16 *path, MsixArchive **out);
void msix_close(MsixArchive *a);
MsixEntry *msix_find(MsixArchive *a, const u16 *name);
u32 msix_extract(MsixArchive *a, const MsixEntry *entry, MsixSink sink, void *context);
// The whole contents. free() the result.
u32 msix_load(MsixArchive *a, const MsixEntry *entry, u32 limit, u8 **data, u32 *bytes);
// SHA-256 of the records before the signature, and of the central directory
// as it was before the signature was added.
u32 msix_digests(MsixArchive *a, u8 contents[32], u8 directory[32]);
