// SPDX-License-Identifier: MIT
// Both PE ABIs use the visible drive mask supplied by their own runtime.
static uint32_t drive_strings(uint32_t cap, void *out, int wide) {
    uint32_t mask = GetLogicalDrives(), count = 0;
    char roots[26 * 4 + 1];
    for (unsigned i = 0; i < 26; ++i) {
        if (mask & (1u << i)) {
            roots[count++] = 'A' + i;
            roots[count++] = ':';
            roots[count++] = '\\';
            roots[count++] = 0;
        }
    }
    roots[count] = 0;
    // Success excludes the last terminator. Buffer sizing includes it.
    if (cap <= count)
        return count + 1;
    if (!out) {
        SetLastError(87);
        return 0;
    }
    for (uint32_t i = 0; i <= count; ++i) {
        if (wide)
            ((uint16_t *)out)[i] = roots[i];
        else
            ((char *)out)[i] = roots[i];
    }
    return count;
}
