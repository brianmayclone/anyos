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
static char *com_guid_text(char *at, const Guid *id) {
    static const char digits[] = "0123456789abcdef";
    static const uint8_t order[] = {3, 2, 1, 0, 5, 4, 7, 6, 8, 9, 10, 11, 12, 13, 14, 15};
    *at++ = '{';
    for (unsigned i = 0; i < 16; ++i) {
        if (i == 4 || i == 6 || i == 8 || i == 10) *at++ = '-';
        *at++ = digits[id->bytes[order[i]] >> 4];
        *at++ = digits[id->bytes[order[i]] & 15];
    }
    *at++ = '}';
    return at;
}
static char *com_hex(char *at, uint32_t value) {
    for (int shift = 28; shift >= 0; shift -= 4) *at++ = "0123456789abcdef"[value >> shift & 15];
    return at;
}

// Keep the requested interface and thread on the same line as the class.
// A concurrent activation may otherwise appear between the two messages.
static void com_missing(const Guid *id, const Guid *iid, uint32_t context) {
    char line[160] = "wxe com: class ";
    char *at = com_guid_text(line + sizeof("wxe com: class ") - 1, id);
    for (const char *s = " is not registered, context "; *s; ++s) *at++ = *s;
    at = com_hex(at, context);
    for (const char *s = " interface "; *s; ++s) *at++ = *s;
    at = com_guid_text(at, iid);
    *at++ = ' ', *at++ = 'T';
    uint32_t tid = GetCurrentThreadId();
    char reverse[10];
    unsigned n = 0;
    do { reverse[n++] = '0' + tid % 10; } while ((tid /= 10));
    while (n) *at++ = reverse[--n];
    *at++ = '\n', *at = 0;
    OutputDebugStringA(line);
}
static void com_log(const char *what, const Guid *id, const char *problem, uint32_t hr) {
    char line[160] = "wxe com: ", *at = line + 9;
    while (*what && at < line + 40) *at++ = *what++;
    *at++ = ' ';
    at = com_guid_text(at, id);
    *at++ = ' ';
    while (*problem && at < line + 140) *at++ = *problem++;
    if (hr) {
        *at++ = ' ';
        at = com_hex(at, hr);
    }
    *at++ = '\n', *at = 0;
    OutputDebugStringA(line);
}
