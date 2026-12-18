// SPDX-License-Identifier: MIT
// WinVerifyTrust for file-based Authenticode. No UI, catalog lookup or
// provider callbacks. A result other than zero is always a failed check.
#include "runtime.h"
#include "authenticode.h"

extern int __stdcall ReadFile(u32, void *, u32, u32 *, void *);
extern u32 __stdcall CreateFileW(const u16 *, u32, u32, const void *, u32, u32, u32);
extern int __stdcall GetFileSizeEx(u32, int64_t *);
extern int __stdcall CloseHandle(u32);
extern int memcmp(const void *, const void *, size_t);
extern void *malloc(size_t);
extern void free(void *);
extern void __stdcall GetSystemTime(u16 *);

typedef struct {
    u32 size;
    const u16 *path;
    u32 file, subject;
} FileInfo;
typedef struct {
    u32 size, policy, sip, ui, revocation, choice;
    const FileInfo *file;
    u32 action, state, url, flags, context, settings;
} Trust;
_Static_assert(sizeof(Trust) == 52 && sizeof(FileInfo) == 16, "WINTRUST_DATA32");

static int read_exact(void *file, void *target, u32 n) {
    for (u32 pos = 0; pos < n;) {
        u32 count;
        if (!ReadFile(U(file), (u8 *)target + pos, n - pos, &count, NULL) || !count || count > n - pos)
            return 0;
        pos += count;
    }
    return 1;
}

static void load_root(AuthStore *store) {
    // Optional per-profile trust material. The verifier checks the entire
    // DER fingerprint independently before using it as a trust anchor.
    u32 root = CreateFileW(L"C:\\Windows\\WXETrust\\msroot2010.crt", 0x80000000u, 1, NULL, 3, 0, 0);
    if (root == UINT32_MAX)
        return;
    int64_t n;
    if (GetFileSizeEx(root, &n) && n > 0 && n <= 16384) {
        u8 *bytes = malloc((u32)n);
        if (bytes && read_exact(PTR(root), bytes, (u32)n))
            store->root = (Bytes){bytes, (u32)n};
        else
            free(bytes);
    }
    CloseHandle(root);
    u16 t[8] = {0};
    GetSystemTime(t);
    store->now.date = t[0] * 10000u + t[1] * 100u + t[3];
    store->now.clock = t[4] * 10000u + t[5] * 100u + t[6];
}

u32 WIN(WinVerifyTrust, 12) WinVerifyTrust(u32 window, const void *action, Trust *data) {
    (void)window;
    static const u32 generic_v2[] = {0x00aac56b, 0x11d0cd44, 0xc000c28c, 0xee95c24f};
    if (!action || memcmp(action, generic_v2, sizeof generic_v2))
        return 0x800b0002; // TRUST_E_ACTION_UNKNOWN
    if (!data || (data->size != 48 && data->size != 52))
        return 0x80070057;
    if (data->action == 2) // WTD_STATEACTION_CLOSE, nothing retained on failure
        return data->state ? 0x80070006 : 0;
    if (data->choice != 1 || data->action > 1 || data->state || data->policy || data->sip ||
        (data->size == 52 && data->settings))
        return AUTH_UNSUPPORTED;
    const FileInfo *info = data->file;
    if (!info || info->size != sizeof *info || !info->path || !*info->path)
        return 0x80070057;
    if (info->file || info->subject)
        return AUTH_UNSUPPORTED;
    u32 handle = CreateFileW(info->path, 0x80000000u, 1, NULL, 3, 0, 0);
    if (handle == UINT32_MAX)
        return AUTH_NOT_READABLE;
    int64_t size;
    u32 status = AUTH_NOT_READABLE;
    if (GetFileSizeEx(handle, &size) && size >= 0 && size <= UINT32_MAX) {
        AuthStore store = {0};
        load_root(&store);
        status = auth_file(PTR(handle), read_exact, (u32)size, &store);
        free((void *)store.root.p);
    }
    CloseHandle(handle);
    return status;
}
