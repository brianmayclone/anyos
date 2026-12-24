// SPDX-License-Identifier: MIT
// Read-only operations on the existing WXE worker pipes. The worker can ask
// the client to read the registered PE but cannot load it or run an entrypoint.
#ifdef _M_X64
IMPORT uintptr_t WxeFindResource(uintptr_t, uintptr_t, uintptr_t, unsigned *);
#else
#define WXE_TLB_FILE 0x544c4201u
// A zero length is a rejected file. The worker replies with its normal error
// status, so the caller must keep the response pipe open until it arrives.
static int automation_no_file(unsigned output) {
    const unsigned empty = 0;
    return send_bytes(output, (const Byte *)&empty, sizeof empty);
}
static int automation_file(unsigned input, unsigned output) {
    unsigned count;
    Unit path[260];
    if (!read_bytes(input, &count, sizeof count) || count >= 260 ||
        !read_bytes(input, path, count * 2))
        return 0;
    if (count < 4 || (path[0] != 'C' && path[0] != 'c') || path[1] != ':' || path[2] != '\\')
        return automation_no_file(output);
    for (unsigned i = 3; i < count; ++i)
        if (!path[i] || path[i] == ':' || path[i] == '/') return automation_no_file(output);
    path[count] = 0;
    uintptr_t f = CreateFileW(path, 0x80000000u, 7, NULL, 3, 0, 0);
    if (f == UINTPTR_MAX) return automation_no_file(output);
    uint64_t len;
    int ok = GetFileSizeEx(f, &len) && len >= 32 && len <= 16 * 1024 * 1024;
    if (ok) {
        unsigned left = (unsigned)len;
        ok = send_bytes(output, (const Byte *)&left, sizeof left);
        Byte buf[2048];
        while (ok && left) {
            unsigned n = left < sizeof buf ? left : sizeof buf;
            ok = read_bytes(f, buf, n) && send_bytes(output, buf, n);
            left -= n;
        }
    } else ok = automation_no_file(output);
    CloseHandle(f);
    return ok;
}
#endif

static int read_automation_metadata(const void *iid, unsigned op, void *target, unsigned capacity,
                                    const Byte *resource, unsigned len, const Byte *selector) {
    int server = op != 7 && op != 14;
    unsigned in[2], out[2];
    if (server && (!resource || len < 32 || len > 1024 * 1024)) return 0;
    if (WxePipe(in, 0x10)) return 0;
    if (WxePipe(out, 0x10)) {
        CloseHandle(in[0]);
        CloseHandle(in[1]);
        return 0;
    }
    unsigned tid = WxeMsiStart(in[0], out[1]);
    CloseHandle(in[0]);
    CloseHandle(out[1]);
    const unsigned header[2] = {op, len};
    int ok = tid && send_bytes(in[1], (const Byte *)header, sizeof header) &&
        send_bytes(in[1], iid, 16) &&
        (!selector || send_bytes(in[1], selector, 2)) && send_bytes(in[1], resource, len);
    unsigned size = 0;
#ifdef _M_IX86
    unsigned requested = 0;
#endif
    for (unsigned step = 0; ok && step < 16; ++step) {
        unsigned status;
        if (!read_bytes(out[0], &status, sizeof status)) break;
#ifdef _M_IX86
        if (!server && !requested && status == REG_QUERY) {
            ok = registry_request(out[0], in[1], status);
            continue;
        } else if (!server && !requested && status == WXE_TLB_FILE) {
            requested = 1;
            ok = automation_file(out[0], in[1]);
            if (!ok) {
                // A short read after the length was sent cannot be reframed.
                // Signal EOF to receive(), then consume its failure status.
                CloseHandle(in[1]);
                read_bytes(out[0], &status, sizeof status);
                CloseHandle(out[0]);
                return 0;
            }
            continue;
        }
        if (!server && !requested) break;
#endif
        if (!status && read_bytes(out[0], &size, sizeof size) &&
            size && size <= capacity && read_bytes(out[0], target, size)) break;
        size = 0;
        break;
    }
    CloseHandle(in[1]);
    CloseHandle(out[0]);
    return (int)size;
}

static int read_broker_metadata(const void *iid, int server, void *target, unsigned capacity,
                                const Byte *selector) {
    if (!iid || !target || !capacity) return 0;
    unsigned len = 0;
    const Byte *resource = NULL;
#ifdef _M_X64
    // The PE64 server prefers its embedded library to a sibling file. Keep the
    // resource address pointer-sized until its bytes enter the worker pipe.
    if (!server) return 0;
    resource = (const Byte *)WxeFindResource(0, (uintptr_t)L"TYPELIB", 1, &len);
#else
    if (server) {
        resource = (const Byte *)wxe_call(0x2a2, 0, (uintptr_t)L"TYPELIB", 1, (uintptr_t)&len);
    }
#endif
#ifdef _M_X64
    Byte *owned = NULL;
    if (!resource && !selector) resource = owned = server_library(&len);
#endif
    unsigned op = selector ? (server ? 13u : 14u) : (server ? 6u : 7u);
    int result = read_automation_metadata(iid, op, target, capacity, resource, len, selector);
#ifdef _M_X64
    free(owned);
#endif
    return result;
}

int wxe_automation_read(const void *iid, int server, void *target, unsigned capacity) {
    return read_broker_metadata(iid, server, target, capacity, NULL);
}

int wxe_callback_read(const void *iid, int server, unsigned slot, unsigned index,
                      void *target, unsigned capacity) {
    // Broker metadata has at most 64 slots and eight parameters per method.
    if (slot < 7 || slot >= 64 || index >= 8 || capacity <= 16) return 0;
    const Byte selector[2] = {(Byte)slot, (Byte)index};
    int n = read_broker_metadata(iid, server, target, capacity, selector);
    return n > 16 ? n : 0;
}

// The TYPELIB resource of a module in this process. Metadata supplied by a
// peer is never used for direct calls.
static const Byte *module_library(uintptr_t module, unsigned *len) {
    *len = 0;
#ifdef _M_X64
    return (const Byte *)WxeFindResource(module, (uintptr_t)L"TYPELIB", 1, len);
#else
    return (const Byte *)wxe_call(0x2a2, module, (uintptr_t)L"TYPELIB", 1, (uintptr_t)len);
#endif
}
int wxe_module_type_metadata(uintptr_t module, const void *iid, void *target, unsigned capacity) {
    unsigned len;
    const Byte *resource = module_library(module, &len);
    return read_automation_metadata(iid, 15u, target, capacity, resource, len, NULL);
}

// The caller owns the bytes of a library that is registered on this system.
int wxe_library_metadata(const void *data, unsigned len, const void *iid, unsigned op, void *target, unsigned capacity) {
    return read_automation_metadata(iid, op, target, capacity, data, len, NULL);
}

#ifdef _M_IX86
int wxe_type_metadata(const void *iid, void *target, unsigned capacity) {
    unsigned len;
    const Byte *resource = module_library(0, &len);
    return read_automation_metadata(iid, 12u, target, capacity, resource, len, NULL);
}

// A component loaded into this process describes its own interfaces, also
// when the program that loaded it has a type library or none at all.
unsigned wxe_module_at(unsigned index);
#include "win32/automation_registered.h"
static int read_local_metadata(const void *iid, unsigned op, void *target, unsigned capacity) {
    if (!iid || !target || !capacity) return 0;
    const Byte *asked = NULL;
    unsigned asked_len = 0;
    for (unsigned i = 0, module = 0;; module = wxe_module_at(i++)) {
        if (i && !module) return wxe_registered_interface(iid, op, target, capacity);
        unsigned len;
        const Byte *resource = module_library(module, &len);
        // Installers load the same component again and again.
        int same = asked && len == asked_len;
        for (unsigned j = 0; same && resource && j < len; ++j) same = resource[j] == asked[j];
        if (same) continue;
        if (resource) asked = resource, asked_len = len;
        int n = resource ? read_automation_metadata(iid, op, target, capacity, resource, len, NULL) : 0;
        if (n) return n;
    }
}
int wxe_automation_read_local(const void *iid, void *target, unsigned capacity) {
    return read_local_metadata(iid, 11u, target, capacity);
}
// For sta_shape.c. Knows more signatures, but only of MSFT libraries.
int wxe_apartment_metadata(const void *iid, void *target, unsigned capacity) {
    return read_local_metadata(iid, 16u, target, capacity);
}
#endif
