// SPDX-License-Identifier: MIT
// SECURITY_DESCRIPTOR -> SDDL revision 1, the way back of sddl.c.
#include "sddl.h"
int WIN(ConvertSidToStringSidW, 8) ConvertSidToStringSidW(const Sid *sid, u16 **out);

enum { OWNER = 1, GROUP = 2, DACL = 4, SACL = 8, LABEL = 16, SELF_RELATIVE = 0x8000 };

typedef struct {
    u16 *data; // NULL while the length is measured
    u32 used, error;
} Text;
static int fail(u32 code) {
    SetLastError(code);
    return 0;
}
static void unit(Text *t, u16 c) {
    if (t->data)
        t->data[t->used] = c;
    ++t->used;
}
static void ascii(Text *t, const char *s) {
    while (*s)
        unit(t, (u8)*s++);
}
static void hex(Text *t, u32 value) {
    int shift = 28;
    while (shift && !(value >> shift))
        shift -= 4;
    ascii(t, "0x");
    for (; shift >= 0; shift -= 4)
        unit(t, "0123456789abcdef"[(value >> shift) & 15]);
}
static void write_sid(Text *t, const Sid *sid) {
    if (sid->revision == 1 && sid->count && sid->count < 3 && !sid->authority[0] && !sid->authority[1] &&
        !sid->authority[2] && !sid->authority[3] && !sid->authority[4])
        for (const Alias *a = wxe_sddl_aliases; *a->name; ++a)
            if (a->authority == sid->authority[5] && a->count == sid->count && a->a == sid->rid[0] &&
                (a->count == 1 || a->b == sid->rid[1])) {
                ascii(t, a->name);
                return;
            }
    u16 *text;
    if (!ConvertSidToStringSidW(sid, &text)) {
        t->error = 1337; // ERROR_INVALID_SID
        return;
    }
    for (const u16 *p = text; *p; ++p)
        unit(t, *p);
    sddl_free(text);
}
// One name for the whole value, else a name per bit, else the number.
static void write_mask(Text *t, u32 value, const Mask *table, int number) {
    u32 known = 0;
    for (const Mask *m = table; *m->name; ++m) {
        if (m->value == value) {
            ascii(t, m->name);
            return;
        }
        if (!(m->value & (m->value - 1)))
            known |= m->value;
    }
    if (value & ~known) {
        if (number)
            hex(t, value);
        else
            t->error = 1336; // ERROR_INVALID_ACL
        return;
    }
    for (const Mask *m = table; *m->name; ++m)
        if (!(m->value & (m->value - 1)) && (value & m->value))
            ascii(t, m->name);
}
static void write_acl(Text *t, const Acl *acl, u32 control, int system, u32 info) {
    ascii(t, system ? "S:" : "D:");
    if (control & (system ? 0x2000 : 0x1000))
        ascii(t, "P");
    if (control & (system ? 0x200 : 0x100))
        ascii(t, "AR");
    if (control & (system ? 0x800 : 0x400))
        ascii(t, "AI");
    if (!acl) {
        ascii(t, "NO_ACCESS_CONTROL");
        return;
    }
    const u8 *p = (const u8 *)(acl + 1), *end = (const u8 *)acl + acl->size;
    for (u32 i = 0; i < acl->count; ++i) {
        const Ace *ace = (const Ace *)p;
        if (end - p < 16 || ace->size < 16 || ace->size > end - p || ace->sid.count > 15 ||
            ace->size < 16 + 4 * ace->sid.count) {
            t->error = 1336;
            return;
        }
        p += ace->size;
        const char *kind = ace->type == 0 ? "A" : ace->type == 1 ? "D" : ace->type == 2 ? "AU" : ace->type == 17 ? "ML" : 0;
        if (!kind) {
            t->error = 50; // ERROR_NOT_SUPPORTED
            return;
        }
        if (system && !(info & (ace->type == 17 ? LABEL : SACL)))
            continue;
        ascii(t, "(");
        ascii(t, kind);
        ascii(t, ";");
        write_mask(t, ace->flags, wxe_sddl_flags, 0);
        ascii(t, ";");
        write_mask(t, ace->mask, ace->type == 17 ? wxe_sddl_mandatory : wxe_sddl_rights, 1);
        ascii(t, ";;;");
        write_sid(t, &ace->sid);
        ascii(t, ")");
    }
}
// An absolute descriptor holds pointers where the other form holds offsets.
static const void *part(const Descriptor *sd, unsigned index) {
    if (sd->control & SELF_RELATIVE) {
        u32 offset = (&sd->owner)[index];
        return offset ? (const u8 *)sd + offset : NULL;
    }
    return ((const void *const *)((const u8 *)sd + (sizeof(void *) == 8 ? 8 : 4)))[index];
}
static void write_descriptor(Text *t, const Descriptor *sd, u32 info) {
    const Sid *owner = part(sd, 0), *group = part(sd, 1);
    if ((info & OWNER) && owner) {
        ascii(t, "O:");
        write_sid(t, owner);
    }
    if ((info & GROUP) && group) {
        ascii(t, "G:");
        write_sid(t, group);
    }
    if ((info & DACL) && (sd->control & 4))
        write_acl(t, part(sd, 3), sd->control, 0, info);
    if ((info & (SACL | LABEL)) && (sd->control & 0x10))
        write_acl(t, part(sd, 2), sd->control, 1, info);
    unit(t, 0);
}

int WIN(ConvertSecurityDescriptorToStringSecurityDescriptorW, 20)
    ConvertSecurityDescriptorToStringSecurityDescriptorW(const Descriptor *sd, u32 revision, u32 info, u16 **out,
                                                         u32 *length) {
    if (!out)
        return fail(87);
    *out = NULL;
    if (revision != 1)
        return fail(1305); // ERROR_UNKNOWN_REVISION
    if (!sd || sd->revision != 1)
        return fail(1338); // ERROR_INVALID_SECURITY_DESCR
    Text t = {NULL, 0, 0};
    write_descriptor(&t, sd, info);
    if (t.error)
        return fail(t.error);
    u32 units = t.used;
    t.data = sddl_alloc(units * sizeof(u16));
    if (!t.data)
        return fail(8);
    t.used = 0;
    write_descriptor(&t, sd, info);
    *out = t.data;
    if (length)
        *length = units;
    return 1;
}

int WIN(ConvertSecurityDescriptorToStringSecurityDescriptorA, 20)
    ConvertSecurityDescriptorToStringSecurityDescriptorA(const Descriptor *sd, u32 revision, u32 info, char **out,
                                                         u32 *length) {
    u16 *wide;
    if (!out)
        return fail(87);
    *out = NULL;
    if (!ConvertSecurityDescriptorToStringSecurityDescriptorW(sd, revision, info, &wide, length))
        return 0;
    char *text = (char *)wide; // SDDL is ASCII, so it can shrink in place.
    unsigned i = 0;
    do {
        text[i] = (char)wide[i];
    } while (text[i++]);
    *out = text;
    return 1;
}
