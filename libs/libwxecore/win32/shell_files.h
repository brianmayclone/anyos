// SPDX-License-Identifier: MIT
// SHELL32 file operations: copy, move, rename and delete of files and trees.
int __stdcall MessageBoxW(uintptr_t, const u16 *, const u16 *, u32);
int __stdcall DeleteFileW(const u16 *);
int __stdcall RemoveDirectoryW(const u16 *);
int __stdcall MoveFileExW(const u16 *, const u16 *, u32);
int __stdcall CreateDirectoryW(const u16 *, const u32 *);

enum { FO_MOVE = 1, FO_COPY, FO_DELETE, FO_RENAME };
enum { FOF_MULTIDEST = 1, FOF_COLLISION = 8, FOF_NOCONFIRM = 0x10, FOF_FILESONLY = 0x80, FOF_NORECURSE = 0x1000 };
enum { FILE_READONLY = 1, FILE_DIRECTORY = 0x10, FILE_REPARSE = 0x400 };
enum { SHELL_PATH = 2048, SHELL_DEPTH = 96, SHELL_CANCELLED = 1223 };

#ifdef _M_IX86
#pragma pack(push, 1)
#endif
typedef struct {
    uintptr_t owner;
    u32 action;
    const void *from, *to;
    u16 flags;
    int aborted;
    uintptr_t mappings;
    const void *title;
} ShellOperation;
#ifdef _M_IX86
#pragma pack(pop)
_Static_assert(sizeof(ShellOperation) == 30, "SHFILEOPSTRUCT is packed on i386");
#else
_Static_assert(sizeof(ShellOperation) == 56, "SHFILEOPSTRUCT");
#endif

typedef struct {
    ShellOperation *op;
    int confirmed;
    u16 from[SHELL_PATH], to[SHELL_PATH];
} ShellJob;

static u32 shell_length(const u16 *s) {
    u32 n = 0;
    while (s[n]) ++n;
    return n;
}
static u32 shell_failure(void) {
    u32 e = GetLastError();
    return e ? e : 5;
}
// Append a component and return the previous length, or 0 if it does not fit.
static u32 shell_join(u16 *path, const u16 *name) {
    u32 n = shell_length(path), k = shell_length(name), at = n;
    if (!n || n + k + 2 > SHELL_PATH) return 0;
    if (path[n - 1] != '\\' && path[n - 1] != '/') path[at++] = '\\';
    for (u32 i = 0; i <= k; ++i) path[at + i] = name[i];
    return n;
}
static int shell_ask(ShellJob *job, const u16 *question, const u16 *path) {
    if (job->confirmed || (job->op->flags & FOF_NOCONFIRM)) return 1;
    u16 text[400];
    u32 n = 0;
    while (*question && n < 100) text[n++] = *question++;
    while (*path && n < 399) text[n++] = *path++;
    text[n] = 0;
    if (MessageBoxW(job->op->owner, text, u"Windows", 0x24) != 6) { // MB_YESNO | MB_ICONQUESTION, IDYES
        job->op->aborted = 1;
        return 0;
    }
    return job->confirmed = 1;
}
static int shell_dots(const u16 *s) { return s[0] == '.' && (!s[1] || (s[1] == '.' && !s[2])); }

static u32 shell_remove(ShellJob *job, u32 depth) {
    u32 attrs = GetFileAttributesW(job->from);
    if (attrs == UINT32_MAX) return shell_failure();
    if (attrs & FILE_READONLY) SetFileAttributesW(job->from, attrs & ~FILE_READONLY);
    if (!(attrs & FILE_DIRECTORY)) return DeleteFileW(job->from) ? 0 : shell_failure();
    // A link to a directory goes away itself, its target stays.
    if (!(attrs & FILE_REPARSE)) {
        if (depth >= SHELL_DEPTH) return 206;
        for (;;) {
            // Restart the search: removing entries moves its cursor.
            u32 data[148], at = shell_join(job->from, u"*");
            if (!at) return 206;
            uintptr_t h = FindFirstFileW(job->from, data);
            job->from[at] = 0;
            if (h == UINTPTR_MAX) {
                u32 e = GetLastError();
                if (e == 2 || e == 18) break;
                return e ? e : 5;
            }
            const u16 *name = (const u16 *)data + 22;
            int more = 1;
            while (more && shell_dots(name)) more = FindNextFileW(h, data);
            FindClose(h);
            if (!more) break;
            if (!shell_join(job->from, name)) return 206;
            u32 e = shell_remove(job, depth + 1);
            job->from[at] = 0;
            if (e) return e;
        }
    }
    return RemoveDirectoryW(job->from) ? 0 : shell_failure();
}

static u32 shell_copy(ShellJob *job, u32 depth) {
    u32 attrs = GetFileAttributesW(job->from);
    if (attrs == UINT32_MAX) return shell_failure();
    if (!(attrs & FILE_DIRECTORY)) {
        if (CopyFileW(job->from, job->to, 1)) return 0;
        u32 e = shell_failure();
        if (e != 80 && e != 183) return e;
        if (!shell_ask(job, u"Replace existing files? ", job->to)) return SHELL_CANCELLED;
        return CopyFileW(job->from, job->to, 0) ? 0 : shell_failure();
    }
    if (depth >= SHELL_DEPTH) return 206;
    if (!CreateDirectoryW(job->to, NULL)) {
        u32 e = shell_failure(), found = GetFileAttributesW(job->to);
        if (found == UINT32_MAX || !(found & FILE_DIRECTORY)) return e;
    }
    u32 data[148], e = 0, from = shell_join(job->from, u"*"), to = shell_length(job->to);
    if (!from) return 206;
    uintptr_t h = FindFirstFileW(job->from, data);
    job->from[from] = 0;
    if (h == UINTPTR_MAX) return 0;
    do {
        const u16 *name = (const u16 *)data + 22;
        if (shell_dots(name) || ((data[0] & FILE_DIRECTORY) && (job->op->flags & FOF_NORECURSE))) continue;
        e = shell_join(job->from, name) && shell_join(job->to, name) ? shell_copy(job, depth + 1) : 206;
        job->from[from] = 0;
        job->to[to] = 0;
    } while (!e && FindNextFileW(h, data));
    FindClose(h);
    return e;
}

static int shell_upper(u16 c) { return c == '/' ? '\\' : c >= 'a' && c <= 'z' ? c - 32 : c; }
// A tree cannot be placed inside itself.
static int shell_inside(const u16 *tree, const u16 *path) {
    while (*tree && shell_upper(*tree) == shell_upper(*path)) ++tree, ++path;
    return !*tree && (!*path || *path == '\\' || *path == '/');
}
static u32 shell_one(ShellJob *job) {
    u32 action = job->op->action, e;
    if (action == FO_DELETE)
        return shell_ask(job, u"Delete permanently? ", job->from) ? shell_remove(job, 0) : SHELL_CANCELLED;
    if (shell_inside(job->from, job->to)) return 87;
    if (action != FO_COPY) {
        if (MoveFileExW(job->from, job->to, 0)) return 0;
        e = shell_failure();
        if (action == FO_RENAME || (e != 17 && e != 80 && e != 183)) return e;
    }
    if ((e = shell_copy(job, 0)) || action == FO_COPY) return e;
    return shell_remove(job, 0); // Everything has been copied.
}

static int shell_set(u16 *out, const u16 *in, u32 n) {
    if (!n || n >= SHELL_PATH) return 0;
    for (u32 i = 0; i < n; ++i) out[i] = in[i];
    out[n] = 0;
    while (n > 3 && (out[n - 1] == '\\' || out[n - 1] == '/')) out[--n] = 0;
    return 1;
}
static u32 shell_place(ShellJob *job, const u16 *to, int into) {
    if (job->op->action == FO_DELETE) return 0;
    if (!shell_set(job->to, to, shell_length(to))) return 206;
    if (!into) return 0;
    const u16 *name = job->from;
    for (const u16 *p = job->from; *p; ++p)
        if (*p == '\\' || *p == '/') name = p + 1;
    return shell_join(job->to, name) ? 0 : 206;
}
static u32 shell_run(ShellJob *job, const u16 *from, const u16 *to) {
    u32 action = job->op->action, count = 0, e = 0;
    int multi = (job->op->flags & FOF_MULTIDEST) != 0, wild = 0;
    for (const u16 *p = from; *p; p += shell_length(p) + 1) {
        ++count;
        for (const u16 *q = p; *q; ++q) wild |= *q == '*' || *q == '?';
    }
    if (!count || (action != FO_DELETE && (!to || !*to))) return 87;
    if (action == FO_RENAME && (count > 1 || wild || multi)) return 87;
    int into = 0;
    if (action != FO_DELETE && action != FO_RENAME && !multi) {
        u32 attrs = GetFileAttributesW(to);
        into = attrs != UINT32_MAX && (attrs & FILE_DIRECTORY);
        if (!into && (count > 1 || wild)) {
            if (!CreateDirectoryW(to, NULL)) return shell_failure();
            into = 1;
        }
    }
    for (const u16 *p = from; *p && !e; p += shell_length(p) + 1) {
        u32 n = shell_length(p), dir = 0;
        int pattern = 0;
        for (u32 i = 0; i < n; ++i) {
            if (p[i] == '\\' || p[i] == '/') {
                if (pattern) return 123; // Only the last component may be a pattern.
                dir = i + 1;
            }
            pattern |= p[i] == '*' || p[i] == '?';
        }
        if (multi && action != FO_DELETE && !*to) return 87;
        if (!pattern) {
            if (!shell_set(job->from, p, n)) return 206;
            if (!(e = shell_place(job, to, into))) e = shell_one(job);
        } else {
            // Collect one match at a time. Those left in place are skipped.
            u32 data[148], skip = 0;
            for (;;) {
                uintptr_t h = FindFirstFileW(p, data);
                u32 seen = 0;
                const u16 *name = (const u16 *)data + 22;
                int found = h != UINTPTR_MAX;
                while (found) {
                    if (!shell_dots(name) && !((data[0] & FILE_DIRECTORY) && (job->op->flags & FOF_FILESONLY)) &&
                        seen++ == skip) break;
                    found = FindNextFileW(h, data);
                }
                if (h != UINTPTR_MAX) FindClose(h);
                if (!found) break;
                if (dir + shell_length(name) >= SHELL_PATH) return 206;
                for (u32 i = 0; i < dir; ++i) job->from[i] = p[i];
                for (u32 i = 0;; ++i) if (!(job->from[dir + i] = name[i])) break;
                if ((e = shell_place(job, to, into)) || (e = shell_one(job))) break;
                if (action == FO_COPY) ++skip;
            }
        }
        if (multi && action != FO_DELETE) to += shell_length(to) + 1;
    }
    return e;
}

static int shell_operation(ShellOperation *op, const u16 *from, const u16 *to) {
    op->aborted = 0;
    op->mappings = 0;
    if (op->action < FO_MOVE || op->action > FO_RENAME) return 87;
    if (op->flags & FOF_COLLISION) return 50; // No automatic new names yet.
    ShellJob *job = HeapAlloc(GetProcessHeap(), 8, sizeof *job);
    if (!job) return 8;
    job->op = op;
    u32 e = shell_run(job, from, to);
    HeapFree(GetProcessHeap(), 0, job);
    return (int)e;
}
int WIN(SHFileOperationW, 4) SHFileOperationW(ShellOperation *op) {
    return op && op->from ? shell_operation(op, op->from, op->to) : 87;
}
static u16 *shell_list(const char *in) {
    int n = 0;
    while (in[n] || in[n + 1]) ++n;
    n += 2;
    u16 *out = HeapAlloc(GetProcessHeap(), 8, (u32)(n + 1) * 2);
    if (out && !MultiByteToWideChar(0, 0, in, n, out, n)) {
        HeapFree(GetProcessHeap(), 0, out);
        out = NULL;
    }
    return out;
}
int WIN(SHFileOperationA, 4) SHFileOperationA(ShellOperation *op) {
    if (!op || !op->from) return 87;
    u16 *from = shell_list(op->from), *to = op->to ? shell_list(op->to) : NULL;
    int e = from && (to || !op->to) ? shell_operation(op, from, to) : 8;
    if (from) HeapFree(GetProcessHeap(), 0, from);
    if (to) HeapFree(GetProcessHeap(), 0, to);
    return e;
}

#ifdef _M_IX86
int __stdcall SHCreateDirectoryExW(uintptr_t, const u16 *, const void *);
int WIN(SHCreateDirectoryExA, 12) SHCreateDirectoryExA(u32 owner, const char *path, const u32 *attrs) {
    u16 wide[SHELL_PATH];
    if (!path) return 161;
    return MultiByteToWideChar(0, 0, path, -1, wide, SHELL_PATH) ? SHCreateDirectoryExW(owner, wide, attrs) : 206;
}
// Explorer views of WXE watch the file system themselves.
void WIN(SHChangeNotify, 16) SHChangeNotify(int event, u32 flags, const void *first, const void *second) {
    (void)event; (void)flags; (void)first; (void)second;
}
#endif
