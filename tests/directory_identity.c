// Exercise the shared Win32 account formatting code with an isolated caller.
#include <assert.h>
#include <stdint.h>
#include <string.h>
#define EXPORT
#include "../libs/libwxecore/identity.h"

static int domain;
static u32 error;
void SetLastError(u32 code) { error = code; }
int MultiByteToWideChar(u32 cp, u32 flags, const char *s, int len, u16 *dst, int cap) {
    (void)cp; (void)flags; (void)len;
    int count = (int)strlen(s) + 1;
    if (dst) {
        assert(cap >= count);
        for (int i = 0; i < count; i++) dst[i] = s[i];
    }
    return count;
}
u32 WxeLocalHostName(char *out, u32 n) { assert(n >= 5); memcpy(out, "local", 5); return 5; }
u32 WxeLocalUserName(char *out, u32 n) {
    static const char identity[] = "alice@lab.test\0LAB";
    if (n == 0x80000100u) {
        if (!domain) return 0;
        memcpy(out, identity, sizeof identity - 1);
        return sizeof identity - 1;
    }
    assert(n >= 5); memcpy(out, "alice", 5); return 5;
}
static void expect(int format, const char *wanted) {
    u16 result[64];
    u32 count = 0;
    assert(!GetUserNameExW(format, NULL, &count));
    assert(error == 234 && count == strlen(wanted) + 1);
    assert(GetUserNameExW(format, result, &count));
    assert(count == strlen(wanted));
    for (u32 i = 0; i <= count; i++) assert(result[i] == wanted[i]);
}
int main(void) {
    u32 count = 64;
    u16 result[64];
    expect(2, "LOCAL\\alice");
    assert(!GetUserNameExW(8, result, &count) && error == 1332);
    domain = 1;
    expect(2, "LAB\\alice");
    expect(8, "alice@lab.test");
    assert(GetUserNameW(result, &count) && count == 6 && result[5] == 0);
    return 0;
}
