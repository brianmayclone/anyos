// SPDX-License-Identifier: MIT
// Parser of Windows INF text and its AddReg and DelReg rows, shared by the
// ADVPACK and SetupAPI entry points of both widths.
#pragma once

// Predefined registry handles are sign-extended on Win64.
#define HIVE(value) ((uintptr_t)(intptr_t)(int32_t)(value))
long __stdcall RegCreateKeyExA(uintptr_t, const char *, u32, char *, u32, u32, void *, uintptr_t *, u32 *);
long __stdcall RegOpenKeyExA(uintptr_t, const char *, u32, u32, uintptr_t *);
long __stdcall RegCloseKey(uintptr_t);
long __stdcall RegSetValueExA(uintptr_t, const char *, u32, u32, const void *, u32);
long __stdcall RegDeleteValueA(uintptr_t, const char *);
long __stdcall RegDeleteTreeW(uintptr_t, const u16 *);
int __stdcall MultiByteToWideChar(u32, u32, const char *, int, u16 *, int);

typedef struct { const char *name, *value; } InfPair;
typedef struct { char *name; unsigned start, end, hash; } InfSection;
typedef struct {
    // Graphics packages have thousands of sections and lines, so the tables lie
    // in one block of their own, see inf_release.
    InfSection *sections;
    char **lines;
    InfPair *strings;
    unsigned sections_used, lines_used, strings_used;
    char module[1024], system[1040];
    char line[4096], fields[5][2048];
    u16 path[480];
    char text[];
} RegInf;

static unsigned inf_length(const char *s) {
    unsigned n = 0;
    while (s[n]) ++n;
    return n;
}

static unsigned inf_lower(unsigned c) {
    return c >= 'A' && c <= 'Z' ? c + 32 : c;
}

static int inf_equal(const char *a, const char *b) {
    while (*a && inf_lower(*a) == inf_lower(*b)) { ++a; ++b; }
    return !*a && !*b;
}

static char *inf_trim(char *p) {
    while (*p == ' ' || *p == '\t') ++p;
    char *end = p + inf_length(p);
    while (end > p && (end[-1] == ' ' || end[-1] == '\t')) *--end = 0;
    return p;
}

static unsigned inf_hash(const char *name) {
    unsigned hash = 5381;
    while (*name) hash = hash * 33 + inf_lower((u8)*name++);
    return hash;
}
static InfSection *inf_section(RegInf *inf, const char *name) {
    unsigned hash = inf_hash(name);
    for (unsigned i = 0; i < inf->sections_used; ++i)
        if (inf->sections[i].hash == hash && inf_equal(inf->sections[i].name, name)) return &inf->sections[i];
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

static void inf_release(RegInf *inf) {
    free(inf->sections);
    inf->sections = NULL;
}

static int inf_parse(RegInf *inf) {
    size_t lines = 1, sections = 0;
    for (const char *c = inf->text; *c; ++c) {
        lines += *c == '\n' || *c == '\r';
        sections += *c == '[';
    }
    // Every string has a line of its own.
    inf->sections = malloc(sections * sizeof(InfSection) + lines * (sizeof(char *) + sizeof(InfPair)));
    if (!inf->sections) return 0;
    inf->strings = (InfPair *)(inf->sections + sections);
    inf->lines = (char **)(inf->strings + lines);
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
        // A quote that stays open spoils this line only: its fields cannot be read.
        if (*p) *p++ = 0;
        line = inf_trim(line);
        unsigned len = inf_length(line);
        if (!len) continue;
        if (len >= sizeof inf->line) return 0;
        if (*line == '[') {
            if (line[len-1] != ']') return 0;
            line[len-1] = 0;
            char *name = inf_trim(line + 1);
            if (!*name || inf_section(inf, name)) return 0;
            current = &inf->sections[inf->sections_used++];
            *current = (InfSection){name, inf->lines_used, inf->lines_used, inf_hash(name)};
        } else {
            if (!current) return 0;
            inf->lines[inf->lines_used++] = line;
            current->end++;
        }
    }
    InfSection *strings = inf_section(inf, "Strings");
    if (strings) for (unsigned i = strings->start; i < strings->end; ++i) {
        char *line = inf->lines[i], *rhs = inf_assignment(line);
        char *value = inf_field(&rhs), *name = inf_trim(line);
        if (!*name || !value || rhs) return 0;
        inf->strings[inf->strings_used++] = (InfPair){name, value};
    }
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

// A number between percent signs names a directory, unless [Strings] has it.
static const char *inf_directory(u32 id);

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
        u32 id;
        if (!value && inf_number(token, &id)) value = inf_directory(id);
        if (!value) return 0;
        while (*value) {
            if (used == 2047) return 0;
            dst[used++] = *value++;
        }
    }
    dst[used] = 0;
    return 1;
}

static u32 inf_row(RegInf *inf, const char *line, int remove, int apply) {
    char *cursor = inf->line;
    __builtin_memcpy(cursor, line, inf_length(line) + 1);
    unsigned count = 0;
    for (; cursor && count < 5; ++count) {
        char *field = inf_field(&cursor);
        if (!field) return 13;
        if ((!remove || count < 3) && !inf_expand(inf, field, inf->fields[count])) return 13;
    }
    if (cursor || count < 2) return 13;
    const char *hive = inf->fields[0], *path = inf->fields[1];
    const char *label = count >= 3 ? inf->fields[2] : NULL;
    uintptr_t root = inf_equal(hive, "HKCR") ? HIVE(0x80000000u) :
               inf_equal(hive, "HKCU") ? HIVE(0x80000001u) :
               inf_equal(hive, "HKLM") ? HIVE(0x80000002u) : 0;
    if (!root || !*path || *path == '\\' || path[inf_length(path)-1] == '\\' ||
        (label && !MultiByteToWideChar(0, 0, label, -1, inf->path, 480)) ||
        !MultiByteToWideChar(0, 0, path, -1, inf->path, 480)) return 13;
    for (unsigned i = 1; inf->path[i]; ++i)
        if (inf->path[i] == '\\' && inf->path[i-1] == '\\') return 13;
    uintptr_t key;
    u32 err;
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
        err = RegSetValueExA(key, label, 0, flags ? 2 : 1, value, inf_length(value) + 1);
    RegCloseKey(key);
    return err;
}
