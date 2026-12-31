// SPDX-License-Identifier: MIT
// SetupAPI INF files for setup programs: reading lines and installing the
// CopyFiles, AddReg and DelReg directives of a section. A directive that is
// not supported fails before any file or value changes.
#include "dispatcher.h"
#ifndef _M_IX86
typedef unsigned char u8;
#endif
int memcmp(const void *, const void *, size_t);
void *malloc(size_t);
void free(void *);
u32 __stdcall GetLastError(void);
#include "inf.h"
#ifdef _M_IX86
#include "advpack.h"
enum { INF_NO_PROPERTY = 6 };
#else
enum { INF_NO_PROPERTY = 13 };
#endif

DISPATCH_IMPORT int __stdcall CloseHandle(uintptr_t);
DISPATCH_IMPORT uintptr_t __stdcall CreateFileW(const u16 *, u32, u32, const void *, u32, u32, uintptr_t);
DISPATCH_IMPORT int __stdcall ReadFile(uintptr_t, void *, u32, u32 *, void *);
DISPATCH_IMPORT int __stdcall GetFileSizeEx(uintptr_t, int64_t *);
u32 __stdcall GetFileAttributesA(const char *);
int __stdcall CopyFileA(const char *, const char *, int);
int __stdcall MoveFileExA(const char *, const char *, u32);
int __stdcall DeleteFileA(const char *);
int __stdcall CreateDirectoryA(const char *, const void *);
u32 __stdcall GetTempFileNameA(const char *, const char *, u32, char *);
u32 __stdcall GetFullPathNameA(const char *, u32, char *, char **);
u32 __stdcall GetFileVersionInfoSizeA(const char *, u32 *);
int __stdcall GetFileVersionInfoA(const char *, u32, u32, void *);
int __stdcall VerQueryValueA(const void *, const char *, void **, u32 *);
int __stdcall WideCharToMultiByte(u32, u32, const u16 *, int, char *, int, const char *, int *);
uintptr_t __stdcall SetupDiGetClassDevsW(const void *, const u16 *, uintptr_t, u32);

#define INVALID ((void *)UINTPTR_MAX)
enum { INF_MAGIC = 0x464e4957, INF_LIMIT = 1024 * 1024, INF_PATH = 260 };
enum { ERR_LINE = 0xe0000102u, ERR_SECTION = 0xe0000101u, ERR_STYLE = 0xe0000100u };
typedef struct {
    u32 magic;
    // Too large for a stack frame: a list being walked and an expanded value.
    char directory[INF_PATH], names[4096], value[2048];
    RegInf inf;
} SetupInf;
typedef SetupInf *InfHandle;
typedef void *QueueHandle;
typedef struct { SetupInf *inf, *current; u32 section, line; } InfContext;
typedef u32 (__stdcall *QueueCallback)(void *, u32, uintptr_t, uintptr_t);
typedef struct { const char *target, *source; u32 error, flags; } FilePathsA;
int __stdcall SetupIterateCabinetW(const u16 *, u32, QueueCallback, void *);

#ifdef _M_IX86
#define INF_NATIVE NATIVE_FOLDER
#else
#define INF_NATIVE 1
#endif
static int inf_fail(u32 error) {
    SetLastError(error);
    return 0;
}
static uintptr_t inf_open(const char *path) {
    u16 wide[INF_PATH];
    if (!MultiByteToWideChar(0, 0, path, -1, wide, INF_PATH)) return UINTPTR_MAX;
    return CreateFileW(wide, 0x80000000u, 1, NULL, 3, 0, 0);
}
static void *inf_refuse(u32 error) {
    SetLastError(error);
    return INVALID;
}
static SetupInf *inf_handle(SetupInf *h) {
    return h && (void *)h != INVALID && h->magic == INF_MAGIC ? h : NULL;
}

// Copy a line, because reading its fields changes it. The key ends at the
// first equals sign outside quotes; without one the whole line is the value.
static char *inf_line(RegInf *inf, unsigned index, char **key) {
    __builtin_memcpy(inf->line, inf->lines[index], inf_length(inf->lines[index]) + 1);
    *key = NULL;
    int quoted = 0;
    for (char *p = inf->line; *p; ++p) {
        if (*p == '"') quoted = !quoted;
        if (*p != '=' || quoted) continue;
        *p = 0;
        *key = inf_trim(inf->line);
        return inf_trim(p + 1);
    }
    return inf->line;
}

InfHandle WIN(SetupOpenInfFileA, 16)
    SetupOpenInfFileA(const char *name, const char *class, u32 style, u32 *line) {
    (void)class;
    if (line) *line = 0;
    if (!name || !*name || !(style & 3)) return inf_refuse(87);
    char path[INF_PATH], *part = NULL;
    int bare = 1;
    for (const char *p = name; *p; ++p)
        if (*p == '\\' || *p == '/' || *p == ':') bare = 0;
    unsigned n = inf_length(name);
    if (bare && n < INF_PATH - 16) {
        __builtin_memcpy(path, "C:\\Windows\\INF\\", 15);
        __builtin_memcpy(path + 15, name, n + 1);
        part = path + 15;
    } else {
        n = GetFullPathNameA(name, INF_PATH, path, &part);
        if (!n || n >= INF_PATH || !part) return inf_refuse(206);
    }
    uintptr_t file = inf_open(path);
    if (file == UINTPTR_MAX) return INVALID;
    int64_t length = 0;
    u32 size = GetFileSizeEx(file, &length) && length <= INF_LIMIT ? length : 0, got = 0;
    SetupInf *h = size ? malloc(sizeof *h + size + 2) : NULL;
    int ok = h && ReadFile(file, h->inf.text, size, &got, NULL) && got == size;
    CloseHandle(file);
    if (!ok) {
        free(h);
        return inf_refuse(!size ? 13 : h ? 30 : 8);
    }
    char *text = h->inf.text;
    text[size] = text[size + 1] = 0;
    if (size >= 2 && (u8)text[0] == 0xff && (u8)text[1] == 0xfe) {
        char *ansi = malloc(size + 1);
        int len = ansi ? WideCharToMultiByte(0, 0, (const u16 *)(text + 2), size / 2 - 1, ansi, size, NULL, NULL) : 0;
        if (len > 0) __builtin_memcpy(text, ansi, len);
        text[len > 0 ? len : 0] = 0;
        free(ansi);
        size = len > 0 ? len : 0;
    }
    for (u32 i = 0; i < size; ++i)
        if (!text[i]) size = 0;
    h->inf.sections_used = h->inf.lines_used = h->inf.strings_used = 0;
    InfSection *version = size && inf_parse(&h->inf) ? inf_section(&h->inf, "Version") : NULL;
    int known = 0;
    for (unsigned i = version ? version->start : 0; version && i < version->end; ++i) {
        char *key, *value = inf_line(&h->inf, i, &key);
        if (!key || !inf_equal(key, "Signature")) continue;
        value = inf_field(&value);
        known = value && (inf_equal(value, "$CHICAGO$") || inf_equal(value, "$Windows NT$") ||
                          inf_equal(value, "$Windows 95$"));
    }
    if (!known) {
        free(h);
        return inf_refuse(version ? ERR_STYLE : size ? ERR_SECTION : 13);
    }
    h->magic = INF_MAGIC;
    *part = 0;
    __builtin_memcpy(h->directory, path, inf_length(path) + 1);
    return h;
}

void WIN(SetupCloseInfFile, 4) SetupCloseInfFile(SetupInf *h) {
    if (!inf_handle(h)) return;
    h->magic = 0;
    free(h);
}

int WIN(SetupGetInfInformationA, 20)
    SetupGetInfInformationA(const void *spec, u32 control, u32 *out, u32 size, u32 *required) {
    SetupInf *h = NULL;
    if (control == 1) h = inf_handle((SetupInf *)spec);
    else if (control >= 2 && control <= 5) h = SetupOpenInfFileA(spec, NULL, 3, NULL);
    else return inf_fail(87);
    if (!inf_handle(h)) return control == 1 ? inf_fail(6) : 0;
    if (control != 1) SetupCloseInfFile(h);
    if (required) *required = 12;
    if (!out) return size ? inf_fail(87) : 1;
    if (size < 12) return inf_fail(122);
    out[0] = 2; // INF_STYLE_WIN4
    out[1] = 1;
    out[2] = 0;
    return 1;
}

// The first matching line of a section at or after a position.
static int inf_find(SetupInf *h, u32 section, u32 line, const char *wanted, InfContext *out) {
    RegInf *inf = &h->inf;
    if (section < inf->sections_used) {
        InfSection *s = &inf->sections[section];
        for (; line < s->end - s->start; ++line) {
            char *key;
            inf_line(inf, s->start + line, &key);
            if (wanted && (!key || !inf_equal(key, wanted))) continue;
            *out = (InfContext){h, h, section, line};
            return 1;
        }
    }
    return inf_fail(ERR_LINE);
}

int WIN(SetupFindFirstLineA, 16)
    SetupFindFirstLineA(SetupInf *h, const char *section, const char *key, InfContext *out) {
    if (!inf_handle(h)) return inf_fail(6);
    if (!section || !out) return inf_fail(87);
    InfSection *s = inf_section(&h->inf, section);
    return s ? inf_find(h, s - h->inf.sections, 0, key, out) : inf_fail(ERR_LINE);
}

int WIN(SetupFindNextLine, 8) SetupFindNextLine(const InfContext *in, InfContext *out) {
    if (!in || !out || !inf_handle(in->inf)) return inf_fail(87);
    return inf_find(in->inf, in->section, in->line + 1, NULL, out);
}

int WIN(SetupGetLineTextA, 28)
    SetupGetLineTextA(const InfContext *context, SetupInf *h, const char *section, const char *key,
                      char *out, u32 size, u32 *required) {
    InfContext found;
    if (context) found = *context;
    else if (!section || !key) return inf_fail(87);
    else if (!SetupFindFirstLineA(h, section, key, &found)) return 0;
    if (!inf_handle(found.inf) || found.section >= found.inf->inf.sections_used) return inf_fail(87);
    RegInf *inf = &found.inf->inf;
    InfSection *s = &inf->sections[found.section];
    if (found.line >= s->end - s->start) return inf_fail(87);
    char *name, *rest = inf_line(inf, s->start + found.line, &name);
    u32 n = 0;
    for (int first = 1; rest; first = 0) {
        char *field = inf_field(&rest);
        if (!field || !inf_expand(inf, field, inf->fields[0])) return inf_fail(13);
        if (!first) {
            if (out && n < size) out[n] = ',';
            ++n;
        }
        for (const char *p = inf->fields[0]; *p; ++p, ++n)
            if (out && n < size) out[n] = *p;
    }
    if (out && n < size) out[n] = 0;
    if (required) *required = ++n;
    else ++n;
    return !out || n <= size ? 1 : inf_fail(122);
}

// ---- File queue
// Sections are installed at once, so a queue only has to be a valid handle.
QueueHandle WIN(SetupOpenFileQueue, 0) SetupOpenFileQueue(void) {
    void *queue = malloc(4);
    return queue ? queue : INVALID;
}
int WIN(SetupCloseFileQueue, 4) SetupCloseFileQueue(void *queue) {
    if (!queue || queue == INVALID) return inf_fail(6);
    free(queue);
    return 1;
}

enum { QUEUE_START = 1, QUEUE_END, SUB_START, SUB_END, COPY_START = 11, COPY_END, COPY_ERROR };
u32 WIN(SetupDefaultQueueCallbackA, 16)
    SetupDefaultQueueCallbackA(void *context, u32 event, uintptr_t first, uintptr_t second) {
    (void)context; (void)first; (void)second;
    // Without a window an error ends the installation.
    return event == QUEUE_START || event == SUB_START || event == COPY_START;
}

static const char *inf_directory(u32 id) {
    switch (id) {
    case 10: return "C:\\Windows";
    case 11: return INF_NATIVE ? "C:\\Windows\\System32" : "C:\\Windows\\SysWOW64";
    case 12: return "C:\\Windows\\System32\\drivers";
    case 17: return "C:\\Windows\\INF";
    case 18: return "C:\\Windows\\Help";
    case 20: return "C:\\Windows\\Fonts";
    case 24: case 30: return "C:";
    case 16422: return "C:\\Program Files (x86)";
    case 16427: return "C:\\Program Files (x86)\\Common Files";
    }
    return NULL;
}

static int inf_append(char *path, const char *part) {
    while (*part == '\\') ++part;
    unsigned n = inf_length(path), extra = inf_length(part);
    if (n && path[n - 1] == '\\') --n;
    if (n + extra + 2 > INF_PATH) return 0;
    path[n] = extra ? '\\' : 0;
    __builtin_memcpy(path + n + 1, part, extra + 1);
    return 1;
}

// A name from the INF never leaves the directory it is joined to.
static int inf_relative(const char *path) {
    for (const char *p = path; *p;) {
        const char *start = p;
        for (; *p && *p != '\\'; ++p)
            if (*p == ':' || *p == '/' || (u8)*p < 32) return 0;
        if (p - start == 2 && start[0] == '.' && start[1] == '.') return 0;
        if (*p) ++p;
    }
    return 1;
}

// Field `index` of the line `key` with strings replaced, or NULL.
static const char *inf_value(RegInf *inf, const char *section, const char *key, unsigned index, char *out) {
    InfSection *s = inf_section(inf, section);
    for (unsigned i = s ? s->start : 0; s && i < s->end; ++i) {
        char *name, *rest = inf_line(inf, i, &name);
        if (!name || !inf_expand(inf, name, out) || !inf_equal(out, key)) continue;
        for (unsigned f = 0; rest; ++f) {
            char *field = inf_field(&rest);
            if (!field) return NULL;
            if (f == index) return inf_expand(inf, field, out) ? out : NULL;
        }
        return NULL;
    }
    return NULL;
}

static int inf_target(SetupInf *h, const char *section, char *path) {
    RegInf *inf = &h->inf;
    char *text = h->value;
    const char *value = inf_value(inf, "DestinationDirs", section, 0, text);
    const char *key = value ? section : "DefaultDestDir";
    if (!value) value = inf_value(inf, "DestinationDirs", key, 0, text);
    u32 id;
    const char *base = value && inf_number(value, &id) ? inf_directory(id) : NULL;
    if (!base) return 0;
    __builtin_memcpy(path, base, inf_length(base) + 1);
    value = inf_value(inf, "DestinationDirs", key, 1, text);
    return !value || (inf_relative(value) && inf_append(path, value));
}

// Subdirectories of a source file and of its disk, both optional.
static int inf_source(SetupInf *h, const char *root, const char *name, char *path) {
    RegInf *inf = &h->inf;
    char *text = h->value;
    if (inf_length(root) >= INF_PATH) return 0;
    __builtin_memcpy(path, root, inf_length(root) + 1);
    const char *disk = inf_value(inf, "SourceDisksFiles", name, 0, text);
    if (disk) {
        char id[16];
        unsigned n = inf_length(disk);
        if (n >= sizeof id) return 0;
        __builtin_memcpy(id, disk, n + 1);
        const char *folder = inf_value(inf, "SourceDisksNames", id, 3, text);
        if (folder && (!inf_relative(folder) || !inf_append(path, folder))) return 0;
        folder = inf_value(inf, "SourceDisksFiles", name, 1, text);
        if (folder && (!inf_relative(folder) || !inf_append(path, folder))) return 0;
    }
    return inf_append(path, name);
}

static uint64_t inf_file_version(const char *path) {
    u32 handle, size = GetFileVersionInfoSizeA(path, &handle), n = 0, *fixed = NULL;
    void *block = size ? malloc(size) : NULL;
    uint64_t version = 0;
    if (block && GetFileVersionInfoA(path, 0, size, block) &&
        VerQueryValueA(block, "\\", (void **)&fixed, &n) && n >= 16)
        version = (uint64_t)fixed[2] << 32 | fixed[3];
    free(block);
    return version;
}

typedef struct {
    SetupInf *h;
    const char *root;
    u32 flags;
    QueueCallback call;
    void *user;
} InfCopy;

// Replace a file only once its copy is complete.
static u32 inf_replace(const char *source, const char *target) {
    char folder[INF_PATH], temporary[INF_PATH];
    unsigned n = inf_length(target);
    __builtin_memcpy(folder, target, n + 1);
    while (n && folder[n - 1] != '\\') --n;
    folder[n ? n - 1 : 0] = 0;
    // Create the missing levels of the destination below the drive.
    for (unsigned i = 3; i < n; ++i)
        if (folder[i] == '\\' || !folder[i]) {
            char saved = folder[i];
            folder[i] = 0;
            if (!CreateDirectoryA(folder, NULL) && GetLastError() != 183) return GetLastError();
            folder[i] = saved;
        }
    if (!GetTempFileNameA(folder, "INF", 0, temporary)) return GetLastError();
    if (CopyFileA(source, temporary, 0) && MoveFileExA(temporary, target, 1)) return 0;
    u32 error = GetLastError();
    DeleteFileA(temporary);
    return error ? error : 29;
}

static u32 inf_copy(InfCopy *c, const char *source, const char *target, u32 style) {
    enum { NEWER = 4, NO_OVERWRITE = 8, NEWER_ONLY = 0x10000, TARGET_NEWER = 0x20000 };
    // CopyFiles line flags: 0x10 never overwrites, 0x20 keeps a newer file,
    // 0x400 only replaces.
    int exists = GetFileAttributesA(target) != UINT32_MAX;
    if (exists && ((c->flags & NO_OVERWRITE) || (style & 0x10))) return 0;
    if (!exists && (style & 0x400)) return 0;
    FilePathsA paths = {target, source, 0, 0};
    if (exists && ((c->flags & (NEWER | NEWER_ONLY)) || (style & 0x20))) {
        uint64_t have = inf_file_version(target), offered = inf_file_version(source);
        if (have > offered && !c->call(c->user, TARGET_NEWER, (uintptr_t)&paths, 0)) return 0;
        if (have && have == offered && (c->flags & NEWER_ONLY)) return 0;
    }
    u32 answer = c->call(c->user, COPY_START, (uintptr_t)&paths, 0);
    if (answer == 2) return 0; // FILEOP_SKIP
    if (answer != 1) return 995;
    for (;;) {
        paths.error = inf_replace(source, target);
        if (!paths.error) break;
        answer = c->call(c->user, COPY_ERROR, (uintptr_t)&paths, 0);
        if (answer == 2) return 0;
        if (answer != 1) return paths.error;
    }
    c->call(c->user, COPY_END, (uintptr_t)&paths, 0);
    return 0;
}

static u32 inf_copy_row(InfCopy *c, const char *folder, const char *target, const char *source, u32 style) {
    char from[INF_PATH], to[INF_PATH];
    unsigned n = inf_length(folder);
    __builtin_memcpy(to, folder, n + 1);
    if (!*source) source = target;
    if (!*target || !inf_relative(target) || !inf_relative(source) || !inf_append(to, target) ||
        !inf_source(c->h, c->root, source, from))
        return 13;
    if (style & ~0x7ffu) return 50;
    return c->call ? inf_copy(c, from, to, style) : 0;
}

// Without a callback only verify the rows.
static u32 inf_copy_files(InfCopy *c, char *list) {
    RegInf *inf = &c->h->inf;
    char folder[INF_PATH], *names = c->h->names;
    __builtin_memcpy(names, list, inf_length(list) + 1);
    for (list = names; list;) {
        char *name = inf_field(&list);
        if (!name || !*name) return 13;
        if (*name == '@') {
            if (!inf_target(c->h, "DefaultDestDir", folder)) return 50;
            u32 error = inf_copy_row(c, folder, name + 1, "", 0);
            if (error) return error;
            continue;
        }
        InfSection *s = inf_section(inf, name);
        if (!s) return ERR_SECTION;
        if (!inf_target(c->h, name, folder)) return 50;
        for (unsigned i = s->start; i < s->end; ++i) {
            char fields[2][INF_PATH] = {"", ""}, *key, *rest = inf_line(inf, i, &key);
            u32 style = 0;
            if (key) return 13;
            for (unsigned f = 0; rest; ++f) {
                char *field = inf_field(&rest);
                if (!field || f > 4 || !inf_expand(inf, field, inf->fields[0])) return 13;
                if (f < 2) {
                    unsigned n = inf_length(inf->fields[0]);
                    if (n >= INF_PATH) return 206;
                    __builtin_memcpy(fields[f], inf->fields[0], n + 1);
                } else if (f == 3 && *inf->fields[0] && !inf_number(inf->fields[0], &style))
                    return 13;
            }
            u32 error = inf_copy_row(c, folder, fields[0], fields[1], style);
            if (error) return error;
        }
    }
    return 0;
}

// DelFiles names sections with one file per line. A missing file is fine.
static u32 inf_delete_files(SetupInf *h, char *list, int apply) {
    char folder[INF_PATH], path[INF_PATH], *names = h->names;
    __builtin_memcpy(names, list, inf_length(list) + 1);
    for (list = names; list;) {
        char *name = inf_field(&list);
        InfSection *s = name && *name ? inf_section(&h->inf, name) : NULL;
        if (!s) return ERR_SECTION;
        if (!inf_target(h, name, folder)) return 50;
        for (unsigned i = s->start; i < s->end; ++i) {
            char *key, *rest = inf_line(&h->inf, i, &key), *file = key ? NULL : inf_field(&rest);
            __builtin_memcpy(path, folder, sizeof path);
            if (!file || !inf_expand(&h->inf, file, h->value) || !*h->value || !inf_relative(h->value) ||
                !inf_append(path, h->value))
                return 13;
            if (apply && !DeleteFileA(path) && GetLastError() != 2 && GetLastError() != 3) return GetLastError();
        }
    }
    return 0;
}

static u32 inf_registry(SetupInf *h, char *list, int remove, int apply) {
    RegInf *inf = &h->inf;
    char *names = h->names;
    __builtin_memcpy(names, list, inf_length(list) + 1);
    for (list = names; list;) {
        char *name = inf_field(&list);
        InfSection *s = name && *name ? inf_section(inf, name) : NULL;
        if (!s) return ERR_SECTION;
        for (unsigned i = s->start; i < s->end; ++i) {
            u32 error = inf_row(inf, inf->lines[i], remove, apply);
            if (error) return error;
        }
    }
    return 0;
}

// Directives without support, with the flag that selects them. Zero always applies.
static const struct { const char *name; u32 flag; } inf_refused[] = {
    {"UpdateInis", 2}, {"UpdateIniFields", 2}, {"Ini2Reg", 8}, {"BitReg", 4},
    {"RenFiles", 16}, {"LogConfig", 1}, {"RegisterDlls", 64}, {"UnregisterDlls", 128},
    {"ProfileItems", 256}, {"CopyINF", 512},
};

#include "setup_services.h"
int WIN(SetupInstallFromInfSectionA, 44)
    SetupInstallFromInfSectionA(uintptr_t owner, SetupInf *h, const char *section, u32 flags, uintptr_t key,
                                const char *source, u32 copy, QueueCallback call, void *user,
                                uintptr_t devices, void *device) {
    enum { REGISTRY = 4, FILES = 16 };
    (void)key; // HKR rows are refused.
    if (!inf_handle(h)) return inf_fail(6);
    if (!section) return inf_fail(87);
    if ((devices && devices != UINTPTR_MAX) || device) return inf_fail(50);
    RegInf *inf = &h->inf;
    InfSection *s = inf_section(inf, section);
    if (!s) return inf_fail(ERR_SECTION);
    if (!call) call = (QueueCallback)SetupDefaultQueueCallbackA;
    InfCopy files = {h, source ? source : h->directory, copy, NULL, user};
    // First verify everything, then copy files, then write the registry.
    u32 error = 0, rows = 0;
    for (unsigned pass = 0; pass < 3 && !error; ++pass) {
        if (pass == 1) {
            if (!rows) continue;
            files.call = call;
            if (!call(user, QUEUE_START, owner, 0)) { error = 995; break; }
            if (!call(user, SUB_START, 0, rows)) error = 995;
        }
        for (unsigned i = s->start; i < s->end && !error; ++i) {
            char *name, *list = inf_line(inf, i, &name);
            if (!name) continue;
            int remove = inf_equal(name, "DelReg");
            if (inf_equal(name, "CopyFiles")) {
                if (pass == 2 || !(flags & FILES)) continue;
                error = inf_copy_files(&files, list);
                ++rows;
            } else if (inf_equal(name, "DelFiles")) {
                if (pass != 1 && (flags & FILES)) error = inf_delete_files(h, list, pass == 2);
            } else if (remove || inf_equal(name, "AddReg")) {
                if (pass != 1 && (flags & REGISTRY)) error = inf_registry(h, list, remove, pass == 2);
            } else if (!pass)
                for (unsigned j = 0; j < sizeof inf_refused / sizeof *inf_refused; ++j)
                    if ((flags & inf_refused[j].flag) && inf_equal(name, inf_refused[j].name)) error = 50;
        }
        if (pass == 1) {
            call(user, SUB_END, 0, 0);
            call(user, QUEUE_END, !error, 0);
        }
    }
    return error ? inf_fail(error) : 1;
}

// ---- Cabinets with ANSI callbacks
typedef struct { const char *name; u32 size, error; u16 date, time, attributes; char target[260]; } MemberA;
typedef struct { const u16 *name; u32 size, error; u16 date, time, attributes, target[260]; } MemberW;
typedef struct { const u16 *text[3]; u16 set, index; } CabinetW;
typedef struct { const u16 *target, *source; u32 error, flags; } FilePathsW;
typedef struct { QueueCallback call; void *user; } CabinetCall;

static int inf_ansi(const u16 *text, char *out) {
    return WideCharToMultiByte(0, 0, text, -1, out, INF_PATH, NULL, NULL);
}

static u32 __stdcall cabinet_ansi(void *user, u32 event, uintptr_t first, uintptr_t second) {
    CabinetCall *c = user;
    char text[3][INF_PATH];
    if (event == 0x11) {
        MemberW *w = (void *)first;
        MemberA a = {text[0], w->size, w->error, w->date, w->time, w->attributes, ""};
        if (!inf_ansi(w->name, text[0]) || !inf_ansi((const u16 *)second, text[1])) return 0;
        u32 answer = c->call(c->user, event, (uintptr_t)&a, (uintptr_t)text[1]);
        a.target[259] = 0;
        if (answer == 1 && !MultiByteToWideChar(0, 0, a.target, -1, w->target, 260)) return 0;
        return answer;
    }
    if (event == 0x13) {
        FilePathsW *w = (void *)first;
        FilePathsA a = {text[0], text[1], w->error, w->flags};
        if (!inf_ansi(w->target, text[0]) || !inf_ansi(w->source, text[1])) return 1113;
        return c->call(c->user, event, (uintptr_t)&a, second);
    }
    CabinetW *w = (void *)first;
    struct { const char *text[3]; u16 set, index; } a = {{text[0], text[1], text[2]}, w->set, w->index};
    for (unsigned i = 0; i < 3; ++i)
        if (!inf_ansi(w->text[i], text[i])) return 1113;
    return c->call(c->user, event, (uintptr_t)&a, second);
}

int WIN(SetupIterateCabinetA, 16)
    SetupIterateCabinetA(const char *path, u32 reserved, QueueCallback call, void *user) {
    u16 wide[INF_PATH];
    if (!path || !call || !MultiByteToWideChar(0, 0, path, -1, wide, INF_PATH)) return inf_fail(87);
    CabinetCall context = {call, user};
    return SetupIterateCabinetW(wide, reserved, cabinet_ansi, &context);
}


// Add an INF to C:\Windows\INF as oemN.inf. An identical file keeps its name.
static int inf_same(const char *a, const char *b) {
    uintptr_t files[2] = {inf_open(a), inf_open(b)};
    char *data[2] = {malloc(4096), malloc(4096)};
    int same = files[0] != UINTPTR_MAX && files[1] != UINTPTR_MAX && data[0] && data[1];
    while (same) {
        u32 got[2] = {0, 0};
        same = ReadFile(files[0], data[0], 4096, &got[0], NULL) && ReadFile(files[1], data[1], 4096, &got[1], NULL) &&
               got[0] == got[1] && !memcmp(data[0], data[1], got[0]);
        if (!got[0]) break;
    }
    for (int i = 0; i < 2; ++i) {
        if (files[i] != UINTPTR_MAX) CloseHandle(files[i]);
        free(data[i]);
    }
    return same;
}

int WIN(SetupCopyOEMInfA, 32)
    SetupCopyOEMInfA(const char *source, const char *media, u32 kind, u32 style, char *out, u32 size,
                     u32 *required, char **component) {
    enum { DELETE_SOURCE = 1, REPLACE_ONLY = 2, NO_OVERWRITE = 8 };
    (void)media;
    if (!source || kind > 2) return inf_fail(87);
    if (style & ~(u32)(DELETE_SOURCE | REPLACE_ONLY | NO_OVERWRITE)) return inf_fail(50);
    SetupInf *check = SetupOpenInfFileA(source, NULL, 2, NULL);
    if (!inf_handle(check)) return 0;
    SetupCloseInfFile(check);
    char path[INF_PATH] = "C:\\Windows\\INF\\oem";
    enum { DIGITS = 18, NAME = 15 };
    int exists = 0;
    for (unsigned number = 0; number < 1000; ++number) {
        char digits[4];
        unsigned n = 0, at = DIGITS;
        for (unsigned v = number; n < 3 && (v || !n); v /= 10) digits[n++] = '0' + v % 10;
        while (n) path[at++] = digits[--n];
        __builtin_memcpy(path + at, ".inf", 5);
        exists = GetFileAttributesA(path) != UINT32_MAX;
        if (!exists || inf_same(source, path)) break;
        if (number == 999) return inf_fail(80);
    }
    u32 length = inf_length(path) + 1;
    if (required) *required = length;
    if (out && size < length) return inf_fail(122);
    if (!exists) {
        if (style & REPLACE_ONLY) return inf_fail(2);
        u32 error = inf_replace(source, path);
        if (error) return inf_fail(error);
    }
    if (out) __builtin_memcpy(out, path, length);
    if (out && component) *component = out + NAME;
    if (exists && (style & NO_OVERWRITE)) return inf_fail(80);
    if (style & DELETE_SOURCE) DeleteFileA(source);
    return 1;
}

int WIN(SetupCopyOEMInfW, 32)
    SetupCopyOEMInfW(const u16 *source, const u16 *media, u32 kind, u32 style, u16 *out, u32 size,
                     u32 *required, u16 **component) {
    (void)media;
    char from[INF_PATH], to[INF_PATH], *leaf = NULL;
    if (!source) return inf_fail(87);
    if (!inf_ansi(source, from)) return inf_fail(1113);
    // The name of the copy has only plain letters, so both lengths agree.
    if (!SetupCopyOEMInfA(from, NULL, kind, style, to, out && size < INF_PATH ? size : INF_PATH, required, &leaf)) return 0;
    for (u32 i = 0; out && i <= inf_length(to); ++i) out[i] = (u8)to[i];
    if (out && component) *component = out + (leaf - to);
    return 1;
}

// Remove the copy of an INF. The programs that it has installed stay.
int WIN(SetupUninstallOEMInfA, 12) SetupUninstallOEMInfA(const char *name, u32 flags, void *reserved) {
    enum { FORCE = 1, DIGITS = 18 };
    if (!name || (flags & ~(u32)FORCE) || reserved) return inf_fail(87);
    char path[INF_PATH] = "C:\\Windows\\INF\\oem";
    unsigned at = DIGITS, n = 3;
    for (unsigned i = 0; i < 3; ++i)
        if ((name[i] | 0x20) != "oem"[i]) return inf_fail(0xe000023c); // not a third-party INF
    while (name[n] >= '0' && name[n] <= '9' && n < 8) path[at++] = name[n++];
    if (n == 3) return inf_fail(0xe000023c);
    for (unsigned i = 0; i < 5; ++i)
        if ((name[n + i] | (i && i < 4 ? 0x20 : 0)) != ".inf"[i]) return inf_fail(0xe000023c);
    __builtin_memcpy(path + at, ".inf", 5);
    return DeleteFileA(path);
}
int WIN(SetupUninstallOEMInfW, 12) SetupUninstallOEMInfW(const u16 *name, u32 flags, void *reserved) {
    char text[INF_PATH];
    if (!name || !inf_ansi(name, text)) return inf_fail(87);
    return SetupUninstallOEMInfA(text, flags, reserved);
}
#include "setup_classes.h"

// PE32 programs see no device nodes, so no set is ever valid there. The nodes
// of PE32+ programs have no properties for class installers.
uintptr_t WIN(SetupDiGetClassDevsA, 16)
    SetupDiGetClassDevsA(const void *class, const char *filter, uintptr_t parent, u32 flags) {
    u16 wide[INF_PATH];
    if (filter && !MultiByteToWideChar(0, 0, filter, -1, wide, INF_PATH)) {
        inf_fail(87);
        return UINTPTR_MAX;
    }
    return SetupDiGetClassDevsW(class, filter ? wide : NULL, parent, flags);
}
#ifdef _M_IX86
int WIN(SetupDiEnumDeviceInfo, 12) SetupDiEnumDeviceInfo(u32 set, u32 index, void *out) {
    (void)set; (void)index; (void)out;
    return inf_fail(6);
}
int WIN(SetupDiDestroyDeviceInfoList, 4) SetupDiDestroyDeviceInfoList(u32 set) {
    (void)set;
    return inf_fail(6);
}
#endif
int WIN(SetupDiGetDeviceRegistryPropertyA, 28)
    SetupDiGetDeviceRegistryPropertyA(uintptr_t set, void *device, u32 property, u32 *kind, void *out, u32 size, u32 *required) {
    (void)set; (void)device; (void)property; (void)kind; (void)out; (void)size;
    if (required) *required = 0;
    return inf_fail(INF_NO_PROPERTY);
}
#ifdef _M_IX86
int WIN(SetupDiGetDeviceRegistryPropertyW, 28)
    SetupDiGetDeviceRegistryPropertyW(uintptr_t set, void *device, u32 property, u32 *kind, void *out, u32 size, u32 *required) {
    return SetupDiGetDeviceRegistryPropertyA(set, device, property, kind, out, size, required);
}
int WIN(SetupDiGetDeviceInstanceIdA, 20)
    SetupDiGetDeviceInstanceIdA(uintptr_t set, void *device, char *out, u32 size, u32 *required) {
    (void)set; (void)device; (void)out; (void)size;
    if (required) *required = 0;
    return inf_fail(6);
}
#endif
int WIN(SetupDiSetDeviceRegistryPropertyA, 20)
    SetupDiSetDeviceRegistryPropertyA(uintptr_t set, void *device, u32 property, const void *data, u32 size) {
    (void)set; (void)device; (void)property; (void)data; (void)size;
    return inf_fail(INF_NO_PROPERTY);
}

#ifdef _M_IX86
// File paths are never redirected for 32-bit programs, except for modules.
// The per-thread switch selects what "the system directory" means, also of an INF.
int WIN(Wow64DisableWow64FsRedirection, 4) Wow64DisableWow64FsRedirection(u32 *old) {
    if (!old) return inf_fail(87);
    *old = INF_NATIVE;
    INF_NATIVE = 1;
    return 1;
}
int WIN(Wow64RevertWow64FsRedirection, 4) Wow64RevertWow64FsRedirection(u32 old) {
    INF_NATIVE = old == 1;
    return 1;
}
u8 WIN(Wow64EnableWow64FsRedirection, 4) Wow64EnableWow64FsRedirection(u8 enable) {
    INF_NATIVE = !enable;
    return 1;
}
#endif
