// SPDX-License-Identifier: MIT
// Reading the SMBIOS tables as GetSystemFirmwareTable delivers them: a head of
// eight bytes, then records with their strings behind them.
#pragma once
typedef struct { const uint8_t *at; uint32_t length; } SmbiosRecord; // length without the strings
enum { SMBIOS_HEAD = 8 };

static int smbios_record(const uint8_t *data, uint32_t size, uint32_t type, uint32_t index, SmbiosRecord *out) {
    for (uint32_t at = SMBIOS_HEAD; at + 4 <= size;) {
        uint32_t length = data[at + 1], end = at + length;
        if (length < 4 || end + 2 > size) break;
        if (data[at] == type && !index--) {
            *out = (SmbiosRecord){data + at, length};
            return 1;
        }
        while (end + 1 < size && (data[end] || data[end + 1])) ++end;
        at = end + 2;
    }
    *out = (SmbiosRecord){0};
    return 0;
}
static uint32_t smbios_field(SmbiosRecord r, uint32_t at, uint32_t width) {
    uint32_t value = 0;
    if (at + width <= r.length)
        for (uint32_t i = 0; i < width; ++i) value |= (uint32_t)r.at[at + i] << 8 * i;
    return value;
}
// The table keeps its terminating zeros, so a string never leaves it. Returns
// the units without the zero, none for a string that is not there.
static uint32_t smbios_text(SmbiosRecord r, uint32_t at, uint16_t *out, uint32_t cap) {
    uint32_t index = smbios_field(r, at, 1), n = 0;
    const uint8_t *s = r.at + r.length;
    while (index > 1 && *s) {
        while (*s) ++s;
        ++s;
        --index;
    }
    for (; index && n < cap - 1 && s[n]; ++n) out[n] = s[n];
    out[n] = 0;
    return n;
}
