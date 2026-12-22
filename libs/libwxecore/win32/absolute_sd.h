// SPDX-License-Identifier: MIT
#pragma once
static int absolute_part(u8 *out, u32 *size, const u8 *source, u32 need) {
    u32 capacity = *size;
    *size = need;
    if (!need)
        return 1;
    if (!out || capacity < need)
        return 0;
    for (u32 i = 0; i < need; ++i)
        out[i] = source[i];
    return 1;
}
int WIN(MakeAbsoluteSD, 44)
MakeAbsoluteSD(WxeDescriptor *relative, WxeDescriptor *out, u32 *size, WxeAcl *dacl, u32 *dacl_size,
               WxeAcl *sacl, u32 *sacl_size, u8 *owner, u32 *owner_size, u8 *group, u32 *group_size) {
    if (!size || !dacl_size || !sacl_size || !owner_size || !group_size)
        return error(87);
    if (!IsValidSecurityDescriptor(relative))
        return error(1338);
    if (!(relative->control & 0x8000))
        return error(1361); // ERROR_BAD_DESCRIPTOR_FORMAT
    WxeAcl *d = NULL, *s = NULL;
    u8 *o = NULL, *g = NULL;
    int has_dacl = 0, has_sacl = 0, inferred;
    if (!GetSecurityDescriptorDacl(relative, &has_dacl, (void **)&d, &inferred) ||
        !GetSecurityDescriptorSacl(relative, &has_sacl, (void **)&s, &inferred) ||
        !GetSecurityDescriptorOwner(relative, (void **)&o, &inferred) ||
        !GetSecurityDescriptorGroup(relative, (void **)&g, &inferred))
        return 0;
    d = has_dacl ? d : NULL;
    s = has_sacl ? s : NULL;
    // Report every size, even if an earlier buffer is already too small.
    u32 capacity = *size;
    int fits = out && capacity >= sizeof *out;
    *size = sizeof *out;
    fits &= absolute_part((u8 *)dacl, dacl_size, (u8 *)d, d ? d->bytes : 0);
    fits &= absolute_part((u8 *)sacl, sacl_size, (u8 *)s, s ? s->bytes : 0);
    fits &= absolute_part(owner, owner_size, o, o ? GetLengthSid(o) : 0);
    fits &= absolute_part(group, group_size, g, g ? GetLengthSid(g) : 0);
    if (!fits)
        return error(122);
    *out = (WxeDescriptor){.revision = 1, .control = relative->control & 0x7fff,
                           .owner = o ? owner : NULL, .group = g ? group : NULL,
                           .sacl = s ? sacl : NULL, .dacl = d ? dacl : NULL};
    return 1;
}
void WIN(MapGenericMask, 8) MapGenericMask(u32 *mask, const u32 mapping[4]) {
    static const u32 generic[4] = {0x80000000u, 0x40000000u, 0x20000000u, 0x10000000u};
    u32 value = *mask;
    for (u32 i = 0; i < 4; ++i)
        if (*mask & generic[i]) value |= mapping[i];
    *mask = value & 0x0fffffffu;
}
