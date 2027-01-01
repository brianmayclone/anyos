// SPDX-License-Identifier: MIT
// File search uses the guest's own filesystem and search path.
typedef struct { U attributes, times[6], high, low, reserved[2]; W name[260], shorter[14]; } Found;
API H CALL FindFirstFileW(const W *, Found *) NAME(FindFirstFileW);
API int CALL FindNextFileW(H, Found *) NAME(FindNextFileW);
API int CALL FindClose(H) NAME(FindClose);
API U CALL GetFullPathNameW(const W *, U, W *, W **) NAME(GetFullPathNameW);
API U CALL GetFileAttributesW(const W *) NAME(GetFileAttributesW);
API U CALL GetEnvironmentVariableW(const W *, W *, U) NAME(GetEnvironmentVariableW);
API int CALL CloseHandle(H) NAME(CloseHandle);
API H CALL CreateFileW(const W *, U, U, void *, U, U, H) NAME(CreateFileW);
API int CALL ReadFile(H, void *, U, U *, void *) NAME(ReadFile);
API U CALL GetLastError(void) NAME(GetLastError);
#define INVALID ((H)-1)
enum { PATH_CAP = 1024 };
static U length(const W *s) { U n = 0; while (s[n]) ++n; return n; }
static int slash(W c) { return c == '\\' || c == '/'; }
static int join(W *dest, const W *dir, const W *name) {
    U n = length(dir);
    if (n + 2 + length(name) > PATH_CAP) return 0;
    for (U i = 0; i < n; ++i) dest[i] = dir[i];
    if (n && !slash(dir[n-1])) dest[n++] = '\\';
    while (*name) dest[n++] = *name++;
    dest[n] = 0;
    return 1;
}
// Different PATH directories or PATHEXT patterns can yield the same file.
// Check the full path even on a hash collision. Fail on exhausted storage.
static int remember_path(const W *path, U len) {
    enum { SLOTS = 4096, UNITS = 131072 };
    static U offsets[SLOTS], used;
    static W names[UNITS];
    U hash = 0;
    for (U i = 0; i < len; ++i) hash = hash * 31 + lower(path[i]);
    for (U i = 0; i < SLOTS; ++i) {
        U slot = (hash + i) % SLOTS;
        if (offsets[slot]) {
            if (eq(names + offsets[slot] - 1, path)) return 0;
            continue;
        }
        if (len >= UNITS - used) return -1;
        offsets[slot] = used + 1;
        for (U j = 0; j <= len; ++j) names[used++] = path[j];
        return 1;
    }
    return -1;
}
static U where(U argc, const W **argv) {
    static W path[32768], suffixes[2048], name[PATH_CAP], full[PATH_CAP];
    const W *usage = L"where [/q] pattern\r\n";
    if (argc == 1 && eq(argv[0], L"/?")) return !out(usage);
    int quiet = argc && eq(argv[0], L"/q"), found = 0;
    if (argc != 1u + quiet || !*argv[quiet] || *argv[quiet] == '/') return error(usage);
    const W *pattern = argv[quiet];
    int rooted = 0, dot = 0;
    for (const W *p = pattern; *p; ++p) {
        if (slash(*p) || *p == ':') rooted = 1, dot = 0;
        if (*p == '.') dot = 1;
    }
    if (!rooted && GetEnvironmentVariableW(L"PATH",path,32768) >= 32768) return 2;
    U size = GetEnvironmentVariableW(L"PATHEXT",suffixes,2048);
    if (size >= 2048) return 2;
    const W *dirs = path;
    for (int first = 1; first || *dirs; first = 0) {
        W dir[PATH_CAP];
        U n = 0;
        if (!first) {
            while (*dirs && *dirs != ';') {
                if (n >= PATH_CAP-1) return 2;
                if (*dirs != '"') dir[n++] = *dirs;
                ++dirs;
            }
            if (*dirs) ++dirs;
            if (!n) continue;
        }
        dir[n] = 0;
        if (!join(name,dir,pattern)) return 2;
        U base = length(name);
        const W *ext = dot ? L"" : size ? suffixes : L".COM;.EXE;.BAT;.CMD";
        for (;;) {
            Found data;
            H list = FindFirstFileW(name,&data);
            if (list != INVALID) {
                do {
                    if (data.attributes & 16) continue;
                    U end = base;
                    while (end && !slash(name[end-1]) && name[end-1] != ':') --end;
                    if (end + length(data.name) >= PATH_CAP) { FindClose(list); return 2; }
                    W file[PATH_CAP];
                    for (U i = 0; i < end; ++i) file[i] = name[i];
                    for (U i = 0; (file[end+i] = data.name[i]); ++i) {}
                    U len = GetFullPathNameW(file,PATH_CAP,full,0);
                    if (!len || len >= PATH_CAP) { FindClose(list); return 2; }
                    if (quiet) { FindClose(list); return 0; }
                    int fresh = remember_path(full, len);
                    if (fresh < 0) { FindClose(list); return 2; }
                    if (!fresh) continue;
                    if (!out(full) || !out(L"\r\n")) { FindClose(list); return 2; }
                    found = 1;
                } while (FindNextFileW(list,&data));
                U last = GetLastError();
                FindClose(list);
                if (last != 18) return 2;
            }
            while (*ext == ';') ++ext;
            if (!*ext) break;
            n = base;
            while (*ext && *ext != ';') {
                if (n == PATH_CAP-1) return 2;
                name[n++] = *ext++;
            }
            name[n] = 0;
        }
    }
    return !found;
}

// Match a literal UTF-8 byte sequence, with optional ASCII case folding.
static int literal(const char *line, U n, const char *pattern, U len, int fold, int begin, int end) {
    if (len > n) return 0;
    for (U i = end ? n - len : 0; i <= n - len && (!begin || !i); ++i) {
        U j = 0;
        while (j < len && (fold ? lower((uint8_t)line[i+j]) == lower((uint8_t)pattern[j]) :
                                  line[i+j] == pattern[j])) ++j;
        if (j == len) return 1;
    }
    return 0;
}
static U findstr(U argc, const W **argv) {
    static char pattern[4096], line[65536], chunk[4096];
    const W *usage = L"findstr [/L /I /B /E /X /V /N] [/C:]literal [file]\r\n";
    if (argc == 1 && eq(argv[0], L"/?")) return !out(usage);
    int fold = 0, begin = 0, end = 0, invert = 0, numbers = 0, plain = 0;
    const W *needle = 0;
    U i = 0;
    for (; i < argc; ++i) {
        const W *s = argv[i];
        if (*s != '/') break;
        if (eq(s,L"/i")) fold = 1;
        else if (eq(s,L"/b")) begin = 1;
        else if (eq(s,L"/e")) end = 1;
        else if (eq(s,L"/x")) end = begin = 1;
        else if (eq(s,L"/n")) numbers = 1;
        else if (eq(s,L"/v")) invert = 1;
        else if (eq(s,L"/l")) plain = 1;
        else if (lower(s[1]) == 'c' && s[2] == ':') { plain = 1; needle = s + 3; ++i; break; }
        else goto bad;
    }
    if (!needle && i < argc) needle = argv[i++];
    if (!needle || !*needle || i+1 < argc) goto bad;
    for (const W *p = needle; *p; ++p) {
        if (!plain && (*p == '.' || *p == '*' || *p == '[' || *p == '^' || *p == '$' || *p == '\\')) goto bad;
        if (*p == ' ' && needle == argv[i-1]) goto bad;
    }
    int len = WideCharToMultiByte(65001,0,needle,-1,pattern,sizeof pattern,0,0);
    if (len <= 1) goto bad;
    H h = i == argc ? GetStdHandle(-10) : CreateFileW(argv[i],0x80000000u,7,0,3,0,0);
    if (h == INVALID) return 2;
    U rc = 1, n = 0, row = 1, got;
    do {
        if (!ReadFile(h,chunk,sizeof chunk,&got,0)) {
            if (i != argc || GetLastError() != 109) { rc = 2; break; }
            got = 0;
        }
        for (U j = 0; j < got || (!got && n); ++j) {
            if (got && chunk[j] != '\n') {
                if (n == sizeof line) { rc = 2; goto done; }
                line[n++] = chunk[j];
                continue;
            }
            if (n && line[n-1] == '\r') --n;
            if (literal(line,n,pattern,len-1,fold,begin,end) != invert) {
                if (numbers) decimal(row), out(L":");
                if (!bytes(GetStdHandle(-11),line,n) || !out(L"\r\n")) { rc = 2; goto done; }
                rc = 0;
            }
            n = 0;
            ++row;
        }
    } while (got);
done:
    if (i != argc) CloseHandle(h);
    return rc;
bad:
    error(usage);
    return 2;
}
