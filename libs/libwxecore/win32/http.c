// SPDX-License-Identifier: MIT
// Internet settings are local to the current WXE user. A query never
// evaluates an auto-config script or connects to a proxy.
#include "runtime.h"
void *malloc(size_t);
void free(void *);
long __stdcall RegGetValueW(u32, const u16 *, const u16 *, u32, u32 *, void *, u32 *);

static const u16 settings[] = L"Software\\Microsoft\\Windows\\CurrentVersion\\Internet Settings";
static int fail(u32 code) {
    SetLastError(code);
    return 0;
}
static int read_value(const u16 *name, u32 type, void *out, u32 *size) {
    return RegGetValueW(0x80000001u, settings, name, type, NULL, out, size);
}
static int read_string(const u16 *name, u16 **out, int *present) {
    u32 n = 0;
    int err = read_value(name, 2, NULL, &n);
    if (err == 2 || err == 3)
        return 0;
    if (err)
        return err;
    if (n > 65536 || (n & 1))
        return 13;
    *present = 1;
    if (!n)
        return 0;
    u16 *p = malloc(n + 2);
    if (!p)
        return 8;
    err = read_value(name, 2, p, &n);
    if (err || (n & 1) || !*p) {
        free(p);
        return err ? err : ((n & 1) ? 13 : 0);
    }
    p[n / 2] = 0;
    *out = p;
    return 0;
}
typedef struct {
    int detect;
    u16 *url, *proxy, *bypass;
} Config;
int WIN(WinHttpGetIEProxyConfigForCurrentUser, 4) WinHttpGetIEProxyConfigForCurrentUser(Config *out) {
    if (!out)
        return fail(87);
    *out = (Config){0};
    Config config = {0};
    int present = 0;
    u32 enabled = 0, detect = 0, n = 4;
    int err = read_value(L"ProxyEnable", 16, &enabled, &n);
    if (!err)
        present = 1;
    else if (err != 2 && err != 3)
        return fail(err);
    n = 4;
    err = read_value(L"AutoDetect", 16, &detect, &n);
    if (!err)
        present = 1;
    else if (err != 2 && err != 3)
        return fail(err);
    config.detect = detect != 0;
    err = read_string(L"AutoConfigURL", &config.url, &present);
    if (!err && enabled)
        err = read_string(L"ProxyServer", &config.proxy, &present);
    if (!err && enabled)
        err = read_string(L"ProxyOverride", &config.bypass, &present);
    if (err || !present) {
        free(config.url);
        free(config.proxy);
        free(config.bypass);
        return fail(err ? err : 2);
    }
    *out = config;
    return 1;
}
void *WIN(GlobalFree, 4) GlobalFree(void *p) {
    if (p)
        free(p);
    return NULL;
}
