// SPDX-License-Identifier: MIT
static void fill_version(unsigned *out, unsigned base) {
    const unsigned *v = (const unsigned *)(RtlGetCurrentPeb() + 0x118);
    out[1] = v[0];
    out[2] = v[1];
    out[3] = v[2] & 65535;
    out[4] = 2; // VER_PLATFORM_WIN32_NT
    for (unsigned i = 5; i < *out / 4; ++i) out[i] = 0;
    if (*out > base) out[base / 4 + 1] = 1u << 16;
}
