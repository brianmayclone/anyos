// SPDX-License-Identifier: MIT
// Extended service registry data shared between the two PE architectures.
#pragma once
enum { READ_CONTROL = 0x20000, WRITE_DAC = 0x40000, CHANGE_CONFIG = 2,
       DACL_INFO = 4, DESCRIPTION = 1, INVALID_SD = 1338, CHECK_ACL = 1 };

static u32 check_descriptor(void *data, u32 size, u32 *access) {
    return WxeService(CHECK_ACL, (Handle)data, size, (Handle)access);
}

// RegSetValueExW publishes one complete binary value atomically. Read it
// into a private buffer and check its actual length, including every ACE,
// before computing grants or copying bytes to a Windows caller.
static u32 read_descriptor(Handle key, void *data, u32 *bytes, u32 *allowed) {
    u32 type;
    *bytes = MAX_CONFIG;
    long err = RegQueryValueExW(key, L"Security", NULL, &type, data, bytes);
    if (err)
        return err;
    if (type != 3)
        return INVALID_SD;
    return check_descriptor(data, *bytes, allowed);
}
static int service_acl(Handle key, u32 *access) {
    Handle heap = GetProcessHeap();
    void *data = HeapAlloc(heap, 0, MAX_CONFIG);
    if (!data)
        return fail(8);
    u32 size, err = read_descriptor(key, data, &size, access);
    HeapFree(heap, 0, data);
    if (err == 2) {
        // No explicit DACL. The built-in machine policy still applies.
        *access = UINT32_MAX;
        return 1;
    }
    return err ? fail(err) : 1;
}

int WIN(SetServiceObjectSecurity, 12)
SetServiceObjectSecurity(Handle h, u32 info, const u32 *sd) {
    u16 name[MAX_NAME + 1];
    if (!lookup(h, SERVICE, 0, name))
        return 0;
    if (info != DACL_INFO)
        return fail(UNSUPPORTED);
    if (!sd || (sd[0] & 0x0004ffff) != 0x00040001)
        return fail(INVALID_SD);
    // Only an administrator, who owns the machine services, or WRITE_DAC holders
    // can replace the DACL. Never widen permissions on an existing handle.
    u32 identity;
    if (!principal(&identity))
        return fail(DENIED);
    if (!administrator(identity) && !lookup(h, SERVICE, WRITE_DAC, NULL))
        return 0;
    // The list follows in the same block, or a pointer leads to it.
    const int block = sd[0] >> 31;
    const uint8_t *acl = block ? (sd[4] ? (const uint8_t *)sd + sd[4] : NULL)
                               : ((const uint8_t *const *)sd)[4];
    u32 bytes = 20;
    if (acl) {
        if (block && (sd[4] < 20 || sd[4] % 4 || sd[4] > MAX_CONFIG - 8))
            return fail(INVALID_SD);
        u32 n = acl[2] | ((u32)acl[3] << 8);
        if (n < 8 || n > MAX_CONFIG - (block ? sd[4] : 20))
            return fail(INVALID_SD);
        bytes += n;
    }
    Handle heap = GetProcessHeap();
    u32 *copy = HeapAlloc(heap, 8, bytes);
    if (!copy)
        return fail(8);
    // Project the requested DACL only, without owner, group or SACL.
    copy[0] = (sd[0] & 0x150c0000u) | 0x80000001u;
    if (acl) {
        copy[4] = 20;
        __builtin_memcpy(copy + 5, acl, bytes - 20);
    }
    u32 allowed, err = check_descriptor(copy, bytes, &allowed);
    if (!err) {
        Handle key;
        if (!open_key(name, 2, &key))
            err = GetLastError();
        else {
            err = RegSetValueExW(key, L"Security", 0, 3, copy, bytes);
            RegCloseKey(key);
        }
    }
    HeapFree(heap, 0, copy);
    return err ? fail(err) : 1;
}

int WIN(QueryServiceObjectSecurity, 20)
QueryServiceObjectSecurity(Handle h, u32 info, void *out, u32 cap, u32 *need) {
    u16 name[MAX_NAME + 1];
    if (!lookup(h, SERVICE, READ_CONTROL, name))
        return 0;
    if (info != DACL_INFO)
        return fail(UNSUPPORTED);
    if (!need)
        return fail(INVALID);
    Handle key;
    if (!service_key(name, &key))
        return 0;
    Handle heap = GetProcessHeap();
    void *data = HeapAlloc(heap, 0, MAX_CONFIG);
    u32 size, allowed, err = data ? read_descriptor(key, data, &size, &allowed) : 8;
    RegCloseKey(key);
    // Without a list of its own a service has the one that Windows gives:
    // SYSTEM, administrators, and interactive and service logons that may query.
    static const u32 usual[] = {
        0x80040001, 0, 0, 0, 20, 0x005c0002, 4,
        0x00140000, 0x000201fd, 0x00000101, 0x05000000, 18,
        0x00180000, 0x000f01ff, 0x00000201, 0x05000000, 32, 544,
        0x00140000, 0x0002018d, 0x00000101, 0x05000000, 4,
        0x00140000, 0x0002018d, 0x00000101, 0x05000000, 6};
    _Static_assert(sizeof usual == 20 + 0x5c, "size of the list");
    if (err == 2) {
        size = sizeof usual;
        __builtin_memcpy(data, usual, size);
        err = 0;
    }
    if (!err) {
        *need = size;
        if (cap < size)
            err = SMALL;
        else if (!out)
            err = INVALID;
        else
            __builtin_memcpy(out, data, size);
    }
    if (data)
        HeapFree(heap, 0, data);
    return err ? fail(err) : 1;
}

long __stdcall RegDeleteValueW(Handle, const u16 *);
#include "service_recovery.h"
int WIN(ChangeServiceConfig2W, 12)
ChangeServiceConfig2W(Handle h, u32 level, const void *input) {
    u16 name[MAX_NAME + 1];
    if (!lookup(h, SERVICE, CHANGE_CONFIG, name))
        return 0;
    if (level >= FAILURE_ACTIONS && level <= FAILURE_FLAG)
        return change_recovery(h, name, level, input);
    if (level != DESCRIPTION)
        return fail(UNSUPPORTED);
    if (!input || !*(const u16 *const *)input)
        return 1; // Documented no-op for a null description.
    const u16 *text = *(const u16 *const *)input;
    if (length(text, MAX_CONFIG / 2) >= (MAX_CONFIG - 8) / 2)
        return fail(INVALID);
    Handle key;
    if (!open_key(name, 2, &key))
        return 0;
    long err = *text ? text_value(key, L"Description", 1, text) : RegDeleteValueW(key, L"Description");
    RegCloseKey(key);
    return err && (*text || err != 2) ? fail(err) : 1;
}
int WIN(QueryServiceConfig2W, 20)
QueryServiceConfig2W(Handle h, u32 level, u16 **out, u32 cap, u32 *need) {
    u16 name[MAX_NAME + 1];
    if (!lookup(h, SERVICE, QUERY_CONFIG, name))
        return 0;
    if (level >= FAILURE_ACTIONS && level <= FAILURE_FLAG)
        return query_recovery(name, level, out, cap, need);
    if (level != DESCRIPTION)
        return fail(UNSUPPORTED);
    if (!need)
        return fail(INVALID);
    Handle key;
    if (!service_key(name, &key))
        return 0;
    Handle heap = GetProcessHeap();
    u16 *tmp = HeapAlloc(heap, 0, MAX_CONFIG), *text;
    u32 size = sizeof *out;
    int ok = tmp && config_text(key, L"Description", tmp, &size, &text, 0);
    u32 err = !tmp ? 8 : !ok ? GetLastError() : 0;
    RegCloseKey(key);
    if (!err) {
        *need = size;
        if (cap < size)
            err = SMALL;
        else if (!out)
            err = INVALID;
        else {
            *out = text ? (u16 *)(out + 1) : NULL;
            if (text)
                __builtin_memcpy(*out, text, size - sizeof *out);
        }
    }
    if (tmp)
        HeapFree(heap, 0, tmp);
    return err ? fail(err) : 1;
}
