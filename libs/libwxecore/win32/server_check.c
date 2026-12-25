// SPDX-License-Identifier: MIT
// Certificates of servers are judged outside of the Windows program, by the
// native helper that also carries its HTTP requests (src/http_certificate.rs).
#include "dispatcher.h"
#include "server_check.h"
typedef uintptr_t Handle;
int __stdcall CreatePipe(Handle *, Handle *, void *, u32);
DISPATCH_IMPORT int __stdcall CloseHandle(Handle);
DISPATCH_IMPORT int __stdcall WriteFile(Handle, const void *, u32, u32 *, void *);
#ifdef _M_IX86
#define WxeHttpStart(in, out) wxe_call(0x2ad, in, out, 0, 0)
int __stdcall ReadFile(Handle, void *, u32, u32 *, void *);
#else
DISPATCH_IMPORT u32 WxeHttpStart(u32, u32);
int WxeDispatchRead(Handle, void *, u32, u32 *, void *);
#define ReadFile WxeDispatchRead
#endif

static int put(Handle pipe, const void *data, u32 size) {
    for (u32 n = 0; size; size -= n, data = (const uint8_t *)data + n)
        if (!WriteFile(pipe, data, size, &n, NULL) || !n || n > size) return 0;
    return 1;
}
static int get(Handle pipe, void *data, u32 size) {
    for (u32 n = 0; size; size -= n, data = (uint8_t *)data + n)
        if (!ReadFile(pipe, data, size, &n, NULL) || !n || n > size) return 0;
    return 1;
}

int wxe_check_server(const uint8_t *chain, uint32_t size, const char *host) {
    u32 name = 0;
    while (host[name]) ++name;
    if (!size || size > 65536 || name > 253) return SERVER_UNCHECKED;
    Handle in, tx, rx, out;
    if (!CreatePipe(&in, &tx, NULL, 0)) return SERVER_UNCHECKED;
    if (!CreatePipe(&rx, &out, NULL, 0)) {
        CloseHandle(in);
        CloseHandle(tx);
        return SERVER_UNCHECKED;
    }
    u32 helper = (u32)WxeHttpStart((u32)in, (u32)out);
    CloseHandle(in);
    CloseHandle(out);
    u32 words[12] = {0x31435857, name, size, 0, 0, 0, 0, 0, 0, 0, 0, 0};
    int code = SERVER_UNCHECKED, answered = helper && put(tx, words, sizeof words) && put(tx, host, name) &&
        put(tx, chain, size);
    CloseHandle(tx);
    if (answered && !get(rx, &code, sizeof code)) code = SERVER_UNCHECKED;
    CloseHandle(rx);
    return code > 0 ? SERVER_UNCHECKED : code;
}
