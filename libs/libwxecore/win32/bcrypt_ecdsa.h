// SPDX-License-Identifier: MIT
// ECDSA keys of CNG, shared between bcrypt.c and bcrypt_ecdsa.c.
#pragma once
#include <stdint.h>

enum { ECDSA_CURVES = 3 };
extern const uint16_t *const wxe_ecdsa_names[ECDSA_CURVES]; // names of the algorithms
uint32_t wxe_ecdsa_bits(uint32_t curve);

// The curve behind an open algorithm handle, or -1 for no such handle and
// -2 for one of another algorithm (bcrypt.c).
int wxe_bcrypt_curve(uintptr_t algorithm);
// The curve behind a key handle, or -1.
int wxe_ecdsa_key_curve(uintptr_t key);
int wxe_ecdsa_destroy(uintptr_t key);
