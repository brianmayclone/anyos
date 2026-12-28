// SPDX-License-Identifier: MIT
// PE32+ exports of the old msvcrt.dll for files, pipes, other programs and
// threads. Descriptors are handles, see lowio.h.
#include "dispatcher.h"
#define CRT __declspec(dllexport)
typedef uint8_t u8;
typedef struct Stream { char *next; int left; } Stream; // the start of FILE in stdio.c
DISPATCH_IMPORT int *_errno(void);
DISPATCH_IMPORT void *malloc(size_t);
DISPATCH_IMPORT void *calloc(size_t, size_t);
DISPATCH_IMPORT void free(void *);
DISPATCH_IMPORT int MultiByteToWideChar(u32, u32, const char *, int, u16 *, int);
DISPATCH_IMPORT int WideCharToMultiByte(u32, u32, const u16 *, int, char *, int, const char *, int *);
DISPATCH_IMPORT u32 GetLastError(void);
DISPATCH_IMPORT u32 GetFileAttributesW(const u16 *);
DISPATCH_IMPORT u32 GetTempPathW(u32, u16 *);
DISPATCH_IMPORT u32 GetEnvironmentVariableW(const u16 *, u16 *, u32);
DISPATCH_IMPORT u32 GetCurrentProcessId(void);
DISPATCH_IMPORT uintptr_t GetStdHandle(u32);
DISPATCH_IMPORT int LockFile(uintptr_t, u32, u32, u32, u32);
DISPATCH_IMPORT int UnlockFile(uintptr_t, u32, u32, u32, u32);
DISPATCH_IMPORT uintptr_t CreateThread(const void *, size_t, u32 (*)(void *), void *, u32, u32 *);
DISPATCH_IMPORT __declspec(noreturn) void ExitThread(u32);
DISPATCH_IMPORT u32 FlsAlloc(void (*)(void *));
DISPATCH_IMPORT void *FlsGetValue(u32);
DISPATCH_IMPORT int FlsSetValue(u32, void *);
DISPATCH_IMPORT int FlsFree(u32);
typedef struct { u32 attributes; int64_t created, accessed, modified, size; u16 name[260]; } Found;
DISPATCH_IMPORT intptr_t _wfindfirst64(const u16 *, Found *);
DISPATCH_IMPORT int _wfindnext64(intptr_t, Found *);
int CreatePipe(uintptr_t *, uintptr_t *, const void *, u32);
int CreateProcessW(const u16 *, u16 *, void *, void *, int, u32, void *, const u16 *, void *, void *);
int GetExitCodeProcess(uintptr_t, u32 *);
int SetHandleInformation(uintptr_t, u32, u32);
int fgetc(Stream *);
int fputc(int, Stream *);
int fclose(Stream *);
Stream *_fdopen(int, const char *);
Stream *_wfreopen(const u16 *, const u16 *, Stream *);
int _open_osfhandle(intptr_t, int);
DISPATCH_IMPORT intptr_t _get_osfhandle(int);
int64_t _lseeki64(int, int64_t, int);
int _wchmod(const u16 *, int);
int _wsystem(const u16 *);

static int failed(int code) {
    *_errno() = code;
    return -1;
}
static u16 *widened(const char *text) {
    const int n = text ? MultiByteToWideChar(0, 0, text, -1, NULL, 0) : 0;
    u16 *out = n > 0 ? malloc((size_t)n * 2) : NULL;
    if (out) MultiByteToWideChar(0, 0, text, -1, out, n);
    else failed(n > 0 ? 12 : 22);
    return out;
}

// ---- Streams. The macros getc and putc of old headers count characters in
// FILE and come here when none are left. Streams keep none, so always.
CRT int _filbuf(Stream *s) {
    if (!s) return failed(22);
    s->left = 0;
    return fgetc(s);
}
CRT int _flsbuf(int c, Stream *s) {
    if (!s) return failed(22);
    s->left = 0;
    return fputc((unsigned char)c, s);
}
CRT Stream *freopen(const char *path, const char *mode, Stream *s) {
    u16 *name = widened(path), *how = name ? widened(mode) : NULL;
    Stream *result = how ? _wfreopen(name, how, s) : NULL;
    free(how);
    free(name);
    return result;
}

// ---- Files
CRT int _chmod(const char *path, int mode) {
    u16 *name = widened(path);
    const int result = name ? _wchmod(name, mode) : -1;
    free(name);
    return result;
}
// The size has 32 bits here and the name follows it directly.
typedef struct { u32 attributes; int64_t created, accessed, modified; u32 size; char name[260]; } FoundA;
_Static_assert(offsetof(FoundA, name) == 36, "struct _finddata_t");
static int give(const Found *in, FoundA *out) {
    out->attributes = in->attributes;
    out->created = in->created, out->accessed = in->accessed, out->modified = in->modified;
    out->size = (u32)in->size;
    return WideCharToMultiByte(0, 0, in->name, -1, out->name, sizeof out->name, NULL, NULL) ? 0 : failed(22);
}
CRT int _findnext(intptr_t search, FoundA *out) {
    Found found;
    if (!out || search == -1) return failed(22);
    return _wfindnext64(search, &found) ? failed(2) : give(&found, out);
}
CRT intptr_t _findfirst(const char *pattern, FoundA *out) {
    Found found;
    if (!out) return failed(22);
    u16 *name = widened(pattern);
    if (!name) return -1;
    const intptr_t search = _wfindfirst64(name, &found);
    free(name);
    if (search == -1) return failed(2);
    give(&found, out);
    return search;
}
// The same with a size of 64 bits.
typedef struct { u32 attributes; int64_t created, accessed, modified, size; char name[260]; } FoundA64;
_Static_assert(offsetof(FoundA64, name) == 40, "struct __finddata64_t");
static int give64(const Found *in, FoundA64 *out) {
    out->attributes = in->attributes;
    out->created = in->created, out->accessed = in->accessed, out->modified = in->modified;
    out->size = in->size;
    return WideCharToMultiByte(0, 0, in->name, -1, out->name, sizeof out->name, NULL, NULL) ? 0 : failed(22);
}
CRT int _findnext64(intptr_t search, FoundA64 *out) {
    Found found;
    if (!out || search == -1) return failed(22);
    return _wfindnext64(search, &found) ? failed(2) : give64(&found, out);
}
CRT intptr_t _findfirst64(const char *pattern, FoundA64 *out) {
    Found found;
    if (!out) return failed(22);
    u16 *name = widened(pattern);
    if (!name) return -1;
    const intptr_t search = _wfindfirst64(name, &found);
    free(name);
    if (search == -1) return failed(2);
    give64(&found, out);
    return search;
}
// From the current position on. The waiting kinds try ten times, once a second.
CRT int _locking(int fd, int kind, int32_t bytes) {
    const int64_t at = _lseeki64(fd, 0, 1);
    if (at < 0) return -1;
    if (kind < 0 || kind > 4 || bytes < 0) return failed(22);
    const uintptr_t file = (uintptr_t)_get_osfhandle(fd);
    const u32 low = (u32)at, high = (u32)(at >> 32);
    if (!kind) return UnlockFile(file, low, high, (u32)bytes, 0) ? 0 : failed(13);
    for (int tries = kind == 1 || kind == 3 ? 10 : 1;;) {
        if (LockFile(file, low, high, (u32)bytes, 0)) return 0;
        if (!--tries) return failed(kind == 1 || kind == 3 ? 36 : 13); // EDEADLOCK, EACCES
        Sleep(1000);
    }
}

// ---- Names for temporary files
static u32 next_number(void) {
    static u32 last;
    return __atomic_add_fetch(&last, 1, __ATOMIC_RELAXED);
}
static u32 append(u16 *out, u32 at, u32 value) { // base 32
    char text[7];
    int n = 0;
    do text[n++] = "0123456789abcdefghijklmnopqrstuv"[value & 31];
    while (value >>= 5);
    while (n) out[at++] = (u8)text[--n];
    return at;
}
static int is_folder(const u16 *path) {
    const u32 a = GetFileAttributesW(path);
    return a != UINT32_MAX && a & 16;
}
// TMP comes first, then the folder of the caller, then the one of the system.
CRT u16 *_wtempnam(const u16 *folder, const u16 *prefix) {
    enum { ROOM = 520 };
    u16 *out = malloc(ROOM * sizeof *out);
    if (!out) return failed(12), NULL;
    u32 n = GetEnvironmentVariableW(L"TMP", out, 260), extra = 0;
    if (!n || n >= 260 || !is_folder(out)) {
        for (n = 0; folder && folder[n] && n < 260; ++n) out[n] = folder[n];
        out[n] = 0;
        if (!n || n == 260 || !is_folder(out)) n = GetTempPathW(260, out);
    }
    while (prefix && prefix[extra]) ++extra;
    if (!n || n >= 260 || extra > 200) return free(out), failed(2), NULL;
    if (out[n - 1] != '\\' && out[n - 1] != '/') out[n++] = '\\';
    for (u32 i = 0; i < extra; ++i) out[n++] = prefix[i];
    n = append(out, n, GetCurrentProcessId());
    out[n++] = '-';
    do out[append(out, n, next_number())] = 0;
    while (GetFileAttributesW(out) != UINT32_MAX);
    return out;
}
CRT char *_tempnam(const char *folder, const char *prefix) {
    u16 *where = folder ? widened(folder) : NULL, *start = prefix ? widened(prefix) : NULL;
    u16 *name = (folder && !where) || (prefix && !start) ? NULL : _wtempnam(where, start);
    const int need = name ? WideCharToMultiByte(0, 0, name, -1, NULL, 0, NULL, NULL) : 0;
    char *out = need > 0 ? malloc((size_t)need) : NULL;
    if (out) WideCharToMultiByte(0, 0, name, -1, out, need, NULL, NULL);
    free(name);
    free(start);
    free(where);
    return out;
}
// L_tmpnam is 14 in the headers of this library: "\s" + process + "." + number.
CRT u16 *_wtmpnam(u16 *out) {
    static u16 own[16];
    if (!out) out = own;
    do {
        out[0] = '\\', out[1] = 's';
        u32 n = append(out, 2, GetCurrentProcessId() & 0xffffff);
        out[n++] = '.';
        out[append(out, n, next_number() & 0x7fff)] = 0;
    } while (GetFileAttributesW(out) != UINT32_MAX);
    return out;
}
CRT char *tmpnam(char *out) {
    static char own[16];
    u16 name[16];
    if (!out) out = own;
    _wtmpnam(name);
    for (int i = 0; (out[i] = (char)name[i]); ++i) {}
    return out;
}

// ---- Other programs
enum { NO_INHERIT = 0x80 };
static int pipe_of(uintptr_t end[2]) {
    return CreatePipe(end, end + 1, NULL, 0) ? 0 : failed(24);
}
CRT int _pipe(int *ends, unsigned size, int mode) {
    uintptr_t end[2];
    (void)size;
    if (!ends || mode & ~0xc080) return failed(22);
    if (pipe_of(end)) return -1;
    for (int i = 0; i < 2; ++i) {
        SetHandleInformation(end[i], 1, !(mode & NO_INHERIT));
        ends[i] = _open_osfhandle((intptr_t)end[i], mode);
    }
    return 0;
}
CRT int system(const char *command) {
    if (!command) return _wsystem(NULL);
    u16 *line = widened(command);
    const int result = line ? _wsystem(line) : -1;
    free(line);
    return result;
}
// The programs behind the streams of _popen, until _pclose.
typedef struct Child { struct Child *next; Stream *stream; uintptr_t process; } Child;
static Child *children;
static u32 children_lock;
static void lock_children(void) {
    while (__atomic_exchange_n(&children_lock, 1, __ATOMIC_ACQUIRE)) Sleep(0);
}
static void unlock_children(void) { __atomic_store_n(&children_lock, 0, __ATOMIC_RELEASE); }

static uintptr_t start_shell(const u16 *command, uintptr_t theirs, int reads) {
    static const u16 shell[] = L"C:\\Windows\\System32\\cmd.exe", front[] = L"cmd.exe /c ";
    size_t n = 0, at = 0;
    while (command[n]) ++n;
    u16 *line = malloc((n + sizeof front / 2) * 2);
    if (!line) return failed(12), 0;
    for (; front[at]; ++at) line[at] = front[at];
    for (size_t i = 0; i <= n; ++i) line[at + i] = command[i];
    struct { u32 size, pad; void *names[3]; u32 numbers[7], flags; u16 show, extra; void *more; uintptr_t standard[3]; }
        startup = {.size = 104, .flags = 0x100}; // STARTF_USESTDHANDLES
    _Static_assert(sizeof startup == 104 && offsetof(__typeof__(startup), standard) == 80, "STARTUPINFOW");
    for (u32 i = 0; i < 3; ++i) startup.standard[i] = GetStdHandle(-10u - i);
    startup.standard[reads] = theirs; // what we read is its output
    struct { uintptr_t process, thread; u32 ids[2]; } child;
    const int ok = CreateProcessW(shell, line, NULL, NULL, 1, 0, NULL, NULL, &startup, &child);
    free(line);
    if (!ok) return failed(2), 0;
    dispatch_close(child.thread);
    return child.process;
}
CRT Stream *_wpopen(const u16 *command, const u16 *mode) {
    if (!command || !mode || (*mode != 'r' && *mode != 'w') || (mode[1] && mode[1] != 'b' && mode[1] != 't'))
        return failed(22), NULL;
    const int reads = *mode == 'r';
    const char how[3] = {(char)mode[0], (char)mode[1]};
    uintptr_t end[2];
    Child *c = malloc(sizeof *c);
    if (!c) return failed(12), NULL;
    if (pipe_of(end)) return free(c), NULL;
    const uintptr_t ours = end[!reads], theirs = end[reads];
    SetHandleInformation(ours, 1, 0);
    SetHandleInformation(theirs, 1, 1);
    c->process = start_shell(command, theirs, reads);
    dispatch_close(theirs);
    c->stream = c->process ? _fdopen(_open_osfhandle((intptr_t)ours, mode[1] == 'b' ? 0x8000 : 0x4000), how) : NULL;
    if (!c->stream) {
        dispatch_close(ours);
        if (c->process) dispatch_close(c->process);
        free(c);
        return NULL;
    }
    Stream *result = c->stream;
    lock_children();
    c->next = children;
    children = c;
    unlock_children();
    return result;
}
CRT Stream *_popen(const char *command, const char *mode) {
    u16 *line = widened(command), *how = line ? widened(mode) : NULL;
    Stream *result = how ? _wpopen(line, how) : NULL;
    free(how);
    free(line);
    return result;
}
CRT int _pclose(Stream *s) {
    lock_children();
    Child **at = &children;
    while (*at && (*at)->stream != s) at = &(*at)->next;
    Child *c = *at;
    if (c) *at = c->next;
    unlock_children();
    if (!s || !c) return failed(22);
    fclose(s); // first, so that a program that still reads comes to its end
    u32 code = 0;
    dispatch_wait(c->process, UINT32_MAX);
    const int ok = GetExitCodeProcess(c->process, &code);
    dispatch_close(c->process);
    free(c);
    return ok ? (int)code : failed(10); // ECHILD
}

// ---- Threads. _beginthread closes the handle itself when the thread ends.
typedef struct { void (*run)(void *); void *arg; uintptr_t handle; } Start;
static u32 start_slot(void) {
    static u32 slot = UINT32_MAX;
    u32 now = __atomic_load_n(&slot, __ATOMIC_ACQUIRE);
    if (now != UINT32_MAX) return now;
    const u32 fresh = FlsAlloc(NULL);
    if (fresh == UINT32_MAX) return fresh;
    if (__atomic_compare_exchange_n(&slot, &now, fresh, 0, __ATOMIC_ACQ_REL, __ATOMIC_ACQUIRE)) return fresh;
    FlsFree(fresh);
    return now;
}
CRT __declspec(noreturn) void _endthread(void) {
    const u32 slot = start_slot();
    Start *s = slot == UINT32_MAX ? NULL : FlsGetValue(slot);
    if (s) {
        FlsSetValue(slot, NULL);
        uintptr_t handle;
        while (!(handle = __atomic_load_n(&s->handle, __ATOMIC_ACQUIRE))) Sleep(0);
        dispatch_close(handle);
        free(s);
    }
    ExitThread(0);
}
static u32 begin(void *data) {
    Start *s = data;
    FlsSetValue(start_slot(), s);
    s->run(s->arg);
    _endthread();
}
CRT uintptr_t _beginthread(void (*run)(void *), unsigned stack, void *arg) {
    if (!run) return (uintptr_t)failed(22);
    Start *s = start_slot() == UINT32_MAX ? NULL : calloc(1, sizeof *s);
    if (!s) return (uintptr_t)failed(12);
    s->run = run;
    s->arg = arg;
    const uintptr_t handle = CreateThread(NULL, stack, begin, s, 0, NULL);
    if (handle) __atomic_store_n(&s->handle, handle, __ATOMIC_RELEASE); // from here on the thread owns it
    else free(s), failed(11);
    return handle ? handle : UINTPTR_MAX;
}
