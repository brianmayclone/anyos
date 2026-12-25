// SPDX-License-Identifier: MIT
// Access lists of named events, mutexes, semaphores and sections.
#pragma once
#include <stdint.h>
// Both return 0 or a Windows error, 50 for an object that keeps no list.
// Release the descriptor with FreeSid.
uint32_t wxe_object_list(uintptr_t object, uint32_t parts, uint32_t **descriptor);
uint32_t wxe_set_object_list(uintptr_t object, uint32_t info, const void *list);
