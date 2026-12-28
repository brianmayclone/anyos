// SPDX-License-Identifier: MIT
// Records of the calling program in the anyOS keyring. lxegui keeps them
// apart by program and hands them on to keyringd.
#pragma once
#include <stddef.h>
#include <stdint.h>

#define SECRETS_MAX_RECORD 16384

int store_open(void);
void store_close(void);
/// Number of records, or -1. The caller frees the list.
int store_list(uint32_t **ids);
/// A record, or NULL after an error. It is empty if there is no such record any
/// more or nobody can read it again. The caller frees it.
void *store_read(uint32_t id, size_t *len);
/// Writes a record; 0 asks for a new one. Returns its number, or 0.
uint32_t store_write(uint32_t id, const void *data, size_t len);
int store_remove(uint32_t id);
