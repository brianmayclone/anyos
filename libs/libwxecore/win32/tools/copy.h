// SPDX-License-Identifier: MIT
// Copy regular files only. Never follow a junction in a recursive traversal.
API int CALL CompareStringOrdinal(const W *, int, const W *, int, int) NAME(CompareStringOrdinal);
API int CALL CopyFileW(const W *, const W *, int) NAME(CopyFileW);
API int CALL CreateDirectoryW(const W *, void *) NAME(CreateDirectoryW);

typedef struct {
    const W *pattern;
    int recursive, empty, overwrite;
    U copied;
} CopyOptions;

static int ensure_dir(const W *path) {
    U attr = GetFileAttributesW(path);
    if (attr == UINT32_MAX) return CreateDirectoryW(path, 0);
    return (attr & (16 | 1024)) == 16;
}
static int copy_tree(const W *source, const W *target, CopyOptions *options, U depth) {
    if (depth >= 32) return 0;
    W from[PATH_CAP], to[PATH_CAP], mask[PATH_CAP];
    Found data;
    if (options->empty && !ensure_dir(target)) return 0;
    for (int dirs = 0; dirs <= options->recursive; ++dirs) {
        if (!join(mask,source,dirs ? L"*" : options->pattern)) return 0;
        H list = FindFirstFileW(mask,&data);
        if (list == INVALID) {
            if (GetLastError() == 2 || GetLastError() == 18) continue;
            return 0;
        }
        int ok = 1;
        do {
            if (!!(data.attributes & 16) != dirs || eq(data.name,L".") || eq(data.name,L"..")) continue;
            if ((data.attributes & 1024) || !join(from,source,data.name) || !join(to,target,data.name)) {
                ok = 0;
                break;
            }
            if (dirs) {
                if (!copy_tree(from,to,options,depth+1)) { ok = 0; break; }
            } else {
                if (!ensure_dir(target) || !CopyFileW(from,to,!options->overwrite)) { ok = 0; break; }
                ++options->copied;
                out(to); out(L"\r\n");
            }
        } while (FindNextFileW(list,&data));
        if (ok && GetLastError() != 18) ok = 0;
        FindClose(list);
        if (!ok) return 0;
    }
    return 1;
}

static int below(const W *path, const W *dir) {
    U n = length(dir);
    if (!n) return 1;
    if (length(path) < n || (path[n] && !slash(path[n]) && !slash(dir[n-1]))) return 0;
    int order = CompareStringOrdinal(path, n, dir, n, 1);
    return !order || order == 2;
}
static U copy_files(int robo, U argc, const W **argv) {
    const W *usage = robo ? L"robocopy source-dir target-dir [file-mask] [/e]\r\n" :
                           L"xcopy source target-dir [/e] [/i] [/y]\r\n";
    if (argc == 1 && eq(argv[0], L"/?")) return !out(usage);
    static W src[PATH_CAP], dst[PATH_CAP], single[PATH_CAP];
    CopyOptions opt = {0,0,0,robo,0};
    const W *paths[3];
    U n = 0;
    int assume_dir = 0;
    for (U i = 0; i < argc; ++i) {
        if (*argv[i] != '/') {
            if (!*argv[i] || n >= (robo ? 3u : 2u)) goto bad;
            paths[n++] = argv[i];
        } else if (eq(argv[i],L"/e")) opt.recursive = opt.empty = 1;
        else if (!robo && eq(argv[i],L"/i")) assume_dir = 1;
        else if (!robo && eq(argv[i],L"/y")) opt.overwrite = 1;
        else goto bad;
    }
    if (n < 2) goto bad;
    U a = GetFullPathNameW(paths[0], PATH_CAP,src,0);
    U b = GetFullPathNameW(paths[1], PATH_CAP,dst,0);
    if (!a || !b || a >= PATH_CAP || b >= PATH_CAP) goto bad;
    while (a > 3 && slash(src[a-1])) src[--a] = 0;
    while (b > 3 && slash(dst[b-1])) dst[--b] = 0;
    U attr = GetFileAttributesW(src);
    if (!robo && attr == UINT32_MAX && (GetLastError() == 2 || GetLastError() == 3)) return 1;
    if (attr == UINT32_MAX || (attr & 1024)) goto failed;
    if (!(attr & 16)) {
        if (robo || opt.recursive) goto bad;
        const W *leaf = src;
        for (const W *p = src; *p; ++p) if (slash(*p)) leaf = p + 1;
        if (!(assume_dir || slash(paths[1][length(paths[1])-1]) || GetFileAttributesW(dst) != UINT32_MAX)) goto bad;
        if (!ensure_dir(dst) || !join(single,dst,leaf) || below(src,single) || !CopyFileW(src,single,!opt.overwrite)) goto failed;
        return 0;
    }
    if (below(dst,src) || below(src,dst)) goto bad;
    opt.pattern = n == 3 ? paths[2] : L"*";
    for (const W *p = opt.pattern; *p; ++p) if (slash(*p) || *p == ':') goto bad;
    if (eq(opt.pattern,L".") || eq(opt.pattern,L"..")) goto bad;
    if (!ensure_dir(dst) || !copy_tree(src,dst,&opt,0)) goto failed;
    if (robo) return opt.copied ? 1 : 0;
    return opt.copied ? 0 : 1;
bad:
    error(usage);
    return robo ? 16 : 4;
failed:
    error(L"Copy failed.\r\n");
    return robo ? 8 : 5;
}
