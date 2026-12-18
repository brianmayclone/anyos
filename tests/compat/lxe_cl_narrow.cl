// SPDX-License-Identifier: MIT
__kernel void narrow(__global ELEMENT *p) {
    size_t i = get_global_id(0);
    p[i] = p[i] + i;
}
