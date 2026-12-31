// SPDX-License-Identifier: MIT
// PE32 ADVPACK RegInstall. Only registry directives are supported. Parse
// the resource in memory and validate every selected row before writing.
#pragma once

u32 __stdcall GetModuleFileNameA(u32, char *, u32);
int __stdcall IsUserAnAdmin(void);
typedef struct { u32 count; const InfPair *entries; } InfTable;

static u32 inf_install(RegInf *inf, const char *section, const InfTable *table) {
    if (!inf_parse(inf)) return 13;
    InfSection *target = inf_section(inf, section);
    if (!target) return 1168;
    const char *sys = inf->module;
    const char *prefix = "C:\\Windows\\";
    unsigned n = 0;
    while (prefix[n] && inf_lower(prefix[n]) == inf_lower(sys[n])) ++n;
    if (!prefix[n]) {
        __builtin_memcpy(inf->system, "%SystemRoot%", 12);
        __builtin_memcpy(inf->system + 12, sys + n - 1, inf_length(sys + n - 1) + 1);
        sys = inf->system;
    }
    if (inf->strings_used > 510) return 13;
    inf->strings[inf->strings_used++] = (InfPair){"_MOD_PATH", inf->module};
    inf->strings[inf->strings_used++] = (InfPair){"_SYS_MOD_PATH", sys};
    if (table) {
        if (table->count > 512 - inf->strings_used || (table->count && !table->entries)) return 87;
        for (u32 i = 0; i < table->count; ++i) {
            InfPair entry = table->entries[i];
            if (!entry.name || !entry.value || !*entry.name) return 87;
            inf->strings[inf->strings_used++] = entry;
        }
    }
    // A reference to an absent optional section contributes no rows.
    // An entirely missing plan must never signal successful registration.
    u16 plan[256];
    unsigned used = 0, rows = 0, references = 0;
    for (unsigned i = target->start; i < target->end; i++) {
        char *line = inf->lines[i], *list = inf_assignment(line);
        if (!list) return 13;
        line = inf_trim(line);
        int remove = inf_equal(line, "DelReg");
        if (!remove && !inf_equal(line, "AddReg")) return 50;
        while (list) {
            char *name = inf_field(&list);
            if (!name || !*name || ++references > 256) return 13;
            InfSection *part = inf_section(inf, name);
            if (!part) continue;
            if (part == target || (rows += part->end - part->start) > 4096) return 13;
            plan[used++] = (u16)((part - inf->sections) | (remove << 8));
        }
    }
    if (!rows) return 13;
    for (int apply = 0; apply < 2; ++apply)
        for (unsigned i = 0; i < used; ++i) {
            InfSection *part = &inf->sections[plan[i] & 255];
            for (unsigned row = part->start; row < part->end; ++row) {
                u32 err = inf_row(inf, inf->lines[row], plan[i] >> 8, apply);
                if (err) return err;
            }
        }
    return 0;
}

u32 WIN(RegInstallA, 12) RegInstallA(u32 module, const char *section, const InfTable *table) {
    if (!section || !*section) return 0x80070057;
    u32 bytes = 0;
    const char *src = PTR(wxe_call(0x2a2, module, U(L"REGINST"), U(L"REGINST"), U(&bytes)));
    if (!src || !bytes) return 0x80070716; // ERROR_RESOURCE_NAME_NOT_FOUND
    if (bytes > 512 * 1024) return 0x8007000d;
    while (bytes && !src[bytes - 1]) --bytes;
    for (unsigned i = 0; i < bytes; ++i) if (!src[i]) return 0x8007000d;
    RegInf *inf = malloc(sizeof *inf + bytes + 1);
    if (!inf) return 0x8007000e;
    inf->sections_used = inf->lines_used = inf->strings_used = 0;
    __builtin_memcpy(inf->text, src, bytes);
    inf->text[bytes] = 0;
    u32 n = GetModuleFileNameA(module, inf->module, sizeof inf->module);
    u32 error = n && n < sizeof inf->module ? inf_install(inf, section, table) : 126;
    inf_release(inf);
    free(inf);
    return error ? 0x80070000 | (error & 0xffff) : 0;
}
u32 WIN(RegInstall, 12) RegInstall(u32 module, const char *section, const InfTable *table) {
    return RegInstallA(module, section, table);
}

int WIN(IsNTAdmin, 8) IsNTAdmin(u32 reserved, u32 *also_reserved) {
    (void)reserved; (void)also_reserved;
    return IsUserAnAdmin();
}
