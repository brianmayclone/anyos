// SPDX-License-Identifier: MIT
// Runs the production MSIX installer on the build machine. Drive C: is the
// folder SANDBOX. The signature is replaced by the values it would vouch for,
// see test_msix_install.py. windows_authenticode.py checks real signatures.
#define _GNU_SOURCE
#include <dirent.h>
#include <errno.h>
#include <fcntl.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>
#include <stdint.h>
typedef uint16_t u16;
typedef uint32_t u32;
typedef uint8_t u8;

static u32 last;
static const char *sandbox;
static long writes_left = -1, values_left = -1;
u32 GetLastError(void) { return last; }
void SetLastError(u32 v) { last = v; }
uintptr_t GetProcessHeap(void) { return 1; }
void *HeapAlloc(uintptr_t h, u32 f, size_t n) { (void)h, (void)f; return malloc(n); }
int HeapFree(uintptr_t h, u32 f, void *p) { (void)h, (void)f; free(p); return 1; }
u16 wxe_uppercase(u16 c) { return c >= 'a' && c <= 'z' ? c - 32 : c; }

static u32 narrow(const u16 *in, char *out) {
    u32 n = 0;
    for (; *in; ++in) {
        if (*in < 128) out[n++] = (char)*in;
        else if (*in < 0x800) out[n++] = (char)(0xc0 | *in >> 6), out[n++] = (char)(0x80 | (*in & 63));
        else out[n++] = (char)(0xe0 | *in >> 12), out[n++] = (char)(0x80 | (*in >> 6 & 63)), out[n++] = (char)(0x80 | (*in & 63));
    }
    out[n] = 0;
    return n;
}
// Nothing here removes "..", so an unsafe name would really leave the folder.
static const char *host(const u16 *path) {
    static char out[8192];
    char text[4096];
    narrow(path, text);
    const char *rest = text[1] == ':' ? text + 2 : text;
    snprintf(out, sizeof out, "%s%s", text[1] == ':' ? sandbox : "", rest);
    for (char *p = out; *p; ++p) if (*p == '\\') *p = '/';
    return out;
}
static int result(int code) {
    if (code >= 0) return 1;
    last = errno == ENOENT ? 2 : errno == EEXIST ? 183 : errno == ENOTEMPTY ? 145 : 5;
    return 0;
}
uintptr_t CreateFileW(const u16 *path, u32 access, u32 share, void *s, u32 mode, u32 flags, uintptr_t t) {
    (void)share, (void)s, (void)flags, (void)t;
    int fd = open(host(path), access & 0x40000000u ? O_WRONLY | (mode == 1 ? O_CREAT | O_EXCL : 0) : O_RDONLY, 0600);
    return result(fd) ? (uintptr_t)fd : UINTPTR_MAX;
}
int GetFileSizeEx(uintptr_t f, int64_t *size) { struct stat st; return result(fstat((int)f, &st)) && (*size = st.st_size, 1); }
int SetFilePointerEx(uintptr_t f, int64_t to, int64_t *at, u32 from) {
    off_t r = lseek((int)f, to, (int)from);
    if (at) *at = r;
    return r >= 0;
}
int ReadFile(uintptr_t f, void *p, u32 n, u32 *got, void *o) { (void)o; ssize_t r = read((int)f, p, n); *got = r > 0 ? (u32)r : 0; return r >= 0; }
int WriteFile(uintptr_t f, const void *p, u32 n, u32 *got, void *o) {
    (void)o;
    if (!writes_left) { last = 112; *got = 0; return 0; } // ERROR_DISK_FULL
    if (writes_left > 0) --writes_left;
    ssize_t r = write((int)f, p, n);
    *got = r > 0 ? (u32)r : 0;
    return r >= 0;
}
int CloseHandle(uintptr_t f) { return !close((int)f); }
int CreateDirectoryW(const u16 *p, void *s) { (void)s; return result(mkdir(host(p), 0700)); }
int RemoveDirectoryW(const u16 *p) {
    const char *h = host(p);
    struct stat st;
    return result(!lstat(h, &st) && S_ISLNK(st.st_mode) ? unlink(h) : rmdir(h));
}
int DeleteFileW(const u16 *p) { return result(unlink(host(p))); }
u32 GetModuleFileNameW(uintptr_t m, u16 *p, u32 n) { (void)m, (void)p, (void)n; return 0; }

typedef struct { u32 attributes; u8 times[24]; u32 size[2], reserved[2]; u16 name[260], alternate[14]; } Found;
typedef struct { DIR *dir; char path[4096]; } Search;
static int widen(const char *in, int n, u16 *out);
int FindNextFileW(uintptr_t h, void *out) {
    Search *s = (Search *)h;
    Found *f = out;
    struct dirent *e = readdir(s->dir);
    if (!e) { last = 18; return 0; }
    char path[8192];
    snprintf(path, sizeof path, "%s/%s", s->path, e->d_name);
    struct stat own, target;
    memset(f, 0, sizeof *f);
    lstat(path, &own);
    if (S_ISLNK(own.st_mode)) f->attributes |= 0x400;
    if (!stat(path, &target) && S_ISDIR(target.st_mode)) f->attributes |= 0x10;
    f->name[widen(e->d_name, (int)strlen(e->d_name), f->name)] = 0;
    return 1;
}
int FindClose(uintptr_t h) { closedir(((Search *)h)->dir); free((void *)h); return 1; }
uintptr_t FindFirstFileW(const u16 *path, void *out) {
    Search *s = calloc(1, sizeof *s);
    snprintf(s->path, sizeof s->path, "%s", host(path));
    *strrchr(s->path, '/') = 0; // the "*"
    if (!(s->dir = opendir(s->path))) { result(-1); free(s); return UINTPTR_MAX; }
    if (!FindNextFileW((uintptr_t)s, out)) { FindClose((uintptr_t)s); return UINTPTR_MAX; }
    return (uintptr_t)s;
}
static int widen(const char *in, int n, u16 *out) {
    int used = 0;
    for (int i = 0; i < n;) {
        u8 c = (u8)in[i];
        int more = c < 128 ? 0 : (c & 0xe0) == 0xc0 ? 1 : (c & 0xf0) == 0xe0 ? 2 : -1;
        if (more < 0 || i + more >= n) return 0;
        u32 v = more == 0 ? c : c & (more == 1 ? 31u : 15u);
        for (int k = 1; k <= more; ++k) {
            if (((u8)in[i + k] & 0xc0) != 0x80) return 0;
            v = v << 6 | ((u8)in[i + k] & 63);
        }
        if (more && v < (more == 1 ? 0x80u : 0x800u)) return 0; // overlong
        out[used++] = (u16)v;
        i += more + 1;
    }
    return used;
}
int MultiByteToWideChar(u32 cp, u32 f, const char *in, int n, u16 *out, int units) { (void)cp, (void)f, (void)units; return widen(in, n, out); }

// ---- The registry: one key with up to two values per package
static struct { u16 name[128], id[128], folder[1024]; int used, has_id, has_folder; } keys[8];
static const u16 *leaf(const u16 *path) { const u16 *l = path; for (; *path; ++path) if (*path == '\\') l = path + 1; return l; }
static u32 length(const u16 *s) { u32 n = 0; while (s[n]) ++n; return n; }
static int find_key(const u16 *path) {
    const u16 *l = leaf(path);
    for (int i = 0; i < 8; ++i)
        if (keys[i].used && length(l) == length(keys[i].name) && !memcmp(l, keys[i].name, length(l) * 2)) return i;
    return -1;
}
long RegOpenKeyExW(uintptr_t r, const u16 *p, u32 o, u32 a, uintptr_t *out) { (void)r, (void)o, (void)a; int i = find_key(p); *out = (uintptr_t)i; return i < 0 ? 2 : 0; }
long RegCloseKey(uintptr_t k) { (void)k; return 0; }
long RegCreateKeyExW(uintptr_t r, const u16 *p, u32 o, u16 *c, u32 f, u32 a, void *s, uintptr_t *out, u32 *d) {
    (void)r, (void)o, (void)c, (void)f, (void)a, (void)s, (void)d;
    int i = find_key(p);
    for (int k = 0; i < 0 && k < 8; ++k)
        if (!keys[k].used) { i = k; memset(&keys[k], 0, sizeof *keys); keys[k].used = 1; memcpy(keys[k].name, leaf(p), (length(leaf(p)) + 1) * 2); }
    *out = (uintptr_t)i;
    return 0;
}
long RegSetValueExW(uintptr_t k, const u16 *name, u32 o, u32 t, const void *data, u32 bytes) {
    (void)o, (void)t;
    if (!values_left) return 5;
    if (values_left > 0) --values_left;
    int id = length(name) == 9;
    memcpy(id ? keys[k].id : keys[k].folder, data, bytes);
    *(id ? &keys[k].has_id : &keys[k].has_folder) = 1;
    return 0;
}
long RegQueryValueExW(uintptr_t k, const u16 *name, u32 *o, u32 *type, void *out, u32 *bytes) {
    (void)o;
    int id = length(name) == 9;
    if (!(id ? keys[k].has_id : keys[k].has_folder)) return 2;
    const u16 *text = id ? keys[k].id : keys[k].folder;
    u32 n = (length(text) + 1) * 2;
    if (n > *bytes) return 234;
    memcpy(out, text, *bytes = n);
    *type = 1;
    return 0;
}
long RegDeleteTreeW(uintptr_t r, const u16 *p) { (void)r; int i = find_key(p); if (i < 0) return 2; keys[i].used = 0; return 0; }
int wxe_user_subkeys(const u16 *p, int (*each)(void *, const u16 *, unsigned), void *context) {
    (void)p;
    for (int i = 0; i < 8; ++i)
        if (keys[i].used) { int e = each(context, keys[i].name, length(keys[i].name)); if (e) return e; }
    return 0;
}

// ---- Signature stand-in: status, the digests, publisher in UTF-16
typedef struct { const u8 *p; u32 n; } SignatureBytes;
typedef struct { u8 contents[32], directory[32], types[32], blocks[32], integrity[32]; int has_integrity; } Digests;
u32 wxe_trust_package(SignatureBytes s, Digests *out, u16 *publisher, u32 units) {
    u32 status;
    if (s.n < 4 + sizeof *out || s.n - 4 - sizeof *out >= units * 2) return 0x8009200d;
    memcpy(&status, s.p, 4);
    memcpy(out, s.p + 4, sizeof *out);
    memset(publisher, 0, units * 2);
    memcpy(publisher, s.p + 4 + sizeof *out, s.n - 4 - sizeof *out);
    return status;
}

// ---- The start menu: how many packages have entries
static int menu;
u32 package_menu_add(const void *package, const u8 *manifest, u32 bytes) { (void)package, (void)manifest, (void)bytes; return ++menu, 0; }
void package_menu_remove(const void *package) { (void)package; --menu; }

u32 msix_add(const u16 *path, void (*progress)(void *, u32), void *context, u16 full[128]);
u32 msix_remove(const u16 *full);
#ifdef WXE_STAGE_HOST
u32 probe_stage(u16 *source);
#endif
// msix_host SANDBOX COMMAND...: "add FILE", "remove NAME", "disk N" lets N
// writes succeed, "registry N" the same for values. Prints status, keys and menu entries.
int main(int argc, char **argv) {
    sandbox = argv[1];
    for (int i = 2; i + 1 < argc; i += 2) {
        u16 text[1024], full[128];
        if (strlen(argv[i + 1]) >= 1024) return 2;
        text[widen(argv[i + 1], (int)strlen(argv[i + 1]), text)] = 0;
        if (!strcmp(argv[i], "disk")) writes_left = atol(argv[i + 1]);
        else if (!strcmp(argv[i], "registry")) values_left = atol(argv[i + 1]);
        else {
#ifdef WXE_STAGE_HOST
            if (strcmp(argv[i], "stage")) return 2;
            u32 status = probe_stage(text);
#else
            u32 status = !strcmp(argv[i], "add") ? msix_add(text, NULL, NULL, full) : msix_remove(text);
#endif
            int used = 0;
            for (int k = 0; k < 8; ++k) used += keys[k].used;
            printf("%08x %d %d\n", status, used, menu);
        }
    }
    return 0;
}
