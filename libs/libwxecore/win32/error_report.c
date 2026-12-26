// SPDX-License-Identifier: MIT
// `wxe run --env WXE_ERRORS=1 program.exe` names every place of this library
// that refuses a call. The same refusal appears again after two seconds. The library sets the last
// error through WxeSetLastError, see build.rs.
#include "error_report.h"
#include <stddef.h>
#define IMPORT __declspec(dllimport)
IMPORT void SetLastError(uint32_t);
IMPORT void OutputDebugStringA(const char *);
IMPORT uint32_t GetTickCount(void);
IMPORT uint32_t GetEnvironmentVariableW(const uint16_t *, uint16_t *, uint32_t);
extern const uint8_t __ImageBase[];

int wxe_error_report(void) {
    static int state; // 0 unknown, 1 off, 2 on
    int known = __atomic_load_n(&state, __ATOMIC_RELAXED);
    if (!known) {
        static const uint16_t name[] = {'W', 'X', 'E', '_', 'E', 'R', 'R', 'O', 'R', 'S', 0};
        uint16_t value[4] = {0};
        known = GetEnvironmentVariableW(name, value, 4) == 1 && value[0] == '1' ? 2 : 1;
        __atomic_store_n(&state, known, __ATOMIC_RELAXED);
    }
    return known == 2;
}
static char *hex(char *at, uint32_t n) {
    for (int shift = 28; shift >= 0; shift -= 4) *at++ = "0123456789abcdef"[n >> shift & 15];
    return at;
}
void wxe_report_failure(const void *place, uint32_t code) {
    enum { SLOTS = 4096 };
    static uint32_t seen[SLOTS], since[SLOTS];
    if (!code || !wxe_error_report()) return;
    uint32_t at = (uint32_t)((const uint8_t *)place - __ImageBase), key = (at ^ code * 0x9e3779b1u) | 1;
    uint32_t slot = (key >> 1) % SLOTS, now = GetTickCount();
    if (__atomic_exchange_n(&seen[slot], key, __ATOMIC_RELAXED) == key &&
        now - __atomic_load_n(&since[slot], __ATOMIC_RELAXED) < 2000)
        return;
    __atomic_store_n(&since[slot], now, __ATOMIC_RELAXED);
    char line[64] = "wxe error: wxegdi+", *end = hex(line + 18, at);
    *end++ = ' ';
    end = hex(end, code);
    *end++ = '\n', *end = 0;
    OutputDebugStringA(line);
}
void wxe_report_values(const char *what, uint32_t count, const uint32_t *values) {
    if (!wxe_error_report()) return;
    char line[160] = "wxe error: ", *end = line + 11;
    while (*what && end < line + 50) *end++ = *what++;
    for (uint32_t i = 0; i < count && end < line + 145; ++i) *end++ = ' ', end = hex(end, values[i]);
    *end++ = '\n', *end = 0;
    OutputDebugStringA(line);
}
void wxe_report_key(const uint16_t *path, int found) {
    enum { SLOTS = 8192, LONGEST = 400 };
    static uint32_t seen[SLOTS];
    if (!wxe_error_report()) return;
    uint32_t key = found != 0, units = 0;
    for (; path[units]; ++units) key = (key ^ path[units]) * 0x01000193u;
    key |= 1;
    if (__atomic_exchange_n(&seen[(key >> 1) % SLOTS], key, __ATOMIC_RELAXED) == key) return;
    char line[LONGEST + 24] = "wxe hive: no ", *end = line + 13;
    if (found) __builtin_memcpy(end - 3, "has ", 4), ++end;
    for (uint32_t i = units > LONGEST ? units - LONGEST : 0; i < units; ++i)
        *end++ = path[i] < 0x80 ? (char)path[i] : '?';
    *end++ = '\n', *end = 0;
    OutputDebugStringA(line);
}
__attribute__((noinline)) void WxeSetLastError(uint32_t code) {
    wxe_report_failure(__builtin_return_address(0), code);
    SetLastError(code);
}
