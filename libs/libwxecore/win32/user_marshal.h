// SPDX-License-Identifier: MIT
#pragma once
#include <stdint.h>
typedef struct UserLimit {
    struct UserLimit *next;
    const uint32_t *flags;
    const void *end;
} UserLimit;
void wxe_user_limit_push(UserLimit *);
void wxe_user_limit_pop(UserLimit *);
