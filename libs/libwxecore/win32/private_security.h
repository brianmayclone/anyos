// SPDX-License-Identifier: MIT
// Security descriptors of private objects: inheritance from a parent, the
// creator's choice and later changes (MS-DTYP 2.5.3.4). Everything happens in
// memory. No privilege is granted and no native permission changes.

typedef struct {
    const u8 *owner, *group;
    const u32 *mapping;
    int directory, automatic;
    WxeAcl *acl;
} AclBuilder;

// The same view for absolute and self-relative descriptors.
static WxeDescriptor sd_view(const WxeDescriptor *d) {
    WxeDescriptor view = {.revision = 1};
    if (!d) return view;
    view.control = d->control & 0x7fffu;
    if (d->control & 0x8000) {
        const u32 *relative = (const u32 *)d;
        u8 *base = (u8 *)d;
        view.owner = relative[1] ? base + relative[1] : NULL;
        view.group = relative[2] ? base + relative[2] : NULL;
        view.sacl = relative[3] ? (WxeAcl *)(base + relative[3]) : NULL;
        view.dacl = relative[4] ? (WxeAcl *)(base + relative[4]) : NULL;
    } else {
        view.owner = d->owner;
        view.group = d->group;
        view.sacl = d->sacl;
        view.dacl = d->dacl;
    }
    if (!(view.control & 16)) view.sacl = NULL;
    if (!(view.control & 4)) view.dacl = NULL;
    return view;
}

static u32 ace_length(const u8 *ace) { return ace[2] | ((u32)ace[3] << 8); }

// CREATOR OWNER and CREATOR GROUP stand for the new object's own SIDs.
static const u8 *creator_sid(const AclBuilder *b, const u8 *ace) {
    static const u8 authority[6] = {0, 0, 0, 0, 0, 3};
    u32 n = ace_length(ace);
    if (ace[0] > 2 || n != 20 || ace[8] != 1 || ace[9] != 1) return NULL;
    for (unsigned i = 0; i < 6; ++i)
        if (ace[10 + i] != authority[i]) return NULL;
    u32 kind = ((const u32 *)ace)[4];
    return kind == 0 ? b->owner : kind == 1 ? b->group : NULL;
}

static int put_ace(AclBuilder *b, const u8 *ace, u8 flags, const u8 *who, int effective) {
    WxeAcl *acl = b->acl;
    u32 n = who ? 8 + GetLengthSid(who) : ace_length(ace);
    if (acl->bytes + n > 65535) return error(1340);
    u8 *dst = (u8 *)acl + acl->bytes;
    for (u32 i = 0; i < n; ++i) dst[i] = who && i >= 8 ? who[i - 8] : ace[i];
    dst[1] = flags;
    dst[2] = (u8)n;
    dst[3] = (u8)(n >> 8);
    if (effective && n >= 8) {
        u32 mask = ((const u32 *)ace)[1];
        for (unsigned i = 0; i < 4; ++i)
            if (mask & (0x80000000u >> i)) mask |= b->mapping[i];
        ((u32 *)dst)[1] = mask & 0x0fffffffu;
    }
    acl->bytes += n;
    ++acl->count;
    return 1;
}

static int add_ace(AclBuilder *b, const u8 *ace, int inherit) {
    u8 f = ace[1], flags = f & ~8u;
    int effective = !(f & 8), propagate = f & 3;
    if (inherit) {
        effective = f & (b->directory ? 2 : 1);
        propagate = b->directory && (f & 3) && !(f & 4);
        if (!effective && !propagate) return 1;
        // Object entries select children by GUID, which callers cannot pass.
        if (ace[0] > 3 && ace[0] != 9 && ace[0] != 10 && ace[0] != 17) return error(50);
        flags = (f & 0xc0) | (propagate ? f & 3 : 0) | (b->automatic ? 16 : 0);
    }
    const u8 *who = effective ? creator_sid(b, ace) : NULL;
    if (who && propagate)
        return put_ace(b, ace, flags & ~7u, who, 1) && put_ace(b, ace, flags | 8, NULL, 0);
    return put_ace(b, ace, flags | (effective ? 0 : 8), who, effective);
}

enum { ACE_INHERIT, ACE_ALL, ACE_EXPLICIT, ACE_KEEP_INHERITED };

static int add_acl(AclBuilder *b, const WxeAcl *source, int mode) {
    if (!source) return 1;
    if (source->revision > b->acl->revision) b->acl->revision = source->revision;
    const u8 *ace = (const u8 *)(source + 1);
    for (unsigned i = 0; i < source->count; ++i, ace += ace_length(ace)) {
        if ((mode == ACE_EXPLICIT && (ace[1] & 16)) || (mode == ACE_KEEP_INHERITED && !(ace[1] & 16))) continue;
        if (!add_ace(b, ace, mode == ACE_INHERIT)) return 0;
    }
    return 1;
}

static WxeAcl *merge_acl(AclBuilder *b, const WxeAcl *first, int first_mode, const WxeAcl *second, int second_mode) {
    // One entry can become two, and a creator SID can grow to 68 bytes.
    size_t room = sizeof(WxeAcl);
    if (first) room += 2 * (size_t)first->bytes + 76 * (size_t)first->count;
    if (second) room += 2 * (size_t)second->bytes + 76 * (size_t)second->count;
    b->acl = sid_alloc(room);
    if (!b->acl) return error(8), NULL;
    *b->acl = (WxeAcl){.revision = 2, .bytes = sizeof(WxeAcl)};
    if (add_acl(b, first, first_mode) && add_acl(b, second, second_mode)) return b->acl;
    sid_free(b->acl);
    return NULL;
}

// Returns 1 with *out set or empty, 0 on failure.
static int inherit_acl(AclBuilder *b, const WxeDescriptor *creator, const WxeAcl *given, const WxeAcl *parent,
                       u32 present, u32 protect, int automatic, u16 *control, WxeAcl **out) {
    int have = !!(creator->control & present);
    *out = NULL;
    b->automatic = automatic;
    if (!have || (creator->control & (present << 1))) {
        WxeAcl *acl = merge_acl(b, parent, ACE_INHERIT, NULL, 0);
        if (!acl) return 0;
        if (acl->count) *out = acl;
        else sid_free(acl);
        if (!*out && !have) return 1;
    }
    if (!*out && given) {
        int locked = creator->control & protect;
        *out = automatic && !locked ? merge_acl(b, given, ACE_EXPLICIT, parent, ACE_INHERIT)
                                    : merge_acl(b, given, ACE_ALL, NULL, 0);
        if (!*out) return 0;
    }
    *control |= present | (have ? creator->control & protect : 0) | (automatic ? protect >> 2 : 0);
    return 1;
}

static int pack_sd(WxeDescriptor *view, u32 **out) {
    u32 bytes = 0;
    if (MakeSelfRelativeSD(view, NULL, &bytes) || !bytes) return 0;
    u32 *result = sid_alloc(bytes);
    if (!result) return error(8);
    if (!MakeSelfRelativeSD(view, result, &bytes)) {
        sid_free(result);
        return 0;
    }
    *out = result;
    return 1;
}

// What the token of the creator contributes. The result is a TOKEN_* block
// to be freed by the caller.
static void *token_part(uintptr_t token, u32 kind) {
    u32 bytes = 0;
    if (!token) return error(1008), NULL;
    GetTokenInformation(token, kind, NULL, 0, &bytes);
    void *block = bytes ? sid_alloc(bytes) : NULL;
    if (block && !GetTokenInformation(token, kind, block, bytes, &bytes)) {
        sid_free(block);
        block = NULL;
    }
    return block;
}

// An owner must be the user, the default owner, or a group of the token that
// may own objects.
static int may_own(uintptr_t token, const u8 *sid) {
    typedef struct { const u8 *sid; } Holder;
    typedef struct { u32 count; struct { const u8 *sid; u32 flags; } group[]; } Groups;
    int allowed = 0;
    for (u32 kind = 1; kind <= 4 && !allowed; ++kind) {
        if (kind == 3) continue;
        void *block = token_part(token, kind);
        if (!block) return 0;
        if (kind == 2) {
            const Groups *groups = block;
            for (u32 i = 0; i < groups->count; ++i)
                if ((groups->group[i].flags & 8) && EqualSid(groups->group[i].sid, sid)) allowed = 1;
        } else {
            allowed = EqualSid(((const Holder *)block)->sid, sid);
        }
        sid_free(block);
    }
    return allowed || error(1307);
}

int WIN(CreatePrivateObjectSecurityWithMultipleInheritance, 36)
CreatePrivateObjectSecurityWithMultipleInheritance(
    const WxeDescriptor *parent, const WxeDescriptor *creator, u32 **out,
    const void *types, u32 count, int directory, u32 flags,
    uintptr_t token, const u32 *mapping) {
    if (!out) return error(87);
    *out = NULL;
    if (types || count || (flags & ~0x107fu)) return error(50);
    if (!mapping) return error(87);
    if ((parent && !descriptor_length(parent)) || (creator && !descriptor_length(creator))) return error(1338);
    WxeDescriptor above = sd_view(parent), given = sd_view(creator), child = {.revision = 1};
    child.owner = given.owner ? given.owner : (flags & 0x20) ? above.owner : NULL;
    child.group = given.group ? given.group : (flags & 0x40) ? above.group : NULL;
    if (!(flags & 0x10) && given.owner && !may_own(token, given.owner)) return 0;
    if (!(flags & 8) && (given.control & 16)) return error(1314); // needs SeSecurityPrivilege
    // The remaining defaults come from the token.
    struct { const u8 *sid; } *owner = NULL, *group = NULL;
    struct { const WxeAcl *acl; } *access = NULL;
    int ok = 0;
    if (!child.owner) {
        if (!(owner = token_part(token, 4))) return 0;
        child.owner = (u8 *)owner->sid;
    }
    if (!child.group) {
        if (!(group = token_part(token, 5))) goto done;
        child.group = (u8 *)group->sid;
    }
    AclBuilder b = {child.owner, child.group, mapping, directory, 0, NULL};
    if (!inherit_acl(&b, &given, given.dacl, above.dacl, 4, 0x1000, flags & 1, &child.control, &child.dacl)) goto done;
    if (!(child.control & 4)) {
        if (!(access = token_part(token, 6))) goto done;
        child.control |= 4;
        if (access->acl && !(child.dacl = merge_acl(&b, access->acl, ACE_ALL, NULL, 0))) goto done;
    }
    ok = inherit_acl(&b, &given, given.sacl, above.sacl, 16, 0x2000, !!(flags & 2), &child.control, &child.sacl) &&
         pack_sd(&child, out);
done:
    if (owner) sid_free(owner);
    if (group) sid_free(group);
    if (access) sid_free(access);
    if (child.dacl) sid_free(child.dacl);
    if (child.sacl) sid_free(child.sacl);
    return ok;
}

static int replace_acl(AclBuilder *b, u32 info, const WxeDescriptor *change, const WxeAcl *given, const WxeAcl *old,
                       u32 present, u32 protect, u32 lock, u32 unlock, int automatic, u16 *control, WxeAcl **out) {
    int selected = info & (present == 4 ? 4 : 8);
    u32 locked = (info & lock) ? protect : (info & unlock) ? 0 : (selected ? change->control : *control) & protect;
    *control = (*control & ~protect) | locked;
    if (!selected) return 1;
    *control = (*control & ~(present << 1)) | present | (automatic ? protect >> 2 : 0);
    if (present == 16 && !(change->control & 16)) *control &= ~16u;
    *out = NULL;
    if (!given) return 1;
    *out = automatic && !locked ? merge_acl(b, given, ACE_EXPLICIT, old, ACE_KEEP_INHERITED)
                                : merge_acl(b, given, ACE_ALL, NULL, 0);
    return *out != NULL;
}

int WIN(SetPrivateObjectSecurityEx, 24)
SetPrivateObjectSecurityEx(u32 info, const WxeDescriptor *change, u32 **object, u32 flags, const u32 *mapping,
                           uintptr_t token) {
    if (!object || !*object || !change || !mapping) return error(87);
    if ((info & 0x0ffffff0u) || (flags & ~0x1bu)) return error(50);
    // Without a token there is nobody to check the owner or the audit right.
    if ((info & 9) && !(flags & 8) && !token) return error(1008);
    if ((info & 8) && !(flags & 8)) return error(1314); // needs SeSecurityPrivilege
    if (!descriptor_length(change) || !descriptor_length((const WxeDescriptor *)*object)) return error(1338);
    WxeDescriptor given = sd_view(change), next = sd_view((const WxeDescriptor *)*object);
    if ((info & 1) && !given.owner) return error(1307);
    if ((info & 1) && !(flags & 0x18) && !may_own(token, given.owner)) return 0;
    if ((info & 2) && !given.group) return error(1308);
    if (info & 1) next.owner = given.owner, next.control &= ~1u;
    if (info & 2) next.group = given.group, next.control &= ~2u;
    AclBuilder b = {next.owner, next.group, mapping, 1, 0, NULL};
    WxeAcl *old_dacl = next.dacl, *old_sacl = next.sacl;
    u32 *result;
    int ok = replace_acl(&b, info, &given, given.dacl, old_dacl, 4, 0x1000, 0x80000000u, 0x20000000u, flags & 1,
                         &next.control, &next.dacl) &&
             replace_acl(&b, info, &given, given.sacl, old_sacl, 16, 0x2000, 0x40000000u, 0x10000000u, !!(flags & 2),
                         &next.control, &next.sacl) &&
             pack_sd(&next, &result);
    if (next.dacl && next.dacl != old_dacl) sid_free(next.dacl);
    if (next.sacl && next.sacl != old_sacl) sid_free(next.sacl);
    if (!ok) return 0;
    sid_free(*object);
    *object = result;
    return 1;
}

int WIN(CreatePrivateObjectSecurityEx, 32)
CreatePrivateObjectSecurityEx(const WxeDescriptor *parent, const WxeDescriptor *creator, u32 **out, const void *type,
                              int directory, u32 flags, uintptr_t token, const u32 *mapping) {
    return CreatePrivateObjectSecurityWithMultipleInheritance(parent, creator, out, type ? &type : NULL, type != NULL,
                                                              directory, flags, token, mapping);
}
int WIN(CreatePrivateObjectSecurity, 24)
CreatePrivateObjectSecurity(const WxeDescriptor *parent, const WxeDescriptor *creator, u32 **out, int directory,
                            uintptr_t token, const u32 *mapping) {
    return CreatePrivateObjectSecurityEx(parent, creator, out, NULL, directory, 0, token, mapping);
}
int WIN(SetPrivateObjectSecurity, 20)
SetPrivateObjectSecurity(u32 info, const WxeDescriptor *change, u32 **object, const u32 *mapping, uintptr_t token) {
    return SetPrivateObjectSecurityEx(info, change, object, 0, mapping, token);
}
int WIN(GetPrivateObjectSecurity, 20)
GetPrivateObjectSecurity(const WxeDescriptor *object, u32 info, u32 *out, u32 capacity, u32 *length) {
    if (!length) return error(87);
    if (!descriptor_length(object)) return error(1338);
    WxeDescriptor all = sd_view(object), part = {.revision = 1};
    if (info & 1) part.owner = all.owner, part.control |= all.control & 1;
    if (info & 2) part.group = all.group, part.control |= all.control & 2;
    if (info & 4) part.dacl = all.dacl, part.control |= all.control & 0x150c;
    if (info & 8) part.sacl = all.sacl, part.control |= all.control & 0x2a30;
    *length = out ? capacity : 0;
    return MakeSelfRelativeSD(&part, out, length);
}

int WIN(DestroyPrivateObjectSecurity, 4) DestroyPrivateObjectSecurity(void **object) {
    if (!object || !*object) return error(87);
    sid_free(*object);
    *object = NULL;
    return 1;
}
