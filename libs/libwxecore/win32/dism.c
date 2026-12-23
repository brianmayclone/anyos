// SPDX-License-Identifier: MIT
// dism.exe. Adds a signed Windows package (.cab) to the running system from
// its component manifests: files, assembly cache, directories and registry.
// Everything is read and checked before the first change, and a failure
// afterwards takes all changes back. Other servicing commands are refused.
#include <stddef.h>
#include <stdint.h>
typedef uint16_t W;
typedef uint8_t B;
typedef unsigned U;
typedef uintptr_t H;
#define API __declspec(dllimport)
API W *GetCommandLineW(void);
API H GetStdHandle(U);
API int WriteFile(H, const void *, U, U *, void *);
API int ReadFile(H, void *, U, U *, void *);
API H CreateFileW(const W *, U, U, void *, U, U, H);
API int CloseHandle(H);
API int GetFileSizeEx(H, int64_t *);
API U SetFilePointer(H, int, int *, U);
API int MoveFileExW(const W *, const W *, U);
API int CopyFileW(const W *, const W *, int);
API int DeleteFileW(const W *);
API int CreateDirectoryW(const W *, void *);
API int RemoveDirectoryW(const W *);
API U GetFileAttributesW(const W *);
API int SetFileAttributesW(const W *, U);
API U GetWindowsDirectoryW(W *, U);
API U GetCurrentProcessId(void);
API U GetLastError(void);
API void *VirtualAlloc(void *, size_t, U, U);
API int MultiByteToWideChar(U, U, const char *, int, W *, int);
API int WideCharToMultiByte(U, U, const W *, int, char *, int, const char *, int *);
API __declspec(noreturn) void ExitProcess(U);
API long RegCreateKeyExW(H, const W *, U, W *, U, U, void *, H *, U *);
API long RegOpenKeyExW(H, const W *, U, U, H *);
API long RegSetValueExW(H, const W *, U, U, const void *, U);
API long RegQueryValueExW(H, const W *, U *, U *, void *, U *);
API long RegDeleteValueW(H, const W *);
API long RegDeleteKeyExW(H, const W *, U, U);
API long RegCloseKey(H);
API int SetupIterateCabinetW(const W *, U, U (*)(void *, U, uintptr_t, uintptr_t), void *);
API U WinVerifyTrust(H, const void *, void *);
API int BCryptOpenAlgorithmProvider(H *, const W *, const W *, U);
API int BCryptCreateHash(H, H *, void *, U, void *, U, U);
API int BCryptHashData(H, const void *, U, U);
API int BCryptFinishHash(H, void *, U, U);
API int BCryptDestroyHash(H);
API long RtlGetVersion(void *);

enum {
    NOT_SUPPORTED = 50,
    INVALID_PARAMETER = 87,
    NO_MEMORY = 8,
    INVALID_DATA = 13,
    BAD_PACKAGE = 0x800f0805, // CBS_E_INVALID_PACKAGE
    NOT_APPLICABLE = 0x800f081e, // CBS_E_NOT_APPLICABLE
    SOURCE_MISSING = 0x800f081f, // CBS_E_SOURCE_MISSING
    HASH_MISMATCH = 0x80073712, // ERROR_SXS_COMPONENT_STORE_CORRUPT
};

void *memset(void *p, int c, size_t n) {
    B *b = p;
    while (n--)
        *b++ = (B)c;
    return p;
}
void *memcpy(void *p, const void *q, size_t n) {
    B *b = p;
    const B *s = q;
    while (n--)
        *b++ = *s++;
    return p;
}

// All records live until the process ends.
static B *pool;
static size_t left;
static void *take(size_t n) {
    n = (n + 15) & ~(size_t)15;
    if (n > left) {
        size_t chunk = n > 1 << 22 ? n : 1 << 22;
        B *fresh = VirtualAlloc(0, chunk, 0x3000, 4);
        if (!fresh)
            return 0;
        if (n == chunk)
            return fresh;
        pool = fresh;
        left = chunk;
    }
    void *result = pool;
    pool += n;
    left -= n;
    return result;
}
#include "cbs_xml.h"

static H log_file = UINTPTR_MAX;
static int quiet;
static void say(const char *s, int console) {
    U n = 0, sent;
    while (s[n])
        ++n;
    if (log_file != UINTPTR_MAX)
        WriteFile(log_file, s, n, &sent, 0);
    if (console && !quiet)
        WriteFile(GetStdHandle(-11), s, n, &sent, 0);
}
static void say_wide(const W *s) {
    static char text[2048];
    if (WideCharToMultiByte(65001, 0, s, -1, text, sizeof text, 0, 0))
        say(text, 0);
}
static void say_number(U v, U base, int console) {
    char text[12], *p = text + 11;
    *p = 0;
    do {
        *--p = "0123456789abcdef"[v % base];
        v /= base;
    } while (v);
    say(p, console);
}
static U problem(U error, const char *what, const char *name) {
    say(what, 0);
    if (name) {
        say(": ", 0);
        say(name, 0);
    }
    say("\r\n", 0);
    return error;
}
static U problem_at(U error, const char *what, const W *path) {
    say(what, 0);
    say(" ", 0);
    say_wide(path);
    say(": error ", 0);
    say_number(error, 10, 0);
    say("\r\n", 0);
    return error ? error : 31;
}

static U length(const W *s) {
    U n = 0;
    while (s[n])
        ++n;
    return n;
}
static W *join(const W *a, const W *b, const W *c) {
    U n = length(a), m = length(b), k = c ? length(c) : 0;
    W *out = take(2 * (size_t)(n + m + k + 1));
    if (out) {
        memcpy(out, a, 2 * n);
        memcpy(out + n, b, 2 * m);
        if (k)
            memcpy(out + n + m, c, 2 * k);
        out[n + m + k] = 0;
    }
    return out;
}
static W *wide(const char *s) {
    int n = MultiByteToWideChar(65001, 8, s, -1, 0, 0);
    W *out = n > 0 ? take(2 * (size_t)n) : 0;
    return out && MultiByteToWideChar(65001, 8, s, -1, out, n) ? out : 0;
}
static W lower(W c) { return c >= 'A' && c <= 'Z' ? c + 32 : c; }
static const W *starts(const W *s, const W *prefix) {
    for (; *prefix; ++s, ++prefix)
        if (lower(*s) != lower(*prefix))
            return 0;
    return s;
}

static W windows[260], stage[260], packages[260];
static U number_text(W *out, U v) {
    W text[10];
    U n = 0, k = 0;
    do {
        text[n++] = '0' + v % 10;
        v /= 10;
    } while (v);
    while (n)
        out[k++] = text[--n];
    out[k] = 0;
    return k;
}

// ---- Undo journal -----------------------------------------------------------
typedef struct Undo {
    enum { NEW_FILE, OLD_FILE, NEW_DIR, NEW_KEY, NEW_VALUE, OLD_VALUE } kind;
    const W *path, *other; // file and its backup, or key and value name
    void *data;
    H root;
    U type, size, view;
    struct Undo *next;
} Undo;
static Undo *journal;
static Undo *record(int kind, const W *path) {
    Undo *u = take(sizeof *u);
    if (u) {
        u->kind = kind;
        u->path = path;
        u->next = journal;
        journal = u;
    }
    return u;
}
static void roll_back(void) {
    U failed = 0;
    for (Undo *u = journal; u; u = u->next) {
        H key;
        int bad = 0;
        switch (u->kind) {
        case NEW_FILE: bad = !DeleteFileW(u->path); break;
        case OLD_FILE: bad = !MoveFileExW(u->other, u->path, 1); break;
        case NEW_DIR: RemoveDirectoryW(u->path); break;
        case NEW_KEY: bad = RegDeleteKeyExW(u->root, u->path, u->view, 0) != 0; break;
        default:
            if (RegOpenKeyExW(u->root, u->path, 0, 2 | u->view, &key)) {
                bad = 1;
                break;
            }
            bad = (u->kind == NEW_VALUE ? RegDeleteValueW(key, u->other)
                                        : RegSetValueExW(key, u->other, 0, u->type, u->data, u->size)) != 0;
            RegCloseKey(key);
        }
        if (bad) {
            ++failed;
            problem_at(GetLastError(), "Could not take back", u->path);
        }
    }
    journal = 0;
    say(failed ? "Some changes could not be taken back.\r\n" : "All changes were taken back.\r\n", 1);
}

// ---- Package contents -------------------------------------------------------
typedef struct Member {
    const W *path;
    struct Member *next;
} Member;
static Member *members, *folders;
static U stage_error;

static int plain(const W *s, int separators) {
    if (!*s || *s == '\\')
        return 0;
    for (U i = 0; s[i]; ++i) {
        if (s[i] < 32 || s[i] == '/' || s[i] == ':' || (s[i] == '\\' && !separators))
            return 0;
        int first = !i || s[i - 1] == '\\';
        if (first && (s[i] == '\\' || (s[i] == '.' && (!s[i + 1] || s[i + 1] == '\\' ||
                                                       (s[i + 1] == '.' && (!s[i + 2] || s[i + 2] == '\\'))))))
            return 0;
    }
    return 1;
}

static U folder(const W *path, U from) {
    static W part[520];
    U n = length(path);
    if (n >= 520)
        return 206;
    for (U i = from; i < n; ++i) {
        if (path[i] != '\\')
            continue;
        memcpy(part, path, 2 * i);
        part[i] = 0;
        if (GetFileAttributesW(part) != UINT32_MAX)
            continue;
        if (!CreateDirectoryW(part, 0)) {
            U error = GetLastError();
            if (error == 183)
                continue;
            return problem_at(error, "Cannot create", part);
        }
        W *name = join(part, L"", 0);
        if (!name)
            return NO_MEMORY;
        if (from == 3 && !record(NEW_DIR, name))
            return NO_MEMORY;
        if (from != 3) {
            Member *m = take(sizeof *m);
            if (!m)
                return NO_MEMORY;
            m->path = name;
            m->next = folders;
            folders = m;
        }
    }
    return 0;
}

typedef struct {
    const W *name;
    U size, error;
    W date, time, attributes, target[260];
} CabMember;
static U extract(void *user, U event, uintptr_t first, uintptr_t second) {
    (void)user, (void)second;
    if (event == 0x12) { // A further cabinet of a spanned set.
        stage_error = NOT_SUPPORTED;
        return NOT_SUPPORTED;
    }
    if (event != 0x11)
        return 0;
    CabMember *file = (CabMember *)first;
    Member *m = take(sizeof *m);
    W *path = join(stage, file->name, 0);
    if (!m || !path)
        stage_error = NO_MEMORY;
    else if (!plain(file->name, 1))
        stage_error = BAD_PACKAGE;
    else if (length(path) >= 260)
        stage_error = 206;
    else
        stage_error = folder(path, length(stage));
    if (stage_error)
        return 0;
    memcpy(file->target, path, 2 * (length(path) + 1));
    m->path = path;
    m->next = members;
    members = m;
    return 1;
}

static void clean_stage(void) {
    for (Member *m = members; m; m = m->next)
        DeleteFileW(m->path);
    for (Undo *u = journal; u; u = u->next)
        if (u->kind == OLD_FILE)
            DeleteFileW(u->other);
    for (Member *m = folders; m; m = m->next)
        RemoveDirectoryW(m->path);
    W *root = join(stage, L"", 0);
    if (root) {
        root[length(root) - 1] = 0;
        RemoveDirectoryW(root);
    }
}

static U trusted(const W *path) {
    static const U policy[4] = {0x00aac56b, 0x11d0cd44, 0xc000c28c, 0xee95c24f};
    uintptr_t file[4] = {32, (uintptr_t)path, 0, 0};
    // No user interface, whole chain with revocation, no state kept.
    uintptr_t data[11] = {88, 0, 0, 2 | (uintptr_t)1 << 32, 1, (uintptr_t)file, 0, 0, 0, 0x40, 0};
    return WinVerifyTrust(UINTPTR_MAX, policy, data);
}

static char *load(const W *path, U *error) {
    H file = CreateFileW(path, 0x80000000, 1, 0, 3, 0, 0);
    int64_t size;
    U got;
    char *text = 0;
    *error = 0;
    if (file == UINTPTR_MAX) {
        *error = GetLastError();
        return 0;
    }
    if (!GetFileSizeEx(file, &size))
        *error = GetLastError();
    else if (size > 64 << 20)
        *error = BAD_PACKAGE;
    else if (!(text = take((size_t)size + 1)))
        *error = NO_MEMORY;
    else if (!ReadFile(file, text, (U)size, &got, 0) || got != size)
        *error = 30;
    CloseHandle(file);
    if (*error)
        return 0;
    text[size] = 0;
    return text;
}

typedef struct Assembly {
    const Node *root, *id;
    const W *folder;
    int chosen;
    struct Assembly *next, *peer;
} Assembly;
enum { BUCKETS = 4096 };
static Assembly *table[BUCKETS], *chosen, **chosen_end = &chosen;

static U bucket(const char *s) {
    U h = 5381;
    for (; *s; ++s)
        h = h * 33 + (*s >= 'A' && *s <= 'Z' ? *s + 32 : *s);
    return h % BUCKETS;
}
static int ends(const W *s, const W *suffix) {
    U n = length(s), m = length(suffix);
    return n >= m && starts(s + n - m, suffix) != 0;
}

static U read_document(const W *path, Node **root, const Node **id) {
    U error;
    char *text = load(path, &error);
    if (!text)
        return problem_at(error, "Cannot read", path);
    *root = parse(text);
    *id = *root ? child(*root, "assemblyIdentity") : 0;
    if (!*id || !attr(*id, "name"))
        return problem_at(INVALID_DATA, "Not a component manifest:", path);
    return 0;
}

static U read_manifests(void) {
    for (Member *m = members; m; m = m->next) {
        const W *name = m->path + length(stage);
        U n = length(name);
        if (!ends(name, L".manifest") || !plain(name, 0))
            continue;
        Assembly *a = take(sizeof *a);
        W *dir = join(m->path, L"", 0);
        if (!a || !dir)
            return NO_MEMORY;
        U error = read_document(m->path, (Node **)&a->root, &a->id);
        if (error)
            return error;
        dir[length(stage) + n - 9] = '\\';
        dir[length(stage) + n - 8] = 0;
        a->folder = dir;
        U slot = bucket(attr(a->id, "name"));
        a->next = table[slot];
        table[slot] = a;
    }
    return 0;
}

static int match(const Node *want, const Node *have) {
    static const char *const fields[] = {"name", "version", "processorArchitecture", "language",
                                         "publicKeyToken", "versionScope"};
    for (U i = 0; i < 6; ++i) {
        const char *a = attr(want, fields[i]), *b = attr(have, fields[i]);
        if (a && a[0] == '*' && !a[1])
            continue;
        if (!same(a ? a : "", b ? b : ""))
            return 0;
    }
    return 1;
}

static U skipped_languages;
static U choose(const Node *want, int optional) {
    int found = 0;
    const char *name = attr(want, "name");
    if (!name)
        return BAD_PACKAGE;
    for (Assembly *a = table[bucket(name)]; a; a = a->next) {
        if (!match(want, a->id))
            continue;
        found = 1;
        if (!a->chosen) {
            a->chosen = 1;
            *chosen_end = a;
            chosen_end = &a->peer;
        }
    }
    if (found)
        return 0;
    if (optional) {
        ++skipped_languages;
        return 0;
    }
    return problem(SOURCE_MISSING, "The package lacks a component", name);
}

// The list grows while it is walked, so no recursion is needed.
static U follow_dependencies(void) {
    for (Assembly *a = chosen; a; a = a->peer)
        for (const Node *d = child(a->root, "dependency"); d; d = sibling(d, "dependency")) {
            const char *kind = attr(d, "resourceType");
            const Node *target = child(d, "dependentAssembly");
            const Node *id = target ? child(target, "assemblyIdentity") : 0;
            if (!id)
                return BAD_PACKAGE;
            // Texts of languages that are not in this package are optional.
            U error = choose(id, kind && same(kind, "Resources"));
            if (error)
                return error;
        }
    return 0;
}

// ---- Applicability ----------------------------------------------------------
static U system_version[4] = {10, 0, 0, 0};
static int version(const char *s, U *out) {
    for (U i = 0; i < 4; ++i) {
        out[i] = 0;
        if (*s < '0' || *s > '9')
            return 0;
        for (; *s >= '0' && *s <= '9'; ++s)
            if ((out[i] = out[i] * 10 + *s - '0') > 65535)
                return 0;
        if (*s++ != (i == 3 ? 0 : '.'))
            return 0;
    }
    return 1;
}

// WXE is one 64-bit Windows 10 workstation without separate feature
// packages. These are the parts of such a system that an update may service.
// Server, Windows PE and reduced editions are not among them. The update
// brings complete components, so nothing depends on earlier contents.
static int part_of_system(const Node *id) {
    static const char *const parts[] = {
        "Microsoft-Windows-ProfessionalEdition",
        "Microsoft-Windows-NetFx4-OC-Package",
        "Microsoft-Windows-NetFx-Shared-Misc",
        "Microsoft-Windows-NetFx-Shared-MOF-Client",
        "Microsoft-Windows-NetFx-Shared-Perfcounters-Client",
        "Microsoft-Windows-NetFx-Shared-Perfcounters-Extended",
        "Microsoft-Windows-NetFx-Shared-Typelibs",
        "Microsoft-Windows-Client-Features-Package00111",
        "Microsoft-Windows-Client-Features-WOW64-Package0017",
    };
    const char *name = attr(id, "name"), *arch = attr(id, "processorArchitecture"), *text = attr(id, "version");
    U want[4];
    if (!name || !arch || !same(arch, "amd64") || !text || !version(text, want))
        return 0;
    U known = 0;
    for (U i = 0; i < sizeof parts / sizeof *parts; ++i)
        known |= same(name, parts[i]);
    if (!known)
        return 0;
    // An update for a later system does not fit. WXE has no revision number.
    for (U i = 0; i < 3; ++i)
        if (want[i] != system_version[i])
            return want[i] < system_version[i];
    return 1;
}

// One of the listed systems has to be there, and so has a nested condition.
static int parent_fits(const Node *parent) {
    int listed = 0, found = 0;
    for (const Node *c = parent->child; c; c = c->next) {
        if (same(c->name, "assemblyIdentity")) {
            listed = 1;
            found |= part_of_system(c);
        } else if (same(c->name, "parent") && !parent_fits(c)) {
            return 0;
        }
    }
    return !listed || found;
}
static int applies(const Node *package) {
    const Node *p = child(package, "parent");
    if (!p)
        return 1;
    for (; p; p = sibling(p, "parent"))
        if (parent_fits(p))
            return 1;
    return 0;
}

typedef struct Package {
    const W *file;
    const Node *root, *id;
    struct Package *next;
} Package;
static Package *documents, *applied;

static Package *document(const Node *want) {
    for (Package *p = documents; p; p = p->next)
        if (match(want, p->id))
            return p;
    return 0;
}

static U select_package(Package *p, U depth) {
    const Node *package = child(p->root, "package");
    if (!package || depth > 8)
        return BAD_PACKAGE;
    if (!applies(package))
        return depth ? 0 : NOT_APPLICABLE;
    Package *mark = take(sizeof *mark);
    if (!mark)
        return NO_MEMORY;
    *mark = *p;
    mark->next = applied;
    applied = mark;
    for (const Node *u = child(package, "update"); u; u = sibling(u, "update"))
        for (const Node *c = u->child; c; c = c->next) {
            const Node *id = child(c, "assemblyIdentity");
            U error = 0;
            if (same(c->name, "package")) {
                Package *sub = id ? document(id) : 0;
                error = sub ? select_package(sub, depth + 1)
                            : problem(SOURCE_MISSING, "The package lacks a part", id ? attr(id, "name") : 0);
            } else if (same(c->name, "component")) {
                error = id ? choose(id, 0) : BAD_PACKAGE;
            } else if (!same(c->name, "applicable")) {
                error = problem(NOT_SUPPORTED, "Unsupported update entry", c->name);
            }
            if (error)
                return error;
        }
    return 0;
}

static U read_packages(Package **top) {
    *top = 0;
    for (Member *m = members; m; m = m->next) {
        const W *name = m->path + length(stage);
        if (!ends(name, L".mum") || !plain(name, 0))
            continue;
        Package *p = take(sizeof *p);
        if (!p)
            return NO_MEMORY;
        U error = read_document(m->path, (Node **)&p->root, &p->id);
        if (error)
            return error;
        p->file = m->path;
        if (starts(name, L"update.mum") && length(name) == 10)
            *top = p;
        p->next = documents;
        documents = p;
    }
    return *top ? 0 : problem(BAD_PACKAGE, "update.mum is missing", 0);
}

// ---- Plan -------------------------------------------------------------------
typedef struct FileJob {
    const W *source, *target, *cache;
    B hash[32];
    int hashed;
    struct FileJob *next;
} FileJob;
typedef struct ValueJob {
    const W *name;
    void *data;
    U type, size;
    struct ValueJob *next;
} ValueJob;
typedef struct KeyJob {
    const W *path;
    H root;
    U view;
    ValueJob *values, **end;
    struct KeyJob *next;
} KeyJob;
typedef struct DirJob {
    const W *path;
    struct DirJob *next;
} DirJob;
static FileJob *files, **files_end = &files;
static KeyJob *keys, **keys_end = &keys;
static DirJob *dirs;
static U file_count, value_count, untouched;

static const W *variable(const char *name, U n, int narrow) {
    static const struct {
        const char *name;
        const W *wide, *narrow; // Relative to the Windows directory or drive.
        int drive;
    } known[] = {
        {"runtime.windows", L"", L"", 0},
        {"runtime.systemRoot", L"", L"", 0},
        {"runtime.system32", L"\\System32", L"\\SysWOW64", 0},
        {"runtime.system", L"\\System", L"\\System", 0},
        {"runtime.wbem", L"\\System32\\wbem", L"\\SysWOW64\\wbem", 0},
        {"runtime.drivers", L"\\System32\\drivers", L"\\System32\\drivers", 0},
        {"runtime.inf", L"\\INF", L"\\INF", 0},
        {"runtime.fonts", L"\\Fonts", L"\\Fonts", 0},
        {"runtime.help", L"\\Help", L"\\Help", 0},
        {"runtime.systemDrive", L"", L"", 1},
        {"runtime.bootDrive", L"", L"", 1},
        {"runtime.programFiles", L"\\Program Files", L"\\Program Files (x86)", 1},
        {"runtime.programFilesX86", L"\\Program Files (x86)", L"\\Program Files (x86)", 1},
        {"runtime.commonFiles", L"\\Program Files\\Common Files", L"\\Program Files (x86)\\Common Files", 1},
        {"runtime.programData", L"\\ProgramData", L"\\ProgramData", 1},
    };
    char text[40];
    if (n >= sizeof text)
        return 0;
    memcpy(text, name, n);
    text[n] = 0;
    if (same(text, "assembly.empty"))
        return L"";
    for (U i = 0; i < sizeof known / sizeof *known; ++i)
        if (same(text, known[i].name)) {
            W drive[3] = {windows[0], ':', 0};
            return join(known[i].drive ? drive : windows, narrow ? known[i].narrow : known[i].wide, 0);
        }
    return 0;
}

// Text of a manifest with its $(variables) filled in.
static W *expand(const char *s, int narrow) {
    const char *start = s;
    W *out = join(L"", L"", 0);
    while (out) {
        const char *open = s;
        while (*open && !(open[0] == '$' && open[1] == '('))
            ++open;
        U n = (U)(open - s);
        char *part = take(n + 1);
        if (!part)
            return 0;
        memcpy(part, s, n);
        part[n] = 0;
        W *text = wide(part);
        const W *value = L"";
        if (*open) {
            const char *close = open += 2;
            while (*close && *close != ')')
                ++close;
            value = *close ? variable(open, (U)(close - open), narrow) : 0;
            if (!value) {
                problem(NOT_SUPPORTED, "Unknown variable", start);
                return 0;
            }
            s = close + 1;
        }
        out = text ? join(out, text, value) : 0;
        if (!*open)
            break;
    }
    return out;
}

static int digit(char c) {
    return c >= '0' && c <= '9' ? c - '0' : (c | 32) >= 'a' && (c | 32) <= 'f' ? (c | 32) - 'a' + 10 : -1;
}
static int base64(const char *s, B *out, U want) {
    U bits = 0, have = 0, n = 0;
    for (; *s && *s != '='; ++s) {
        if (blank(*s))
            continue;
        int v = *s >= 'A' && *s <= 'Z' ? *s - 'A' : *s >= 'a' && *s <= 'z' ? *s - 'a' + 26
              : *s >= '0' && *s <= '9' ? *s - '0' + 52 : *s == '+' ? 62 : *s == '/' ? 63 : -1;
        if (v < 0)
            return 0;
        bits = bits << 6 | v;
        if ((have += 6) >= 8) {
            if (n == want)
                return 0;
            out[n++] = (B)(bits >> (have -= 8));
        }
    }
    return n == want;
}

static int below_drive(const W *path) {
    return path && lower(path[0]) >= 'a' && lower(path[0]) <= 'z' && path[1] == ':' && path[2] == '\\' &&
           plain(path + 3, 1) && length(path) < 260;
}

// v4.0_4.0.0.0__b77a5c561934e089, the directory of one assembly in the cache.
static U cache_path(const Assembly *a, const Node *gac, const W *name, const W **out) {
    const char *arch = attr(a->id, "processorArchitecture"), *clr = attr(gac, "clrversion");
    const char *number = attr(gac, "managedversion"), *token = attr(a->id, "publicKeyToken");
    const char *language = attr(a->id, "language"), *id = attr(a->id, "name");
    const W *kind = !arch ? 0 : same(arch, "msil") ? L"GAC_MSIL\\" : same(arch, "amd64") ? L"GAC_64\\"
                  : same(arch, "x86") ? L"GAC_32\\" : 0;
    U parts[4];
    if (!clr || !same(clr, "4.0") || !kind || !number || !version(number, parts) || !token)
        return problem(NOT_SUPPORTED, "Unsupported assembly cache entry", id);
    const W *culture = !language || same(language, "neutral") ? L"" : wide(language);
    W *path = join(windows, L"\\Microsoft.NET\\assembly\\", kind), *assembly = wide(id), *v = wide(number), *t = wide(token);
    if (!path || !assembly || !v || !t || !culture)
        return NO_MEMORY;
    path = join(path, assembly, L"\\v4.0_");
    path = path ? join(path, v, L"_") : 0;
    path = path ? join(path, culture, L"_") : 0;
    path = path ? join(path, t, L"\\") : 0;
    *out = path ? join(path, name, 0) : 0;
    return !*out ? NO_MEMORY : below_drive(*out) ? 0 : problem(BAD_PACKAGE, "Bad assembly name", id);
}

static U plan_file(const Assembly *a, const Node *n, int narrow) {
    const char *name = attr(n, "name"), *source = attr(n, "sourceName"), *to = attr(n, "destinationPath");
    FileJob *f = take(sizeof *f);
    W *leaf = name ? wide(name) : 0, *from = wide(source && *source ? source : name ? name : "");
    if (!f || !leaf || !from || !plain(leaf, 0) || !plain(from, 1))
        return problem(BAD_PACKAGE, "Bad file entry", name);
    // The payload is stored under the final name of the file.
    f->source = join(a->folder, leaf, 0);
    if (f->source && GetFileAttributesW(f->source) == UINT32_MAX)
        f->source = join(a->folder, from, 0);
    if (!f->source)
        return NO_MEMORY;
    if (GetFileAttributesW(f->source) == UINT32_MAX)
        return problem_at(SOURCE_MISSING, "The package lacks", f->source);
    if (to && *to) {
        W *dir = expand(to, narrow);
        if (!dir)
            return NOT_SUPPORTED;
        U end = length(dir);
        f->target = join(dir, end && dir[end - 1] == '\\' ? L"" : L"\\", leaf);
        if (!below_drive(f->target))
            return problem(BAD_PACKAGE, "Bad destination", to);
    }
    for (const Node *c = n->child; c; c = c->next) {
        if (same(c->name, "gac")) {
            U error = cache_path(a, c, leaf, &f->cache);
            if (error)
                return error;
        } else if (same(c->name, "hash")) {
            const Node *method = child(c, "DigestMethod"), *value = child(c, "DigestValue");
            const char *kind = method ? attr(method, "Algorithm") : 0;
            if (!kind || !value || !value->text || !same(kind, "http://www.w3.org/2000/09/xmldsig#sha256") ||
                !base64(value->text, f->hash, 32))
                return problem(NOT_SUPPORTED, "Unsupported file hash", name);
            f->hashed = 1;
        } else if (same(c->name, "link")) {
            return problem(NOT_SUPPORTED, "Unsupported file link", name);
        } else if (same(c->name, "ngen") || same(c->name, "lodctr")) {
            ++untouched;
        }
    }
    if (!f->hashed)
        return problem(BAD_PACKAGE, "The manifest has no hash for", name);
    if (!f->target && !f->cache)
        return problem(NOT_SUPPORTED, "No destination for", name);
    *files_end = f;
    files_end = &f->next;
    ++file_count;
    return 0;
}

static U plan_value(KeyJob *k, const Node *n, int narrow) {
    const char *name = attr(n, "name"), *kind = attr(n, "valueType"), *text = attr(n, "value");
    ValueJob *v = take(sizeof *v);
    if (!v)
        return NO_MEMORY;
    if (!kind || attr(n, "operationHint") || attr(n, "mutable"))
        return problem(NOT_SUPPORTED, "Unsupported registry value", name);
    if (!text)
        text = "";
    v->name = name ? expand(name, narrow) : L"";
    if (!v->name)
        return NOT_SUPPORTED;
    if (same(kind, "REG_SZ") || same(kind, "REG_EXPAND_SZ")) {
        W *data = expand(text, narrow);
        if (!data)
            return NOT_SUPPORTED;
        v->type = same(kind, "REG_SZ") ? 1 : 2;
        v->data = data;
        v->size = 2 * (length(data) + 1);
    } else if (same(kind, "REG_DWORD") || same(kind, "REG_QWORD")) {
        U wide_number = same(kind, "REG_QWORD"), base = text[0] == '0' && (text[1] | 32) == 'x' ? 16 : 10;
        const char *p = text + (base == 16 ? 2 : 0);
        uint64_t value = 0, *data = take(8);
        if (!data)
            return NO_MEMORY;
        if (!*p)
            return problem(BAD_PACKAGE, "Bad number for", name);
        for (; *p; ++p) {
            int d = digit(*p);
            if (d < 0 || (U)d >= base || value > (UINT64_MAX - d) / base)
                return problem(BAD_PACKAGE, "Bad number for", name);
            value = value * base + d;
        }
        if (!wide_number && value > UINT32_MAX)
            return problem(BAD_PACKAGE, "Bad number for", name);
        *data = value;
        v->type = wide_number ? 11 : 4;
        v->size = wide_number ? 8 : 4;
        v->data = data;
    } else if (same(kind, "REG_BINARY") || same(kind, "REG_NONE")) {
        U n = 0;
        while (text[n])
            ++n;
        B *data = take(n / 2 + 1);
        if (!data)
            return NO_MEMORY;
        for (U i = 0; i < n; i += 2) {
            int high = digit(text[i]), low = n % 2 ? -1 : digit(text[i + 1]);
            if (high < 0 || low < 0)
                return problem(BAD_PACKAGE, "Bad bytes for", name);
            data[i / 2] = (B)(high << 4 | low);
        }
        v->type = same(kind, "REG_NONE") ? 0 : 3;
        v->data = data;
        v->size = n / 2;
    } else if (same(kind, "REG_MULTI_SZ")) {
        // "one","two". A registry list cannot hold an empty string, so such
        // entries end the list for readers. Keep them as the manifest says.
        W *source = expand(text, narrow), *data = source ? take(2 * (size_t)(length(source) + 2)) : 0, *out = data;
        if (!data)
            return NOT_SUPPORTED;
        while (*source) {
            if (*source++ != '"')
                return problem(BAD_PACKAGE, "Bad list for", name);
            for (;; ++source) {
                if (!*source)
                    return problem(BAD_PACKAGE, "Bad list for", name);
                if (*source == '"') {
                    if (source[1] != '"')
                        break;
                    ++source;
                }
                *out++ = *source;
            }
            *out++ = 0;
            if (*++source == ',')
                ++source;
            else if (*source)
                return problem(BAD_PACKAGE, "Bad list for", name);
        }
        *out++ = 0;
        v->type = 7;
        v->data = data;
        v->size = (U)((B *)out - (B *)data);
    } else {
        return problem(NOT_SUPPORTED, "Unsupported registry type", kind);
    }
    *k->end = v;
    k->end = &v->next;
    ++value_count;
    return 0;
}

static U plan_key(const Node *n, int narrow) {
    const char *name = attr(n, "keyName");
    KeyJob *k = take(sizeof *k);
    W *path = name ? expand(name, narrow) : 0;
    if (!k)
        return NO_MEMORY;
    if (!path)
        return BAD_PACKAGE;
    const W *rest;
    if ((rest = starts(path, L"HKEY_LOCAL_MACHINE\\"))) {
        k->path = rest;
    } else if ((rest = starts(path, L"HKEY_CLASSES_ROOT\\"))) {
        // A package belongs to the machine, never to the current user.
        k->path = join(L"SOFTWARE\\Classes\\", rest, 0);
    } else {
        return problem(NOT_SUPPORTED, "Unsupported registry root", name);
    }
    U end = k->path ? length(k->path) : 0;
    if (end && k->path[end - 1] == '\\')
        ((W *)k->path)[--end] = 0;
    if (!end)
        return BAD_PACKAGE;
    k->root = 0x80000002u;
    k->view = narrow ? 0x200 : 0x100;
    k->end = &k->values;
    for (const Node *v = child(n, "registryValue"); v; v = sibling(v, "registryValue")) {
        U error = plan_value(k, v, narrow);
        if (error)
            return error;
    }
    *keys_end = k;
    keys_end = &k->next;
    return 0;
}

static U plan_component(const Assembly *a) {
    static const char *const passive[] = {"assemblyIdentity", "dependency", "trustInfo", "deployment", "runtime",
                                          "debuggingInfo", "memberships", "localization", "migration", "rescache"};
    const char *arch = attr(a->id, "processorArchitecture");
    int narrow = arch && (same(arch, "x86") || same(arch, "wow64"));
    for (const Node *n = a->root->child; n; n = n->next) {
        U error = 0;
        if (same(n->name, "file")) {
            error = plan_file(a, n, narrow);
        } else if (same(n->name, "registryKeys")) {
            for (const Node *k = child(n, "registryKey"); k && !error; k = sibling(k, "registryKey"))
                error = plan_key(k, narrow);
        } else if (same(n->name, "directories")) {
            for (const Node *d = child(n, "directory"); d && !error; d = sibling(d, "directory")) {
                const char *to = attr(d, "destinationPath");
                DirJob *job = take(sizeof *job);
                W *path = to ? expand(to, narrow) : 0;
                if (!job || !path)
                    return NOT_SUPPORTED;
                U end = length(path);
                job->path = end && path[end - 1] == '\\' ? path : join(path, L"\\", 0);
                if (!job->path || !below_drive(join(job->path, L"x", 0)))
                    return problem(BAD_PACKAGE, "Bad directory", to);
                job->next = dirs;
                dirs = job;
            }
        } else if (same(n->name, "mof") || same(n->name, "taskScheduler") || same(n->name, "instrumentation")) {
            // These register extras with services that WXE does not run. The
            // log names each one, so nobody has to guess what is missing.
            problem(0, "Not registered", n->name);
            ++untouched;
        } else {
            U known = 0;
            for (U i = 0; i < sizeof passive / sizeof *passive; ++i)
                known |= same(n->name, passive[i]);
            if (!known)
                error = problem(NOT_SUPPORTED, "Unsupported manifest entry", n->name);
        }
        if (error)
            return error;
    }
    return 0;
}

static U check_hash(const FileJob *f, H algorithm) {
    static B data[1 << 18];
    B hash[32];
    H state, file = CreateFileW(f->source, 0x80000000, 1, 0, 3, 0x08000000, 0);
    U got = 1, error = 0;
    if (file == UINTPTR_MAX)
        return problem_at(GetLastError(), "Cannot read", f->source);
    if (BCryptCreateHash(algorithm, &state, 0, 0, 0, 0, 0) < 0) {
        CloseHandle(file);
        return NO_MEMORY;
    }
    while (!error && got) {
        if (!ReadFile(file, data, sizeof data, &got, 0))
            error = GetLastError() ? GetLastError() : 30;
        else if (got && BCryptHashData(state, data, got, 0) < 0)
            error = 31;
    }
    if (!error && BCryptFinishHash(state, hash, 32, 0) < 0)
        error = 31;
    BCryptDestroyHash(state);
    CloseHandle(file);
    for (U i = 0; !error && i < 32; ++i)
        if (hash[i] != f->hash[i])
            error = HASH_MISMATCH;
    return error ? problem_at(error, "Damaged file", f->source) : 0;
}

// ---- Changes ----------------------------------------------------------------
static U put_file(const W *source, const W *target, int copy) {
    static U backups;
    U error = folder(target, 3);
    if (error)
        return error;
    U attributes = GetFileAttributesW(target);
    if (attributes != UINT32_MAX) {
        if (attributes & 16)
            return problem_at(183, "A directory is in the way:", target);
        W number[12];
        number_text(number, backups++);
        W *saved = join(stage, L"old", number);
        if (!saved)
            return NO_MEMORY;
        if (attributes & 1)
            SetFileAttributesW(target, attributes & ~1u);
        if (!MoveFileExW(target, saved, 0))
            return problem_at(GetLastError(), "Cannot replace", target);
        Undo *u = record(OLD_FILE, target);
        if (!u) {
            MoveFileExW(saved, target, 0);
            return NO_MEMORY;
        }
        u->other = saved;
    }
    if (copy ? !CopyFileW(source, target, 1) : !MoveFileExW(source, target, 0))
        return problem_at(GetLastError(), "Cannot write", target);
    // The restored file takes the place of the new one, no need to delete it.
    if (attributes == UINT32_MAX && !record(NEW_FILE, target)) {
        DeleteFileW(target);
        return NO_MEMORY;
    }
    return 0;
}

static U create_key(const KeyJob *k, H *out) {
    static W part[1024];
    U n = length(k->path), made = 0;
    if (n >= 1024)
        return 206;
    if (!RegOpenKeyExW(k->root, k->path, 0, 0x3 | k->view, out))
        return 0;
    // Create one level at a time so that each new key can be removed again.
    for (U i = 0; i <= n; ++i) {
        if (i < n && k->path[i] != '\\')
            continue;
        memcpy(part, k->path, 2 * i);
        part[i] = 0;
        H key;
        // Existing parents may be readable only.
        if (i < n && !RegOpenKeyExW(k->root, part, 0, 1 | k->view, &key)) {
            RegCloseKey(key);
            continue;
        }
        U error = RegCreateKeyExW(k->root, part, 0, 0, 0, 0x3 | k->view, 0, &key, &made);
        if (error)
            return problem_at(error, "Cannot create key", part);
        if (made == 1) {
            Undo *u = 0;
            W *name = join(part, L"", 0);
            if (name)
                u = record(NEW_KEY, name);
            if (!u) {
                RegCloseKey(key);
                RegDeleteKeyExW(k->root, part, k->view, 0);
                return NO_MEMORY;
            }
            u->root = k->root;
            u->view = k->view;
        }
        if (i == n)
            *out = key;
        else
            RegCloseKey(key);
    }
    return 0;
}

static U put_key(const KeyJob *k) {
    H key;
    U error = create_key(k, &key);
    if (error)
        return error;
    for (const ValueJob *v = k->values; v && !error; v = v->next) {
        U type = 0, size = 0;
        U status = RegQueryValueExW(key, v->name, 0, &type, 0, &size);
        void *old = 0;
        if (!status && (!(old = take(size + 1)) || RegQueryValueExW(key, v->name, 0, &type, old, &size)))
            error = NO_MEMORY;
        else if (status && status != 2)
            error = status;
        Undo *u = error ? 0 : record(status ? NEW_VALUE : OLD_VALUE, k->path);
        if (!u) {
            error = error ? error : NO_MEMORY;
            break;
        }
        u->root = k->root;
        u->view = k->view;
        u->other = v->name;
        u->type = type;
        u->size = size;
        u->data = old;
        error = RegSetValueExW(key, v->name, 0, v->type, v->data, v->size);
        if (error && status)
            journal = u->next; // Nothing was written.
    }
    RegCloseKey(key);
    return error ? problem_at(error, "Cannot write key", k->path) : 0;
}

// Package_for_KB1234567~31bf3856ad364e35~amd64~~10.0.1.0
static W *package_name(const Node *id) {
    const char *language = attr(id, "language"), *fields[5];
    W *name = join(L"", L"", 0);
    fields[0] = attr(id, "name");
    fields[1] = attr(id, "publicKeyToken");
    fields[2] = attr(id, "processorArchitecture");
    fields[3] = language && !same(language, "neutral") ? language : "";
    fields[4] = attr(id, "version");
    for (U i = 0; i < 5 && name; ++i) {
        W *part = wide(fields[i] ? fields[i] : "");
        name = part ? join(name, i ? L"~" : L"", part) : 0;
    }
    return name && plain(name, 0) && length(name) < 200 ? name : 0;
}
#define SERVICING L"SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Component Based Servicing\\Packages\\"
static int installed(const Node *id) {
    W *name = package_name(id), *path = name ? join(SERVICING, name, 0) : 0;
    H key;
    U state = 0, type = 0, size = 4;
    if (!path || RegOpenKeyExW(0x80000002u, path, 0, 0x101, &key))
        return 0;
    U error = RegQueryValueExW(key, L"CurrentState", 0, &type, &state, &size);
    RegCloseKey(key);
    return !error && type == 4 && state == 0x70;
}

static U remember(const Package *p) {
    static U state = 0x70, client_size = sizeof L"DISM Package Manager Provider";
    W *name = package_name(p->id);
    if (!name)
        return BAD_PACKAGE;
    W *file = join(packages, name, L".mum");
    KeyJob key = {join(SERVICING, name, 0), 0x80000002u, 0x100, 0, 0, 0};
    ValueJob client = {L"InstallClient", (void *)L"DISM Package Manager Provider", 1, client_size, 0};
    ValueJob current = {L"CurrentState", &state, 4, 4, &client};
    key.values = &current;
    if (!file || !key.path)
        return NO_MEMORY;
    U error = put_file(p->file, file, 1);
    return error ? error : put_key(&key);
}

static U change(void) {
    U error = 0;
    for (DirJob *d = dirs; d && !error; d = d->next)
        error = folder(d->path, 3);
    for (FileJob *f = files; f && !error; f = f->next) {
        if (f->cache)
            error = put_file(f->source, f->cache, f->target != 0);
        if (!error && f->target)
            error = put_file(f->source, f->target, 0);
    }
    for (KeyJob *k = keys; k && !error; k = k->next)
        error = put_key(k);
    // The state is written last. Until then the package is not installed.
    for (Package *p = applied; p && !error; p = p->next)
        error = remember(p);
    return error;
}

static U add_package(const W *path) {
    if (GetFileAttributesW(path) == UINT32_MAX)
        return problem_at(GetLastError() ? GetLastError() : 2, "Cannot open", path);
    if (!ends(path, L".cab"))
        return problem_at(NOT_SUPPORTED, "Only .cab packages can be added:", path);
    U error = trusted(path);
    if (error) {
        say("The signature of the package is not valid: 0x", 0);
        say_number(error, 16, 0);
        say("\r\n", 0);
        return error;
    }
    if (!SetupIterateCabinetW(path, 0, extract, 0) || stage_error)
        return problem_at(stage_error ? stage_error : GetLastError(), "Cannot unpack", path);
    say("Unpacked and signature checked.\r\n", 0);
    Package *top;
    if ((error = read_packages(&top)))
        return error;
    if (installed(top->id)) {
        say("The package is already installed.\r\n", 1);
        return 0;
    }
    if ((error = read_manifests()) || (error = select_package(top, 0)))
        return error;
    if (!chosen)
        return NOT_APPLICABLE;
    if ((error = follow_dependencies()))
        return error;
    for (Assembly *a = chosen; a; a = a->peer)
        if ((error = plan_component(a)))
            return problem(error, "Component", attr(a->id, "name"));
    H algorithm;
    if (BCryptOpenAlgorithmProvider(&algorithm, L"SHA256", 0, 0) < 0)
        return 31;
    for (FileJob *f = files; f; f = f->next)
        if ((error = check_hash(f, algorithm)))
            return error;
    say_number(file_count, 10, 0);
    say(" files and ", 0);
    say_number(value_count, 10, 0);
    say(" registry values are ready. Left out: ", 0);
    say_number(untouched, 10, 0);
    say(" optional registrations, ", 0);
    say_number(skipped_languages, 10, 0);
    say(" texts of other languages.\r\n", 0);
    if ((error = change()))
        roll_back();
    return error;
}

// One argument. Quotes group text anywhere in it, as in /packagepath:"a b".
static const W *argument(const W *s, W *out, U size) {
    U n = 0, quoted = 0;
    while (*s == ' ' || *s == '\t')
        ++s;
    if (!*s)
        return 0;
    for (; *s && (quoted || (*s != ' ' && *s != '\t')); ++s) {
        if (*s == '"')
            quoted ^= 1;
        else if (n + 1 < size)
            out[n++] = *s;
        else
            return 0;
    }
    out[n] = 0;
    return s;
}
static int option(const W *arg, const W *name) {
    const W *rest = *arg == '/' || *arg == '-' ? starts(arg + 1, name) : 0;
    return rest && !*rest;
}

static U run(void) {
    static W arg[600], path[600];
    const W *line = argument(GetCommandLineW(), arg, 600), *value;
    U online = 0, add = 0, unknown = 0;
    while (line && (line = argument(line, arg, 600))) {
        if (option(arg, L"online"))
            online = 1;
        else if (option(arg, L"add-package"))
            add = 1;
        else if (option(arg, L"quiet"))
            quiet = 1;
        else if (option(arg, L"norestart") || option(arg, L"english"))
            continue;
        else if ((*arg == '/' || *arg == '-') && (value = starts(arg + 1, L"packagepath:")) && *value && !*path)
            memcpy(path, value, 2 * (length(value) + 1));
        else
            unknown = 1;
    }
    U n = GetWindowsDirectoryW(windows, 200);
    if (!n || n >= 200)
        return 31;
    W *logs = join(windows, L"\\Logs\\DISM\\", 0), *name = logs ? join(logs, L"dism.log", 0) : 0;
    if (!name)
        return NO_MEMORY;
    U error = folder(logs, 3);
    if (error)
        return error;
    journal = 0; // The log directory stays.
    log_file = CreateFileW(name, 4, 3, 0, 4, 0, 0);
    if (log_file != UINTPTR_MAX)
        SetFilePointer(log_file, 0, 0, 2);
    say("\r\nWindows package installation of WXE\r\n", 1);
    say_wide(GetCommandLineW());
    say("\r\n", 0);
    if (unknown || !online || !add || !*path) {
        say("Supported: /online /add-package /packagepath:FILE.cab [/quiet] [/norestart]\r\n", 1);
        return !online || !add || unknown ? NOT_SUPPORTED : INVALID_PARAMETER;
    }
    struct {
        U size, major, minor, build, platform;
        W service[128];
    } system = {sizeof system, 0, 0, 0, 0, {0}};
    if (RtlGetVersion(&system))
        return 31;
    system_version[0] = system.major;
    system_version[1] = system.minor;
    system_version[2] = system.build;
    W id[12];
    number_text(id, GetCurrentProcessId());
    W *temporary = join(windows, L"\\CbsTemp\\", id), *store = join(windows, L"\\servicing\\Packages\\", 0);
    if (!temporary || !store || !(temporary = join(temporary, L"\\", 0)))
        return NO_MEMORY;
    memcpy(stage, temporary, 2 * (length(temporary) + 1));
    memcpy(packages, store, 2 * (length(store) + 1));
    if ((error = folder(stage, 3)))
        return error;
    journal = 0; // The working directory is removed below in any case.
    error = add_package(path);
    clean_stage();
    return error;
}

void mainCRTStartup(void) {
    U error = run();
    if (error) {
        say("Error: 0x", 1);
        say_number(error, 16, 1);
        say("\r\n", 1);
    } else {
        say("The operation completed successfully.\r\n", 1);
    }
    ExitProcess(error);
}
