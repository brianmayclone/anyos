// SPDX-License-Identifier: MIT
// What the descriptor of CoInitializeSecurity permits. Only programs of the
// same anyOS account can reach a COM server, so the list is read for the
// account that sets it. 0 grants calls, 5 refuses them, others are errors.
static int com_names(const u8 *id, u32 principal) {
    const u32 *w = (const u32 *)id;
    int one = (w[0] & 0xffff) == 0x101, two = (w[0] & 0xffff) == 0x201;
    int root = administrator(principal);
    if (w[0] >> 16 || (w[1] & 0xffffff)) return 0;
    u32 first = w[1] >> 24;
    if (one && first == 1) return !w[2]; // Everyone
    if (one && first == 5) return w[2] == 4 || w[2] == 11 || (root && w[2] == 18);
    if (two && first == 5 && w[2] == 32) return w[3] == 545 || (root && w[3] == 544);
    return two && first == 22 && w[2] == 1 && w[3] == (principal & 65535);
}
u32 wxe_com_access(const WxeDescriptor *d, u32 principal) {
    enum { EXECUTE = 1, LOCAL = 2, REMOTE = 4 };
    // COM takes an absolute descriptor with an owner and a group.
    if (!descriptor_length(d) || (d->control & 0x8000) || !d->owner || !d->group) return 87;
    const WxeAcl *acl = d->control & 4 ? d->dacl : NULL;
    if (!acl) return 0;
    if (!acl_position((WxeAcl *)acl, acl->count)) return 1336;
    const u8 *ace = (const u8 *)(acl + 1);
    u32 decision = 5;
    for (u32 i = 0; i < acl->count; ++i, ace += ace_bytes(ace)) {
        if (ace[0] > 1) return 50; // conditions and object types
        if (ace_bytes(ace) < 16 || !IsValidSid(ace + 8) || ace_bytes(ace) < 8 + GetLengthSid(ace + 8)) return 1336;
        u32 mask = *(const u32 *)(ace + 4);
        if (ace[1] & 8) continue; // INHERIT_ONLY_ACE
        // EXECUTE alone covers local and remote calls.
        if (!(mask & 0x10000000) && !((mask & EXECUTE) && (!(mask & (LOCAL | REMOTE)) || (mask & LOCAL)))) continue;
        if (decision == 5 && com_names(ace + 8, principal)) decision = ace[0] ? 6 : 0;
    }
    return decision == 6 ? 5 : decision;
}
