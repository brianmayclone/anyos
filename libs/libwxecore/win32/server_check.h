// SPDX-License-Identifier: MIT
// The common certificate check of anyOS for Windows programs.
#pragma once
#include <stdint.h>

// chain: each certificate as DER behind its length in 32 bits, the one of the
// server first. Returns 0 or the negative code of libtls::check_server. Without
// an answer the result is SERVER_UNCHECKED, which nobody may ignore.
enum {
    SERVER_EXPIRED = -16, SERVER_TOO_NEW = -17, SERVER_OTHER_NAME = -18, SERVER_UNKNOWN_ISSUER = -19,
    SERVER_OWN_ISSUER = -20, SERVER_REVOKED = -21, SERVER_UNCHECKED = -1,
};
int wxe_check_server(const uint8_t *chain, uint32_t size, const char *host);
