// SPDX-License-Identifier: MIT
// The Windows licensing client is separate from application activation.
// anyOS has no Windows product policy. Do not infer policies or rights
// from arbitrary registry values, filenames or the OS version.
#include "dispatcher.h"

u32 __stdcall GetFileType(uintptr_t);

enum { BAD_ARGUMENT = 0x80070057u, POLICY_MISSING = 0xc004f012u };

u32 WIN(SLGetWindowsInformationDWORD, 8)
    SLGetWindowsInformationDWORD(const u16 *name, u32 *out) {
    if (!name || !*name || !out)
        return BAD_ARGUMENT;
    return POLICY_MISSING;
}

u32 WIN(SLGetWindowsInformation, 16)
    SLGetWindowsInformation(const u16 *name, u32 *kind, u32 *size, void **data) {
    if (!name || !*name || !size || !data)
        return BAD_ARGUMENT;
    if (kind) *kind = 0;
    *size = 0;
    *data = NULL;
    return POLICY_MISSING;
}

// Each open owns two anonymous pipes to an isolated WXE service worker.
// Keep the transport private to this process. A busy slot cannot be closed
// or reused during a request, and the generation rejects stale handles.
typedef uintptr_t Handle;
int __stdcall CreatePipe(Handle *, Handle *, const void *, u32);
#ifdef _M_IX86
#define WxeLicenseStart(in, out) wxe_call(0x302, in, out, 0, 0)
int __stdcall ReadFile(Handle, void *, u32, u32 *, void *);
#else
DISPATCH_IMPORT u32 WxeLicenseStart(u32, u32);
int WxeDispatchRead(Handle, void *, u32, u32 *, void *);
#define ReadFile WxeDispatchRead
#endif
DISPATCH_IMPORT int __stdcall WriteFile(Handle, const void *, u32, u32 *, void *);
DISPATCH_IMPORT int __stdcall CloseHandle(Handle);

enum { RPC_ERROR = 0x800706beu, LIMIT = 32, HELLO = 0x534c4301, CLOSE = 1,
       STATUS = 2, INSTALL = 3, REMOVE = 4, LIST = 5, INFO = 6, PERSIST = 7, PKEY_PROVIDER = 8,
       POLICY = 9, SERVICE_INFO = 10 };
typedef struct {
    u32 busy;
    Handle id, tx, rx;
} Session;
static Session sessions[LIMIT];
static u32 sequence;

static int transfer(Handle fd, void *data, u32 size, int send) {
    unsigned char *p = data;
    while (size) {
        u32 n = 0;
        int ok = send ? WriteFile(fd, p, size, &n, NULL) : ReadFile(fd, p, size, &n, NULL);
        if (!ok || !n || n > size)
            return 0;
        size -= n;
        p += n;
    }
    return 1;
}

static void release(Session *s) {
    __atomic_store_n(&s->busy, 0, __ATOMIC_RELEASE);
}

static void dispose(Session *s) {
    if (s->tx) CloseHandle(s->tx);
    if (s->rx) CloseHandle(s->rx);
    s->id = s->tx = s->rx = 0;
}

u32 WIN(SLOpen, 4) SLOpen(Handle *out) {
    if (!out) return BAD_ARGUMENT;
    *out = 0;
    for (u32 i = 0; i < LIMIT; ++i) {
        Session *s = &sessions[i];
        if (__atomic_exchange_n(&s->busy, 1, __ATOMIC_ACQUIRE)) continue;
        if (s->id) {
            release(s);
            continue;
        }
        Handle in = 0, response = 0;
        u32 magic = 0, tid = 0;
        if (CreatePipe(&in, &s->tx, NULL, 0) && CreatePipe(&s->rx, &response, NULL, 0))
            tid = WxeLicenseStart((u32)in, (u32)response);
        if (in) CloseHandle(in);
        if (response) CloseHandle(response);
        if (!tid || !transfer(s->rx, &magic, 4, 0) || magic != HELLO) {
            dispose(s);
            release(s);
            return RPC_ERROR;
        }
        u32 gen = __atomic_add_fetch(&sequence, 1, __ATOMIC_RELAXED);
        *out = s->id = 0x5c000000u | ((gen & 0x7ffffu) << 5) | i;
        release(s);
        return 0;
    }
    return 0x8007000eu;
}

#ifdef _M_IX86
extern void *malloc(size_t);
extern void free(void *);
#else
DISPATCH_IMPORT uintptr_t GetProcessHeap(void);
DISPATCH_IMPORT void *HeapAlloc(uintptr_t, u32, size_t);
DISPATCH_IMPORT int HeapFree(uintptr_t, u32, void *);
static void *malloc(size_t n) { return HeapAlloc(GetProcessHeap(), 0, n); }
static void free(void *p) { HeapFree(GetProcessHeap(), 0, p); }
#endif
typedef struct { u32 *count; void **ids; } IdList;

static u32 lock_session(Handle id, Session **out) {
    Session *s = &sessions[id % LIMIT];
    if (!id) return BAD_ARGUMENT;
    if (__atomic_exchange_n(&s->busy, 1, __ATOMIC_ACQUIRE)) return 0x800700aau;
    if (s->id != id) {
        release(s);
        return BAD_ARGUMENT;
    }
    *out = s;
    return 0;
}

u32 WIN(SLReArm, 16)
SLReArm(Handle id, const void *app, const void *sku, u32 flags) {
    (void)sku; // Optional product scope.
    if (!app || flags > 1) return BAD_ARGUMENT; // 0 or SL_REARM_REBOOT_REQUIRED
    Session *s;
    u32 status = lock_session(id, &s);
    if (status) return status;
    release(s);
    // No trusted activation provider can perform a rearm.
    return 0xc004f016u; // SL_E_NOT_SUPPORTED
}

u32 WIN(SLSetAuthenticationData, 12)
SLSetAuthenticationData(Handle id, u32 bytes, const void *data) {
    // No supported authentication format. Never read or persist opaque
    // authentication data or transfer it to the document worker.
    Session *s;
    u32 status = lock_session(id, &s);
    if (status) return status;
    release(s);
    if (!!bytes != !!data) return 0x8007000du; // ERROR_INVALID_DATA
    return 0xc004f016u; // SL_E_NOT_SUPPORTED
}

u32 WIN(SLGetAuthenticationResult, 12)
SLGetAuthenticationResult(Handle id, u32 *bytes, void **out) {
    if (!bytes || !out) return BAD_ARGUMENT;
    *bytes = 0;
    *out = NULL;
    Session *s;
    u32 status = lock_session(id, &s);
    if (status) return status;
    release(s);
    return 0xc004f079u; // SL_E_AUTHN_CHALLENGE_NOT_SET
}

static u32 request(Handle id, u32 op, const void *input, u32 size, void *file_id) {
    Session *s;
    u32 status = lock_session(id, &s);
    if (status) return status;
    u32 header[] = {op, size}, result;
    if (!transfer(s->tx, header, sizeof header, 1) ||
        !transfer(s->tx, (void *)input, size, 1) || !transfer(s->rx, &result, 4, 0) ||
        (!result && op == INSTALL && !transfer(s->rx, file_id, 16, 0))) {
        result = RPC_ERROR;
        dispose(s);
    } else if (!result && (op == LIST || op == INFO || op == SERVICE_INFO)) {
        IdList *out = file_id;
        u32 count;
        if (!transfer(s->rx, &count, 4, 0) || !count ||
            (op == LIST ? count > 4096 : count > 8194 || (count & 1))) {
            result = RPC_ERROR;
            dispose(s);
        } else {
            u32 bytes = op == LIST ? count * 16 : count;
            void *ids = malloc(bytes);
            if (!ids || !transfer(s->rx, ids, bytes, 0)) {
                result = ids ? RPC_ERROR : 0x8007000eu;
                if (ids) free(ids);
                dispose(s);
            } else {
                *out->ids = ids;
                *out->count = count;
            }
        }
    } else if (op == CLOSE) {
        dispose(s);
    }
    release(s);
    return result;
}

u32 WIN(SLGetServiceInformation, 20)
SLGetServiceInformation(Handle id, const u16 *name, u32 *kind, u32 *size, void **data) {
    if (!size || !data) return BAD_ARGUMENT;
    if (kind) *kind = 0;
    *size = 0;
    *data = NULL;
    if (!name || !*name) return BAD_ARGUMENT;
    const u16 *keys[] = {L"Version", L"ActivePlugins"};
    unsigned char key = 0;
    for (u32 i = 0; i < 2; ++i) {
        u32 j = 0;
        while (keys[i][j] && keys[i][j] == name[j]) ++j;
        if (!keys[i][j] && !name[j]) key = i + 1;
    }
    IdList out = {size, data};
    u32 result = request(id, SERVICE_INFO, &key, 1, &out);
    if (!result && kind) *kind = key == 2 ? 7 : 1; // REG_MULTI_SZ / REG_SZ
    return result;
}

u32 WIN(SLClose, 4) SLClose(Handle id) {
    return request(id, CLOSE, NULL, 0, NULL);
}

u32 WIN(SLPersistApplicationPolicies, 12)
SLPersistApplicationPolicies(const void *app, const void *sku, u32 flags) {
    if (!app || flags) return BAD_ARGUMENT;
    unsigned char data[32];
    for (unsigned i = 0; i < 16; ++i) {
        data[i] = ((const unsigned char *)app)[i];
        data[i + 16] = sku ? ((const unsigned char *)sku)[i] : 0;
    }
    Handle session;
    u32 result = SLOpen(&session);
    if (result) return result;
    result = request(session, PERSIST, data, sku ? 32 : 16, NULL);
    u32 close = SLClose(session);
    return result ? result : close;
}

u32 WIN(SLLoadApplicationPolicies, 16)
SLLoadApplicationPolicies(const void *app, const void *sku, u32 flags, Handle *out) {
    (void)sku;
    if (!out) return BAD_ARGUMENT;
    *out = 0;
    if (!app || flags) return BAD_ARGUMENT;
    // No trusted issuer has supplied consumed policy data to WXE.
    return 0xc004f072u; // SL_E_APPLICATION_POLICIES_MISSING
}

// Policy contexts are distinct from open SLC sessions. Until a trusted
// policy has been loaded, no handle can name a verified policy context.
u32 WIN(SLGetApplicationPolicy, 20)
SLGetApplicationPolicy(Handle policy, const u16 *name, u32 *type, u32 *bytes, void **out) {
    if (!bytes || !out) return BAD_ARGUMENT;
    if (type) *type = 0;
    *bytes = 0;
    *out = NULL;
    if (!policy || !name || !*name) return BAD_ARGUMENT;
    return 0xc004f073u; // SL_E_APPLICATION_POLICIES_NOT_LOADED
}

u32 WIN(SLUnloadApplicationPolicies, 8)
SLUnloadApplicationPolicies(Handle policy, u32 flags) {
    if (!policy || flags) return BAD_ARGUMENT;
    return 0xc004f073u;
}

u32 WIN(SLGetLicensingStatusInformation, 24)
SLGetLicensingStatusInformation(Handle id, const void *app, const void *sku, const u16 *right,
                                u32 *count, void **status) {
    if (!count || !status || (!app && !sku) || (right && !*right)) return BAD_ARGUMENT;
    *count = 0;
    *status = NULL;
    return request(id, STATUS, sku ? sku : app, 16, NULL);
}

// Query the live worker using the same product selector as the status
// API. A stored document (or a future positive status) does not by itself
// authorize the binding of any right. Only a trusted provider can do so.
u32 WIN(SLConsumeRight, 20)
SLConsumeRight(Handle id, const void *app, const void *sku, const u16 *right, void *reserved) {
    if (!app || reserved || (right && !*right)) return BAD_ARGUMENT;
    u32 result = request(id, STATUS, sku ? sku : app, 16, NULL);
    if (result == (u32)POLICY_MISSING) return 0xc004f015u; // SL_E_PRODUCT_SKU_NOT_INSTALLED
    if (result) return result;
    return 0xc004f013u; // SL_E_RIGHT_NOT_GRANTED
}

// A provider capability query alone must never return a key identifier,
// authorize an operation or change persistent licensing state. No key or
// offline activation data leaves the client process.
static u32 unavailable_key_operation(Handle id) {
    u32 result = request(id, PKEY_PROVIDER, NULL, 0, NULL);
    return result ? result : 0x80004001u;
}

static u32 check_key_provider(Handle id, const u16 *algorithm, const u16 *key, u32 bytes,
                              const void *extra, void *out) {
    if (!out || !algorithm || !*algorithm || !key || !*key || (!!bytes != !!extra))
        return BAD_ARGUMENT;
    return unavailable_key_operation(id);
}

u32 WIN(SLGetPKeyId, 24)
SLGetPKeyId(Handle id, const u16 *algorithm, const u16 *key, u32 bytes,
            const void *extra, void *out) {
    return check_key_provider(id, algorithm, key, bytes, extra, out);
}

u32 WIN(SLInstallProofOfPurchase, 24)
SLInstallProofOfPurchase(Handle id, const u16 *algorithm, const u16 *key, u32 bytes,
                         const void *extra, void *out) {
    // Registration requires a trusted provider as well. A successful query
    // alone must never be treated as a completed key installation.
    return check_key_provider(id, algorithm, key, bytes, extra, out);
}

u32 WIN(SLUninstallProofOfPurchase, 8)
SLUninstallProofOfPurchase(Handle id, const void *key_id) {
    if (!key_id) return BAD_ARGUMENT;
    // A product key is not a license document. Do not remove a document
    // with an equal identifier or infer removal from a provider check.
    return unavailable_key_operation(id);
}

u32 WIN(SLPersistRTSPayloadOverride, 20)
SLPersistRTSPayloadOverride(Handle id, const void *app, const void *sku,
                            const unsigned char *data, u32 bytes) {
    (void)sku; // Optional product scope.
    // slpublic specifies three bytes containing a big-endian 20-bit value.
    if (!app || !data || bytes != 3 || (data[0] & 0xf0)) return BAD_ARGUMENT;
    return unavailable_key_operation(id);
}

u32 WIN(SLGenerateOfflineInstallationId, 12)
SLGenerateOfflineInstallationId(Handle id, const void *sku, u16 **out) {
    if (!out) return BAD_ARGUMENT;
    *out = NULL;
    if (!sku) return BAD_ARGUMENT;
    return unavailable_key_operation(id);
}

u32 WIN(SLDepositOfflineConfirmationId, 16)
SLDepositOfflineConfirmationId(Handle id, const void *sku, const u16 *installation,
                               const u16 *confirmation) {
    if (!sku || !installation || !*installation || !confirmation || !*confirmation)
        return BAD_ARGUMENT;
    return unavailable_key_operation(id);
}

// This session has not acquired a trusted application policy. Check the
// worker rather than interpreting unrelated registry settings as grants.
static u32 query_policy(Handle id, const u16 *name) {
    if (!name || !*name) return BAD_ARGUMENT;
    u32 count = 0;
    while (count < 32768 && name[count]) ++count;
    if (count == 32768) return BAD_ARGUMENT;
    u32 result = request(id, POLICY, name, count * 2, NULL);
    return result ? result : RPC_ERROR; // No value payload in this protocol.
}

u32 WIN(SLGetPolicyInformation, 20)
SLGetPolicyInformation(Handle id, const u16 *name, u32 *type, u32 *bytes, void **out) {
    if (!bytes || !out) return BAD_ARGUMENT;
    if (type) *type = 0;
    *bytes = 0;
    *out = NULL;
    return query_policy(id, name);
}

u32 WIN(SLGetPolicyInformationDWORD, 12)
SLGetPolicyInformationDWORD(Handle id, const u16 *name, u32 *value) {
    if (!value) return BAD_ARGUMENT;
    return query_policy(id, name);
}

u32 WIN(SLInstallLicense, 16) SLInstallLicense(Handle id, u32 n, const void *data, void *file_id) {
    unsigned char ignored[16];
    if (!data || !n || n > 4 * 1024 * 1024) return BAD_ARGUMENT;
    return request(id, INSTALL, data, n, file_id ? file_id : ignored);
}

u32 WIN(SLUninstallLicense, 8) SLUninstallLicense(Handle id, const void *file_id) {
    if (!file_id) return BAD_ARGUMENT;
    return request(id, REMOVE, file_id, 16, NULL);
}

u32 WIN(SLDepositMigrationBlob, 4) SLDepositMigrationBlob(Handle file) {
    if (!file || file == ~(Handle)0 || GetFileType(file) != 1)
        return BAD_ARGUMENT;
    // No trusted migration provider. Never consume a caller's file on failure.
    return 0x80004001u;
}

u32 WIN(SLGetSLIDList, 24)
SLGetSLIDList(Handle id, u32 source, const void *input, u32 target, u32 *count, void **ids) {
    if (!count || !ids) return BAD_ARGUMENT;
    *count = 0;
    *ids = NULL;
    if (source >= 8 || target >= 8) return BAD_ARGUMENT;
    u32 query[6] = {source, target, 0, 0, 0, 0};
    if (input) __builtin_memcpy(query + 2, input, 16);
    IdList out = {count, ids};
    return request(id, LIST, query, sizeof query, &out);
}

u32 WIN(SLGetInstalledProductKeyIds, 16)
SLGetInstalledProductKeyIds(Handle id, const void *sku, u32 *count, void **ids) {
    if (!sku) return BAD_ARGUMENT;
    // Use the worker's SKU-to-key relation, never the license file inventory.
    enum { SL_ID_PRODUCT_SKU = 1, SL_ID_PKEY = 4 };
    return SLGetSLIDList(id, SL_ID_PRODUCT_SKU, sku, SL_ID_PKEY, count, ids);
}

// Document identity belongs to the XrML store. A product/application
// identifier must first resolve through the worker's product registry.
static u32 product_info(Handle id, const void *subject, const u16 *name, u32 *type,
                        u32 *bytes, void **out, int key) {
    if (!bytes || !out) return BAD_ARGUMENT;
    if (type) *type = 0;
    *bytes = 0;
    *out = NULL;
    if (!subject || !name || !*name) return BAD_ARGUMENT;
    u32 result = key ? request(id, PKEY_PROVIDER, NULL, 0, NULL)
                     : request(id, STATUS, subject, 16, NULL);
    // Without a verified metadata provider, never reinterpret an installed
    // license file as a product, application, or product key.
    return result ? result : (u32)POLICY_MISSING;
}

u32 WIN(SLGetProductSkuInformation, 24)
SLGetProductSkuInformation(Handle id, const void *sku, const u16 *name, u32 *type,
                           u32 *bytes, void **out) {
    return product_info(id, sku, name, type, bytes, out, 0);
}

u32 WIN(SLGetApplicationInformation, 24)
SLGetApplicationInformation(Handle id, const void *app, const u16 *name, u32 *type,
                            u32 *bytes, void **out) {
    return product_info(id, app, name, type, bytes, out, 0);
}

u32 WIN(SLGetPKeyInformation, 24)
SLGetPKeyInformation(Handle id, const void *key, const u16 *name, u32 *type,
                     u32 *bytes, void **out) {
    return product_info(id, key, name, type, bytes, out, 1);
}

u32 WIN(SLGetLicenseInformation, 24)
SLGetLicenseInformation(Handle id, const void *license, const u16 *name, u32 *kind,
                        u32 *size, void **data) {
    if (!license || !name || !*name || !size || !data) return BAD_ARGUMENT;
    if (kind) *kind = 0;
    *size = 0;
    *data = NULL;
    const u16 *keys[] = {L"Description", L"LicenseType", L"Version"};
    u32 query[5] = {0};
    __builtin_memcpy(query, license, 16);
    for (u32 i = 0; i < 3; ++i) {
        u32 j = 0;
        while (keys[i][j] && keys[i][j] == name[j]) ++j;
        if (!keys[i][j] && !name[j]) query[4] = i + 1;
    }
    IdList out = {size, data};
    u32 result = request(id, INFO, query, sizeof query, &out);
    if (!result && kind) *kind = 1; // SL_DATA_SZ
    return result;
}

#ifndef _M_IX86
// No trusted plugin host is available. These private SPPC calls have no
// published x86 stack contract. On x64 the caller owns the stack.
u32 WIN(SLRegisterPlugin, 0) SLRegisterPlugin(void) { return 0x80004001u; }
u32 WIN(SLUnregisterPlugin, 0) SLUnregisterPlugin(void) { return 0x80004001u; }
#endif
