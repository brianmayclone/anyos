// SPDX-License-Identifier: MIT
__kernel void transform(__global uint *p) {
    uint i = get_global_id(0);
    p[i] = (p[i] * 17u + i) ^ 0x81008001u;
}
