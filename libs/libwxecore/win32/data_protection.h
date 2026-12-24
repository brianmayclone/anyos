// SPDX-License-Identifier: MIT
// Sealed blocks: AES-256-CTR with an HMAC-SHA256 over everything before it,
// under a key per user from the kernel. Programs of both widths read them.
#pragma once
#include "dispatcher.h"

enum { USER, SESSION, MACHINE };
typedef struct {
    u32 size;
    uint8_t *data;
} Blob;

// `name` is stored readable, but the tag covers it. The result comes from
// `get`, which has to clear it, and stays with the caller after an error.
// Returns a Win32 error code.
u32 wxe_seal(u32 kind, const Blob *entropy, const void *name, u32 name_size, const Blob *in,
             void *(*get)(size_t), Blob *out);
// Decrypts in place and points into `sealed`.
u32 wxe_unseal(Blob sealed, const Blob *entropy, const uint8_t **name, u32 *name_size, Blob *out, u32 *kind);
