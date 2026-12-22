// SPDX-License-Identifier: MIT
// PE32 ADVPACK RegInstall. Only registry directives are supported. Parse
// the resource in memory and validate every selected row before writing.
#pragma once

long __stdcall RegCreateKeyExA(u32, const char *, u32, char *, u32, u32, void *, u32 *, u32 *);
long __stdcall RegOpenKeyExA(u32, const char *, u32, u32, u32 *);
long __stdcall RegCloseKey(u32);
long __stdcall RegSetValueExA(u32, const char *, u32, u32, const void *, u32);
long __stdcall RegDeleteValueA(u32, const char *);
long __stdcall RegDeleteTreeW(u32, const u16 *);

typedef struct { const char *name, *value; } InfPair;
typedef struct { u32 count; const InfPair *entries; } InfTable;
typedef struct { char *name; unsigned start, end; } InfSection;
typedef struct {
    InfSection sections[256];
    char *lines[4096];
    InfPair strings[512];
    unsigned sections_used, lines_used, strings_used;
    char module[1024], system[1040];
    char line[4096], fields[5][2048];
    u16 path[480];
    char text[];
} RegInf;

static unsigned inf_lower(unsigned c) {
    return c >= 'A' && c <= 'Z' ? c + 32 : c;
}

static int inf_equal(const char *a, const char *b) {
    while (*a && inf_lower(*a) == inf_lower(*b)) { ++a; ++b; }
    return !*a && !*b;
}

static char *inf_trim(char *p) {
    while (*p == ' ' || *p == '\t') ++p;
    char *end = p + strlen(p);
    while (end > p && (end[-1] == ' ' || end[-1] == '\t')) *--end = 0;
    return p;
}

static InfSection *inf_section(RegInf *inf, const char *name) {
    for (unsigned i = 0; i < inf->sections_used; ++i)
        if (inf_equal(inf->sections[i].name, name)) return &inf->sections[i];
    return NULL;
}

// Consume one CSV field. Embedded commas and semicolons are literal in
// quotes, and a pair of adjacent quotes encodes a single quote character.
static char *inf_field(char **cursor) {
    char *p = *cursor;
    if (!p) return NULL;
    while (*p == ' ' || *p == '\t') ++p;
    char *start = p, *out = p;
    if (*p == '"') {
        ++p;
        for (;;) {
            if (!*p) return NULL;
            if (*p == '"') {
                if (*++p != '"') break;
            }
            *out++ = *p++;
        }
        while (*p == ' ' || *p == '\t') ++p;
        if (*p && *p != ',') return NULL;
    } else {
        while (*p && *p != ',') {
            if (*p == '"') return NULL;
            ++p;
        }
        out = p;
        while (out > start && (out[-1] == ' ' || out[-1] == '\t')) --out;
    }
    *cursor = *p ? p + 1 : NULL;
    *out = 0;
    return start;
}

static char *inf_assignment(char *line) {
    for (char *p = line; *p; ++p) {
        if (*p != '=') continue;
        *p = 0;
        return inf_trim(p + 1);
    }
    return NULL;
}

static int inf_parse(RegInf *inf) {
    InfSection *current = NULL;
    char *p = inf->text;
    if ((u8)p[0] == 0xef && (u8)p[1] == 0xbb && (u8)p[2] == 0xbf) p += 3;
    while (*p) {
        char *line = p;
        int quoted = 0;
        while (*p && *p != '\n' && *p != '\r') {
            if (*p == '"') quoted = !quoted;
            if (*p == ';' && !quoted) {
                *p++ = 0;
                while (*p && *p != '\n' && *p != '\r') ++p;
                break;
            }
            ++p;
        }
        if (quoted) return 0;
        if (*p) *p++ = 0;
        line = inf_trim(line);
        unsigned len = strlen(line);
        if (!len) continue;
        if (len >= sizeof inf->line) return 0;
        if (*line == '[') {
            if (line[len-1] != ']' || inf->sections_used == 256) return 0;
            line[len-1] = 0;
            char *name = inf_trim(line + 1);
            if (!*name || inf_section(inf, name)) return 0;
            current = &inf->sections[inf->sections_used++];
            *current = (InfSection){name, inf->lines_used, inf->lines_used};
        } else {
            if (!current || inf->lines_used == 4096) return 0;
            inf->lines[inf->lines_used++] = line;
            current->end++;
        }
    }
    InfSection *strings = inf_section(inf, "Strings");
    if (strings) for (unsigned i = strings->start; i < strings->end; ++i) {
        char *line = inf->lines[i], *rhs = inf_assignment(line);
        char *value = inf_field(&rhs), *name = inf_trim(line);
        if (!*name || !value || rhs || inf->strings_used == 512) return 0;
        inf->strings[inf->strings_used++] = (InfPair){name, value};
    }
    return 1;
}

// Substitute only after splitting fields. Neither a comma in a caller
// value nor a percent sign in a path can introduce another directive.
static int inf_expand(RegInf *inf, char *src, char *dst) {
    unsigned used = 0;
    while (*src) {
        if (*src != '%' || src[1] == '%') {
            if (*src == '%') ++src;
            if (used == 2047) return 0;
            dst[used++] = *src++;
            continue;
        }
        char *token = ++src;
        while (*src && *src != '%') ++src;
        // An unmatched percent is literal text, not a substitution.
        // Never guess a registry key by completing a malformed token.
        if (!*src) {
            unsigned n = src - (token - 1);
            if (n > 2047 - used) return 0;
            __builtin_memcpy(dst + used, token - 1, n);
            used += n;
            break;
        }
        *src++ = 0;
        const char *value = NULL;
        for (unsigned i = inf->strings_used; i; --i)
            if (inf_equal(token, inf->strings[i-1].name)) {
                value = inf->strings[i-1].value;
                break;
            }
        if (!value) return 0;
        while (*value) {
            if (used == 2047) return 0;
            dst[used++] = *value++;
        }
    }
    dst[used] = 0;
    return 1;
}

static int inf_number(const char *s, u32 *out) {
    unsigned base = 10, value = 0;
    if (*s == '0' && inf_lower(s[1]) == 'x') { s += 2; base = 16; }
    if (!*s) return 0;
    while (*s) {
        unsigned c = inf_lower(*s++);
        unsigned n = c >= 'a' && c <= 'f' ? c - 'a' + 10 : c >= '0' && c <= '9' ? c - '0' : 16;
        if (n >= base || value > (UINT32_MAX - n) / base) return 0;
        value = value * base + n;
    }
    *out = value;
    return 1;
}

static u32 inf_row(RegInf *inf, const char *line, int remove, int apply) {
    char *cursor = inf->line;
    __builtin_memcpy(cursor, line, strlen(line) + 1);
    unsigned count = 0;
    for (; cursor && count < 5; ++count) {
        char *field = inf_field(&cursor);
        if (!field) return 13;
        if ((!remove || count < 3) && !inf_expand(inf, field, inf->fields[count])) return 13;
    }
    if (cursor || count < 2) return 13;
    const char *hive = inf->fields[0], *path = inf->fields[1];
    const char *label = count >= 3 ? inf->fields[2] : NULL;
    u32 root = inf_equal(hive, "HKCR") ? 0x80000000u :
               inf_equal(hive, "HKCU") ? 0x80000001u :
               inf_equal(hive, "HKLM") ? 0x80000002u : 0;
    if (!root || !*path || *path == '\\' || path[strlen(path)-1] == '\\' ||
        (label && !MultiByteToWideChar(0, 0, label, -1, inf->path, 480)) ||
        !MultiByteToWideChar(0, 0, path, -1, inf->path, 480)) return 13;
    for (unsigned i = 1; inf->path[i]; ++i)
        if (inf->path[i] == '\\' && inf->path[i-1] == '\\') return 13;
    u32 key, err;
    if (remove) {
        // DelReg can refer to the same sections as AddReg. Trailing
        // data is not used to select the value to delete.
        if (!apply) return 0;
        if (!label) err = RegDeleteTreeW(root, inf->path);
        else {
            err = RegOpenKeyExA(root, path, 0, 2, &key);
            if (!err) {
                err = RegDeleteValueA(key, label);
                RegCloseKey(key);
            }
        }
        return err == 2 || err == 3 ? 0 : err;
    }
    u32 flags = 0, number = 0;
    if (count >= 4 && *inf->fields[3] && !inf_number(inf->fields[3], &flags)) return 13;
    const char *value = count >= 5 ? inf->fields[4] : "";
    if (flags == 0x10001) {
        if (!inf_number(value, &number)) return 13;
    } else if (flags && flags != 0x20000 && flags != 0x10) return 50;
    if (!apply) return 0;
    err = RegCreateKeyExA(root, path, 0, NULL, 0, 2, NULL, &key, NULL);
    if (err) return err;
    if (flags == 0x10001)
        err = RegSetValueExA(key, label, 0, 4, &number, sizeof number);
    else if (flags != 0x10 && count >= 3)
        err = RegSetValueExA(key, label, 0, flags ? 2 : 1, value, strlen(value) + 1);
    RegCloseKey(key);
    return err;
}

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
        __builtin_memcpy(inf->system + 12, sys + n - 1, strlen(sys + n - 1) + 1);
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
    free(inf);
    return error ? 0x80070000 | (error & 0xffff) : 0;
}
u32 WIN(RegInstall, 12) RegInstall(u32 module, const char *section, const InfTable *table) {
    return RegInstallA(module, section, table);
}
