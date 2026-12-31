/* SPDX-License-Identifier: MIT */
#pragma once
#include "../../linux/base.h"

/* Packed decimal fields can be passed as a shifted register value. */
static inline unsigned int bcd2bin(unsigned char value)
{
    return (value >> 4) * 10u + (value & 15u);
}
