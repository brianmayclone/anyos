// SPDX-License-Identifier: MIT
// Messages for the debugger output that name a class or an interface, like
// the loader names missing DLLs. They tell why a COM call failed.
#pragma once
// A call that crossed an apartment and failed, in the runtime or in the
// server. Every kind of failure is reported once per process.
void wxe_com_call_failed(const void *iid, uint32_t method, uint32_t hr);
// A call that succeeded, for `wxe run --env WXE_ERRORS=1`.
// `shape` describes the parameters.
void wxe_com_call_done(const void *iid, uint32_t method, uint32_t hr, const char *shape);
static void com_log(const char *what, const Guid *id, const char *problem, uint32_t hr) {
    static const char digits[] = "0123456789abcdef";
    static const uint8_t order[] = {3, 2, 1, 0, 5, 4, 7, 6, 8, 9, 10, 11, 12, 13, 14, 15};
    char line[160] = "wxe com: ", *at = line + 9;
    while (*what && at < line + 40) *at++ = *what++;
    *at++ = ' ', *at++ = '{';
    for (unsigned i = 0; i < 16; ++i) {
        if (i == 4 || i == 6 || i == 8 || i == 10) *at++ = '-';
        *at++ = digits[id->bytes[order[i]] >> 4];
        *at++ = digits[id->bytes[order[i]] & 15];
    }
    *at++ = '}', *at++ = ' ';
    while (*problem && at < line + 140) *at++ = *problem++;
    if (hr) {
        *at++ = ' ';
        for (int shift = 28; shift >= 0; shift -= 4) *at++ = digits[hr >> shift & 15];
    }
    *at++ = '\n', *at = 0;
    OutputDebugStringA(line);
}
