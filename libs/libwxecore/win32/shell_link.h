// SPDX-License-Identifier: MIT
// The ShellLink class of shell32: a shortcut, its texts, its properties and
// its .lnk file.
#pragma once
#include <stdint.h>

int wxe_link_class(const void *id);
typedef struct { uint8_t bytes[16]; } LinkClassId;
uint32_t wxe_link_factory(const void *iid, void **out);
