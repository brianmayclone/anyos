// SPDX-License-Identifier: MIT
// Public RSA keys of CNG, shared between bcrypt.c, bcrypt_ecdsa.c and bcrypt_rsa.c.
#pragma once
#include <stdint.h>

// Whether an open algorithm handle is one of RSA (bcrypt.c).
int wxe_bcrypt_is_rsa(uintptr_t algorithm);
// The length of the key behind a handle, or 0 for no RSA key.
uint32_t wxe_rsa_bits(uintptr_t key);
int wxe_rsa_destroy(uintptr_t key);
uint32_t wxe_rsa_import(const uint16_t *type, uintptr_t *out, const uint8_t *blob, uint32_t size);
uint32_t wxe_rsa_export(uintptr_t key, const uint16_t *type, uint8_t *out, uint32_t capacity, uint32_t *written);
uint32_t wxe_rsa_verify(uintptr_t key, const void *padding, const uint8_t *hash, uint32_t length,
                        const uint8_t *signature, uint32_t size, uint32_t flags);
