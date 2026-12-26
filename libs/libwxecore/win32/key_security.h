// SPDX-License-Identifier: MIT
// Security of registry keys. ../registry_security.h stores the lists and asks
// here what they permit. Administrators and the system always have full
// access, so a list that says otherwise is refused, as is one that names other
// accounts. Ordinary accounts get what the list grants them in HKLM.
enum {
    KEY_OBJECT = 4, KEY_OBJECT_32 = 12, KEY_OBJECT_64 = 13, KEY_FULL = 0xf003f, KEY_READING = 0x20019,
    KEY_MACHINE = 1, KEY_ABOVE = 2, KEY_PROTECTED = 4, KEY_FIXED = 8, KEY_LIST_MAX = 1024,
    ACE_CHILDREN = 2, ACE_ONCE = 4, ACE_ONLY_BELOW = 8,
    KEY_DACL = 4, KEY_UNPROTECT = 0x20000000, KEY_PROTECT = 0x80000000,
};
int wxe_key_list(uintptr_t, u32, int, void *, u32 *, u32 *);
int wxe_key_store(uintptr_t, const void *, u32, u32);
#ifdef _M_IX86
long __stdcall RegOpenKeyExW(uintptr_t, const u16 *, u32, u32, uintptr_t *);
long __stdcall RegCloseKey(uintptr_t);
#else
__declspec(dllexport) long RegOpenKeyExW(uintptr_t, const u16 *, u32, u32, uintptr_t *);
__declspec(dllexport) long RegCloseKey(uintptr_t);
#endif

static u32 key_mask(u32 mask) {
    u32 out = mask & 0x1f003f;
    if (mask & 0x10000000) out |= KEY_FULL;
    if (mask & 0xa0000000) out |= KEY_READING;
    if (mask & 0x40000000) out |= 0x20006;
    return out;
}
enum { WHO_ADMINS = 1, WHO_SYSTEM, WHO_USERS, WHO_OWNER, WHO_NOBODY, WHO_OTHER };
static u32 key_trustee(const u8 *id, u32 principal) {
    const u32 *w = (const u32 *)id;
    u32 first = w[1] >> 24, one = (w[0] & 0xffff) == 0x101, two = (w[0] & 0xffff) == 0x201;
    if (w[0] >> 16 || (w[1] & 0xffffff)) return WHO_OTHER;
    if (two && first == 5 && w[2] == 32) return w[3] == 544 ? WHO_ADMINS : w[3] == 545 ? WHO_USERS : WHO_OTHER;
    if (two && first == 22 && w[2] == 1) return w[3] == (principal & 65535) ? WHO_OWNER : WHO_OTHER;
    // No program here runs in an app container or with a restricted SID.
    if (first == 15 || (one && first == 5 && w[2] == 12)) return WHO_NOBODY;
    if (one && first == 5) return w[2] == 18 ? WHO_SYSTEM : w[2] == 4 || w[2] == 11 ? WHO_USERS : WHO_OTHER;
    if (one && first == 1 && !w[2]) return WHO_USERS;
    if (one && first == 3 && !w[2]) return WHO_NOBODY; // CREATOR OWNER, an administrator in HKLM
    return WHO_OTHER;
}
// Rights of one kind of trustee, on the key or on those below it
static u32 key_granted(const WxeAcl *acl, u32 who, int child, u32 principal) {
    const u8 *ace = (const u8 *)(acl + 1);
    u32 mask = 0;
    for (u32 i = 0; i < acl->count; ++i, ace += ace_bytes(ace))
        if (child ? ace[1] & ACE_CHILDREN : !(ace[1] & ACE_ONLY_BELOW))
            if (key_trustee(ace + 8, principal) == who) mask |= key_mask(*(const u32 *)(ace + 4));
    return mask;
}
u32 wxe_key_users(const void *list, int child) { return key_granted(list, WHO_USERS, child, 0); }

static u32 key_list_error(const WxeAcl *acl, int machine, u32 principal) {
    if (!acl) return 50; // Full access for everyone
    if (!acl_position((WxeAcl *)acl, acl->count)) return 1336;
    const u8 *ace = (const u8 *)(acl + 1);
    for (u32 i = 0; i < acl->count; ++i, ace += ace_bytes(ace)) {
        if (ace[0] || (ace[1] & ACE_ONCE)) return 50;
        if (ace_bytes(ace) < 16 || !IsValidSid(ace + 8) || ace_bytes(ace) < 8 + GetLengthSid(ace + 8)) return 1336;
        if (key_trustee(ace + 8, principal) == WHO_OTHER) return 50;
    }
    for (int child = 0; child < 2; ++child) {
        u32 users = key_granted(acl, WHO_USERS, child, principal);
        if ((key_granted(acl, WHO_ADMINS, child, principal) & KEY_FULL) != KEY_FULL ||
            (key_granted(acl, WHO_SYSTEM, child, principal) & KEY_FULL) != KEY_FULL) return 50;
        // Reading is open to all in HKLM. HKCU belongs to its user alone.
        if (machine ? (users & KEY_READING) != KEY_READING : users) return 50;
        if (!machine && (principal & 65535) &&
            (key_granted(acl, WHO_OWNER, child, principal) & KEY_FULL) != KEY_FULL) return 50;
    }
    return 0;
}

static void add_key_ace(WxeAcl *acl, const void *id, u32 length, u32 flags, u32 mask) {
    u8 *ace = (u8 *)acl + acl->bytes;
    *(u32 *)ace = flags << 8 | (8 + length) << 16;
    *(u32 *)(ace + 4) = mask;
    __builtin_memcpy(ace + 8, id, length);
    acl->bytes = (u16)(acl->bytes + 8 + length);
    ++acl->count;
}
static void system_sid(u32 *out) {
    sid(out, 5, 18, 0);
    out[0] = 0x101;
}
static void default_key_list(WxeAcl *acl, int machine, u32 principal) {
    u32 id[4];
    *acl = (WxeAcl){2, 0, sizeof *acl, 0, 0};
    if (machine) sid(id, 5, 32, 545);
    else sid(id, 22, 1, principal & 65535);
    add_key_ace(acl, id, 16, ACE_CHILDREN, machine ? KEY_READING : KEY_FULL);
    sid(id, 5, 32, 544);
    add_key_ace(acl, id, 16, ACE_CHILDREN, KEY_FULL);
    system_sid(id);
    add_key_ace(acl, id, 12, ACE_CHILDREN, KEY_FULL);
}
// Append what `from` passes on to a key below it.
static int pass_on(WxeAcl *to, const WxeAcl *from) {
    const u8 *ace = (const u8 *)(from + 1);
    for (u32 i = 0; i < from->count; ++i, ace += ace_bytes(ace)) {
        if (!(ace[1] & ACE_CHILDREN)) continue;
        if (to->bytes + ace_bytes(ace) > KEY_LIST_MAX) return 0;
        add_key_ace(to, ace + 8, ace_bytes(ace) - 8, (ace[1] & 3u) | ACE_INHERITED, *(const u32 *)(ace + 4));
    }
    return 1;
}

typedef union { WxeAcl acl; u32 words[KEY_LIST_MAX / 4]; } KeyList;
static int key_list(uintptr_t key, u32 need, int above, WxeAcl *out, u32 *facts, u32 principal) {
    KeyList found;
    u32 bytes;
    int status = wxe_key_list(key, need, above, &found, &bytes, facts);
    if (status) return status;
    if (!bytes) default_key_list(&found.acl, *facts & KEY_MACHINE, principal), *facts |= KEY_ABOVE;
    else if (bytes < sizeof(WxeAcl) || found.acl.bytes > bytes || !acl_position(&found.acl, found.acl.count)) return 13;
    if (!(*facts & KEY_ABOVE)) {
        __builtin_memcpy(out, &found, found.acl.bytes);
        return 0;
    }
    *out = (WxeAcl){2, 0, sizeof *out, 0, 0};
    return pass_on(out, &found.acl) ? 0 : 50;
}

static int key_principal(u32 *principal) {
    u32 caller;
    return WxeCurrentPrincipal(principal) && (!wxe_rpc_thread_identity(&caller) || caller == *principal || wxe_thread_only_names());
}
static u32 key_descriptor(uintptr_t key, u32 info, void **owner, void **group, void **dacl, void **descriptor) {
    KeyList list;
    u32 principal, facts, status;
    if (info & 8) return 1314; // The audit list takes a privilege.
    if (info & ~7u) return 50;
    if (!key_principal(&principal)) return 5;
    if ((status = (u32)key_list(key, 0x20000, 0, &list.acl, &facts, principal))) return status;
    u32 *sd = sid_alloc(20 + 32 + list.acl.bytes), *next = sd + 5;
    if (!sd) return 8;
    sd[0] = 0x80000001u | (info & 4 ? 4u << 16 : 0) | (facts & KEY_PROTECTED ? 0x1000u << 16 : 0);
    sd[1] = sd[2] = sd[3] = sd[4] = 0;
    if (info & 1) {
        sd[1] = (u32)(next - sd) * 4;
        if (facts & KEY_MACHINE) sid(next, 5, 32, 544);
        else sid(next, 22, 1, principal & 65535);
        if (owner) *owner = next;
        next += 4;
    }
    if (info & 2) {
        sd[2] = (u32)(next - sd) * 4;
        if (group) *group = next;
        if (facts & KEY_MACHINE) system_sid(next), next += 3;
        else sid(next, 22, 2, principal >> 16), next += 4;
    }
    if (info & 4) {
        sd[4] = (u32)(next - sd) * 4;
        __builtin_memcpy(next, &list, list.acl.bytes);
        if (dacl) *dacl = next;
    }
    *descriptor = sd;
    return 0;
}

static int key_owner(const u8 *id, int machine, u32 principal) {
    if (!id || !IsValidSid(id)) return 0;
    u32 who = key_trustee(id, principal);
    return who == WHO_OWNER ? !machine || administrator(principal) : machine && (who == WHO_ADMINS || who == WHO_SYSTEM);
}
// `merge` adds what the keys above pass on, unless the list is protected.
static u32 set_key_list(uintptr_t key, u32 info, const u8 *owner, const WxeAcl *acl, int merge) {
    KeyList list, above;
    u32 principal, facts, status;
    if (info & 8) return 1314;
    if (!(info & 7) || (info & ~(7u | KEY_UNPROTECT | KEY_PROTECT)) || (info & 2)) return 50;
    if (!key_principal(&principal)) return 5;
    if ((status = (u32)wxe_key_list(key, 0, 0, &list, &above.words[0], &facts))) return status;
    if (facts & KEY_FIXED) return 5;
    int machine = facts & KEY_MACHINE;
    if ((info & 1) && !key_owner(owner, machine, principal)) return owner ? 50 : 87;
    if (!(info & 4)) return 0;
    if (!acl) return 50;
    if (!acl_position((WxeAcl *)acl, acl->count)) return 1336;
    if (acl->bytes > KEY_LIST_MAX) return 50;
    __builtin_memset(&list, 0, sizeof list);
    u32 protection = info & KEY_PROTECT ? 1 : info & KEY_UNPROTECT ? 0 : !!(facts & KEY_PROTECTED);
    if (merge && !protection) {
        list.acl = (WxeAcl){acl->revision, 0, sizeof(WxeAcl), 0, 0};
        const u8 *ace = (const u8 *)(acl + 1);
        for (u32 i = 0; i < acl->count; ++i, ace += ace_bytes(ace)) {
            if (ace[1] & ACE_INHERITED) continue;
            if (ace[0]) return 50;
            if (ace_bytes(ace) < 16) return 1336;
            add_key_ace(&list.acl, ace + 8, ace_bytes(ace) - 8, ace[1], *(const u32 *)(ace + 4));
        }
        if ((status = (u32)key_list(key, 0, 1, &above.acl, &facts, principal))) return status;
        ace = (const u8 *)(&above.acl + 1);
        for (u32 i = 0; i < above.acl.count; ++i, ace += ace_bytes(ace)) {
            if (list.acl.bytes + ace_bytes(ace) > KEY_LIST_MAX) return 50;
            add_key_ace(&list.acl, ace + 8, ace_bytes(ace) - 8, ace[1], *(const u32 *)(ace + 4));
        }
    } else {
        __builtin_memcpy(&list, acl, acl->bytes);
    }
    if ((status = key_list_error(&list.acl, machine, principal))) return status;
    return (u32)wxe_key_store(key, &list, list.acl.bytes, protection);
}

static int key_object(u32 type) { return type == KEY_OBJECT || type == KEY_OBJECT_32 || type == KEY_OBJECT_64; }
// MACHINE\Software\..., the names of the hives without their HKEY_ prefix
static u32 open_named_key(const u16 *name, u32 type, u32 access, uintptr_t *key) {
    static const struct { const char *name; u32 root; } hives[] = {
        {"CLASSES_ROOT", 0x80000000u}, {"CURRENT_USER", 0x80000001u}, {"MACHINE", 0x80000002u}, {"USERS", 0x80000003u}};
    for (u32 i = 0; i < 4; ++i) {
        const u16 *s = name;
        const char *p = hives[i].name;
        while (*p && *s < 128 && (*s == (u16)*p || *s == (u16)(*p | 32))) ++p, ++s;
        if (*p || (*s && *s != '\\')) continue;
        if (*s) ++s;
        access |= type == KEY_OBJECT_32 ? 0x200 : type == KEY_OBJECT_64 ? 0x100 : 0;
        return (u32)RegOpenKeyExW((uintptr_t)(intptr_t)(int32_t)hives[i].root, s, 0, access, key);
    }
    return 87;
}
static u32 named_key_descriptor(const u16 *name, u32 type, u32 info, void **owner, void **group, void **dacl,
                                void **descriptor) {
    uintptr_t key;
    u32 status = open_named_key(name, type, 0x20000, &key);
    if (status) return status;
    status = key_descriptor(key, info, owner, group, dacl, descriptor);
    RegCloseKey(key);
    return status;
}
static u32 set_named_key_list(const u16 *name, u32 type, u32 info, const u8 *owner, const WxeAcl *acl) {
    uintptr_t key;
    u32 status = open_named_key(name, type, 0x60000, &key);
    if (status) return status;
    status = set_key_list(key, info, owner, acl, 1);
    RegCloseKey(key);
    return status;
}

long WIN(RegGetKeySecurity, 16) RegGetKeySecurity(uintptr_t key, u32 info, void *out, u32 *bytes) {
    void *sd;
    if (!bytes) return 87;
    u32 status = key_descriptor(key, info, NULL, NULL, NULL, &sd);
    if (status) return (long)status;
    u32 size = GetSecurityDescriptorLength(sd), room = *bytes;
    *bytes = size;
    if (out && room >= size) __builtin_memcpy(out, sd, size);
    else status = 122;
    sid_free(sd);
    return (long)status;
}
long WIN(RegSetKeySecurity, 12) RegSetKeySecurity(uintptr_t key, u32 info, const WxeDescriptor *sd) {
    WxeDescriptor view;
    if (!sd || !descriptor_view(sd, &view)) return 1338;
    if ((info & 4) && !(info & (KEY_PROTECT | KEY_UNPROTECT)))
        info |= view.control & 0x1000 ? KEY_PROTECT : KEY_UNPROTECT;
    return (long)set_key_list(key, info, view.owner, view.dacl, 0);
}
