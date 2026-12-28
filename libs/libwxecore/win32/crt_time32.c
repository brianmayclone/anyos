// SPDX-License-Identifier: MIT
// C runtime of PE32 and PE32+: times of 32 bits, which end in 2038.
#include "dispatcher.h"
#define CRT __declspec(dllexport)
typedef struct Time Time;
DISPATCH_IMPORT int *_errno(void);
int64_t _time64(int64_t *);
int64_t _mktime64(Time *);
Time *_localtime64(const int64_t *);
Time *_gmtime64(const int64_t *);

static int failed(int code) {
    *_errno() = code;
    return -1;
}

CRT int _time32(int *out) {
    const int64_t now = _time64(NULL);
    const int t = now > INT32_MAX ? -1 : (int)now;
    if (out) *out = t;
    return t;
}
CRT Time *_localtime32(const int *t) {
    const int64_t wide = t ? *t : -1;
    return _localtime64(&wide);
}
CRT Time *_gmtime32(const int *t) {
    const int64_t wide = t ? *t : -1;
    return _gmtime64(&wide);
}
CRT int _mktime32(Time *t) {
    const int64_t wide = _mktime64(t);
    return wide > INT32_MAX ? failed(22) : (int)wide;
}
CRT double _difftime32(int end, int start) { return end < 0 || start < 0 ? failed(22), 0 : (double)end - start; }
