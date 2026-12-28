// SPDX-License-Identifier: MIT
// Check the Linux compatibility helpers without a PCI device or radio.
#include "../../drivers/compat/linux/base.h"

u64 lx_now_us(void) { return 4294967297ULL; }

int main(void)
{
    if (ktime_get_ns() != 4294967297000ULL)
        return 1;
    u64 a = 5, b = 2;
    if (DIV_ROUND_CLOSEST_ULL(a++, b++) != 3 || a != 6 || b != 3)
        return 2;
    const u64 limits[] = {1, 2, 3, 4, 1024, UINT32_MAX, UINT64_MAX - 1, UINT64_MAX};
    for (unsigned i = 0; i < sizeof limits / sizeof *limits; i++) {
        u64 d = limits[i];
        u64 values[] = {0, d / 2, d / 2 + 1, d - 1, d, UINT64_MAX - 1, UINT64_MAX};
        for (unsigned j = 0; j < sizeof values / sizeof *values; j++) {
            __uint128_t sum = (__uint128_t)values[j] + d / 2;
            if (DIV_ROUND_CLOSEST_ULL(values[j], d) != sum / d)
                return 3;
        }
    }
    return 0;
}
