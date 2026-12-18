// SPDX-License-Identifier: MIT
// Authenticode integrity checks. A valid signature does not establish trust.
#pragma once
#include "signed_data.h"

enum {
    AUTH_BAD_DIGEST = 0x80096010u,
    AUTH_NO_SIGNATURE = 0x800b0100u,
    AUTH_BAD_MESSAGE = 0x8009200du,
    AUTH_UNSUPPORTED = 0x800b0003u,
    AUTH_BAD_TIMESTAMP = 0x80096005u,
    AUTH_UNTRUSTED_ROOT = 0x800b0109u,
    AUTH_BAD_CHAIN = 0x800b010au,
    AUTH_OFFLINE = 0x80092013u,
    AUTH_NOT_READABLE = 0x8007001eu,
    AUTH_NO_MEMORY = 0x8007000eu,
};

// Sequential reads, including the header. The caller retains the file and
// must report failure on EOF before the requested length.
typedef int (*AuthRead)(void *file, void *target, uint32_t length);
typedef struct {
    uint32_t date, clock; // UTC YYYYMMDD and hhmmss
} AuthTime;
typedef struct {
    Bytes root;
    AuthTime now;
} AuthStore;
uint32_t auth_file(void *file, AuthRead read, uint32_t size, const AuthStore *store);
