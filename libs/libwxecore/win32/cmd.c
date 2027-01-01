// SPDX-License-Identifier: MIT
// cmd.exe for both widths, written for WXE: runs batch files and the commands
// that setup programs hand over with /c. Its text must not contain anything
// from the program of Windows. Pipes and "for /f" are refused, not ignored.
#include <stdint.h>
typedef uint16_t W;
typedef unsigned U;
typedef uintptr_t H;
#define API __declspec(dllimport)
#define CALL __stdcall
#ifdef _M_IX86
#define NAME(name) __asm__("_" #name)
#else
#define NAME(name)
#endif
typedef struct { U attributes, times[6], high, low, reserved[2]; W name[260], shorter[14]; } Found;
typedef struct { U size; W *reserved, *desktop, *title; U where[7], flags; uint16_t show, more; void *data; H standard[3]; } Startup;
typedef struct { H process, thread; U id, tid; } Started;
typedef struct { U size; void *descriptor; int inherit; } Security;
typedef struct { W year, month, weekday, day, hour, minute, second, milli; } Clock;
API W *CALL GetCommandLineW(void) NAME(GetCommandLineW);
API __declspec(noreturn) void CALL ExitProcess(U) NAME(ExitProcess);
API H CALL CreateFileW(const W *, U, U, const void *, U, U, H) NAME(CreateFileW);
API int CALL ReadFile(H, void *, U, U *, void *) NAME(ReadFile);
API int CALL WriteFile(H, const void *, U, U *, void *) NAME(WriteFile);
API int CALL CloseHandle(H) NAME(CloseHandle);
API int CALL GetFileSizeEx(H, int64_t *) NAME(GetFileSizeEx);
API U CALL SetFilePointer(H, int, int *, U) NAME(SetFilePointer);
API int CALL CreateProcessW(const W *, W *, void *, void *, int, U, void *, const W *, Startup *, Started *) NAME(CreateProcessW);
API U CALL WaitForSingleObject(H, U) NAME(WaitForSingleObject);
API int CALL GetExitCodeProcess(H, U *) NAME(GetExitCodeProcess);
API U CALL GetEnvironmentVariableW(const W *, W *, U) NAME(GetEnvironmentVariableW);
API int CALL SetEnvironmentVariableW(const W *, const W *) NAME(SetEnvironmentVariableW);
API W *CALL GetEnvironmentStringsW(void) NAME(GetEnvironmentStringsW);
API int CALL FreeEnvironmentStringsW(W *) NAME(FreeEnvironmentStringsW);
API U CALL GetCurrentDirectoryW(U, W *) NAME(GetCurrentDirectoryW);
API int CALL SetCurrentDirectoryW(const W *) NAME(SetCurrentDirectoryW);
API U CALL GetFullPathNameW(const W *, U, W *, W **) NAME(GetFullPathNameW);
API U CALL GetFileAttributesW(const W *) NAME(GetFileAttributesW);
API U CALL GetLastError(void) NAME(GetLastError);
API H CALL GetProcessHeap(void) NAME(GetProcessHeap);
API void *CALL HeapAlloc(H, U, uintptr_t) NAME(HeapAlloc);
API int CALL HeapFree(H, U, void *) NAME(HeapFree);
API H CALL GetStdHandle(U) NAME(GetStdHandle);
API int CALL MultiByteToWideChar(U, U, const char *, int, W *, int) NAME(MultiByteToWideChar);
API int CALL WideCharToMultiByte(U, U, const W *, int, char *, int, const char *, int *) NAME(WideCharToMultiByte);
API H CALL FindFirstFileW(const W *, Found *) NAME(FindFirstFileW);
API int CALL FindNextFileW(H, Found *) NAME(FindNextFileW);
API int CALL FindClose(H) NAME(FindClose);
API int CALL DeleteFileW(const W *) NAME(DeleteFileW);
API int CALL CreateDirectoryW(const W *, void *) NAME(CreateDirectoryW);
API int CALL RemoveDirectoryW(const W *) NAME(RemoveDirectoryW);
API int CALL CopyFileW(const W *, const W *, int) NAME(CopyFileW);
API int CALL MoveFileExW(const W *, const W *, U) NAME(MoveFileExW);
API void CALL GetLocalTime(Clock *) NAME(GetLocalTime);
API U CALL GetTickCount(void) NAME(GetTickCount);
API void CALL Sleep(U) NAME(Sleep);
API int CALL SetConsoleCtrlHandler(int(CALL *)(U), int) NAME(SetConsoleCtrlHandler);
API H CALL ShellExecuteW(H, const W *, const W *, const W *, const W *, int) NAME(ShellExecuteW);

enum { LINE = 8192, PATH = 1024, ARGUMENTS = 64, NESTED = 16, NOT_RUN = 9009 };
#define BAD (~0u)
#define INTERRUPTED 0xC000013Au // the program was ended by Ctrl+C
enum { ABORTED = 995 };
enum { ON, LEAVE, QUIT, JUMP, NO_LABEL }; // what stops the rest of a line
typedef struct Script {
    W *text;      // the whole file
    U at, length;
    W *path, *arguments[ARGUMENTS]; // arguments[0] is the name as it was called
    W *tail;      // everything behind the name
    U count, kept;
    struct Script *up;
    struct Saved *saved;
} Script;
typedef struct Saved { struct Saved *next; W *variables, *folder; int delayed; } Saved;
static Script *script;
static U level;   // ERRORLEVEL
static int stop, echo = 1, delayed, depth;
static H streams[3];
static W *loop_values[128];
static struct Pushed { struct Pushed *next; W *folder; } *pushed;

// Text

static void *take(uintptr_t bytes) {
    void *p = HeapAlloc(GetProcessHeap(), 8, bytes);
    if (!p) ExitProcess(8);
    return p;
}
static void drop(void *p) { if (p) HeapFree(GetProcessHeap(), 0, p); }
static W *buffer(void) { return take(LINE * sizeof(W)); }
static U size(const W *s) { U n = 0; while (s[n]) ++n; return n; }
static W lower(W c) { return c >= 'A' && c <= 'Z' ? c + 32 : c; }
static int blank(W c) { return c == ' ' || c == '\t'; }
static int separator(W c) { return blank(c) || c == ',' || c == ';' || c == '='; }
static U add(W *out, U n, const W *s) {
    while (*s && n < LINE - 1) out[n++] = *s++;
    out[n] = 0;
    return n;
}
static W *copy(const W *s) { U n = size(s); W *p = take((n + 1) * sizeof(W)); for (U i = 0; i < n; ++i) p[i] = s[i]; return p; }
static int order(const W *a, const W *b, int fold) {
    for (;; ++a, ++b) {
        W x = fold ? lower(*a) : *a, y = fold ? lower(*b) : *b;
        if (x != y || !x) return (int)x - (int)y;
    }
}
static int is(const W *a, const W *b) { return !order(a, b, 1); }
static const W *skip(const W *p) { while (blank(*p)) ++p; return p; }
static U number(U value, W *out) {
    W digits[12]; U n = 0, k = 0; int v = (int)value; U u = v < 0 ? 0u - value : value;
    do digits[n++] = (W)('0' + u % 10); while (u /= 10);
    if (v < 0) out[k++] = '-';
    while (n) out[k++] = digits[--n];
    out[k] = 0;
    return k;
}
// 1 if the whole text is a number: decimal, 0x or octal as in Windows
static int integer(const W *s, int *out) {
    int minus = *s == '-'; U base = 10, v = 0;
    if (*s == '-' || *s == '+') ++s;
    if (!*s) return 0;
    if (*s == '0' && lower(s[1]) == 'x') base = 16, s += 2;
    else if (*s == '0' && s[1]) base = 8, ++s;
    for (; *s; ++s) {
        W c = lower(*s); U d = c >= '0' && c <= '9' ? c - '0' : c >= 'a' && c <= 'f' ? c - 'a' + 10u : 99u;
        if (d >= base) return 0;
        v = v * base + d;
    }
    *out = (int)(minus ? 0u - v : v);
    return 1;
}
static void put(H to, const W *s) {
    U n = size(s), done; char *bytes = take(n * 3 + 1);
    int k = WideCharToMultiByte(65001, 0, s, (int)n, bytes, (int)n * 3, 0, 0);
    if (k > 0) WriteFile(to, bytes, (U)k, &done, 0);
    drop(bytes);
}
static void say(const W *s) { put(streams[1], s); }
static U fail(const W *what, const W *why) {
    put(streams[2], what);
    put(streams[2], why);
    put(streams[2], L"\r\n");
    return level = 1;
}
// One argument. Quotes are kept if raw. 0 at the end.
static int next(const W **at, W *out, int raw) {
    const W *p = *at; U n = 0; int quoted = 0;
    while (separator(*p)) ++p;
    if (!*p) { *at = p; *out = 0; return 0; }
    for (; *p && (quoted || !separator(*p)); ++p) {
        if (*p == '"') quoted = !quoted;
        if ((*p != '"' || raw) && n < LINE - 1) out[n++] = *p;
    }
    out[n] = 0; *at = p;
    return 1;
}

// Variables

static int variable(const W *name, W *out) {
    Clock t;
    *out = 0;
    if (GetEnvironmentVariableW(name, out, LINE)) return 1;
    if (is(name, L"ERRORLEVEL")) return number(level, out) > 0;
    if (is(name, L"CD")) return GetCurrentDirectoryW(LINE, out) > 0;
    if (is(name, L"RANDOM")) return number((GetTickCount() * 1103515245u + 12345u) >> 16 & 32767, out) > 0;
    if (is(name, L"CMDEXTVERSION")) return number(2, out) > 0;
    int date = is(name, L"DATE");
    if (!date && !is(name, L"TIME")) return 0;
    GetLocalTime(&t);
    U v[3] = {date ? t.year : t.hour, date ? t.month : t.minute, date ? t.day : t.second}, n = 0;
    for (U i = 0; i < 3; ++i) {
        if (i) out[n++] = date ? '-' : ':';
        if (v[i] < 10) out[n++] = '0';
        n += number(v[i], out + n);
    }
    return 1;
}
// The parts of a path that %~dpnx1 names
static U part(const W *value, const W *letters, U count, W *out, U n) {
    W *full = buffer(), *plain = buffer();
    const W *p = value; U k = 0, name = 0, dot;
    for (; *p; ++p) if (*p != '"') plain[k++] = *p;
    U want = 0;
    for (U i = 0; i < count; ++i) {
        W c = lower(letters[i]);
        want |= c == 'f' ? 15 : c == 'd' ? 1 : c == 'p' ? 2 : c == 'n' ? 4 : c == 'x' ? 8 : c == 's' ? 0 : 16;
    }
    if (!(want & 15)) n = add(out, n, plain);
    else if (*plain && GetFullPathNameW(plain, LINE, full, 0)) {
        for (k = 0; full[k]; ++k) if (full[k] == '\\') name = k + 1;
        for (dot = k; dot > name && full[dot] != '.'; --dot) {}
        if (full[dot] != '.') dot = k;
        U edge[5] = {0, full[1] == ':' ? 2 : 0, name, dot, k};
        for (U i = 0; i < 4; ++i)
            for (U j = edge[i]; (want >> i & 1) && j < edge[i + 1] && n < LINE - 1; ++j) out[n++] = full[j];
        out[n] = 0;
    }
    drop(full), drop(plain);
    return n;
}
// %name%, %name:from=to%, %name:~start,length% behind the first sign
static const W *expand(const W *p, W sign, W *out, U *n) {
    W *name = buffer(), *value = buffer(); const W *q = p; U k = 0;
    while (*q && *q != sign && *q != ':' && *q != '\n') name[k++] = *q++;
    int colon = *q == ':' && k; const W *change = q + 1;
    if (*q == ':') while (*q && *q != sign && *q != '\n') ++q;
    if (*q != sign || !k) { drop(name), drop(value); return 0; }
    int known = variable(name, value);
    if (!known) { if (!script) *n = 0, q = 0; }
    else if (!colon) *n = add(out, *n, value);
    else if (*change == '~') {
        int at = 0, count = 0x7fffffff, length = (int)size(value), minus = 0; const W *c = change + 1;
        if (*c == '-') minus = 1, ++c;
        for (; *c >= '0' && *c <= '9'; ++c) at = at * 10 + *c - '0';
        if (minus) at = at > length ? 0 : length - at;
        if (*c == ',') {
            minus = *++c == '-'; c += minus;
            for (count = 0; *c >= '0' && *c <= '9'; ++c) count = count * 10 + *c - '0';
            if (minus) count = length - at - count;
        }
        for (int i = at; i < length && i - at < count && *n < LINE - 1; ++i) out[(*n)++] = value[i];
    } else {
        const W *equal = change; int any = *change == '*';
        while (equal < q && *equal != '=') ++equal;
        const W *from = change + any; U length = (U)(equal - from);
        for (const W *v = value; *v;) {
            const W *hit = v; U i;
            for (;; ++hit) {
                for (i = 0; i < length && hit[i] && lower(hit[i]) == lower(from[i]); ++i) {}
                if (i == length || !*hit || !any) break;
            }
            if (length && i == length && equal < q) {
                for (const W *c = equal + 1; c < q && *n < LINE - 1; ++c) out[(*n)++] = *c;
                v = hit + length;
                if (any) { *n = add(out, *n, v); break; }
            } else if (*n < LINE - 1) out[(*n)++] = *v++;
            else break;
        }
    }
    out[*n] = 0;
    drop(name), drop(value);
    return q ? q + 1 : 0;
}
// Arguments of the batch file and variables. This comes before anything else.
static W *percent(const W *p, const W *end) {
    W *out = buffer(); U n = 0;
    while (p < end && n < LINE - 1) {
        if (*p != '%') { out[n++] = *p++; continue; }
        if (p[1] == '%' && script) { out[n++] = '%'; p += 2; continue; }
        if (script && (p[1] == '*' || p[1] == '~' || (p[1] >= '0' && p[1] <= '9'))) {
            const W *q = p + 1;
            if (*q == '*') { n = add(out, n, script->tail); p += 2; continue; }
            int tilde = *q == '~'; const W *letters = q += tilde;
            while (*q && ((lower(*q) >= 'a' && lower(*q) <= 'z') || *q == '$')) ++q;
            if (*q >= '0' && *q <= '9') {
                U i = (U)(*q - '0');
                const W *value = i < script->count ? script->arguments[i] : L"";
                if (!i && tilde && q > letters) value = script->path;
                n = tilde ? part(value, letters, (U)(q - letters), out, n) : add(out, n, value);
                p = q + 1;
                continue;
            }
        }
        const W *after = expand(p + 1, '%', out, &n);
        if (after && after <= end) p = after;
        else if (script) ++p;
        else out[n++] = *p++;
    }
    out[n] = 0;
    return out;
}
// Loop variables, and !name! after "setlocal enabledelayedexpansion"
static W *late(const W *p) {
    W *out = buffer(); U n = 0;
    while (*p && n < LINE - 1) {
        if (*p == '%') {
            const W *q = p + 1; int tilde = *q == '~'; const W *letters = q += tilde;
            if (tilde) while (*q && q[1] && lower(q[1]) >= 'a' && lower(q[1]) <= 'z' && !loop_values[*q & 127]) ++q;
            if (*q && *q < 128 && loop_values[*q]) {
                n = tilde ? part(loop_values[*q], letters, (U)(q - letters), out, n) : add(out, n, loop_values[*q]);
                p = q + 1;
                continue;
            }
        } else if (*p == '!' && delayed) {
            const W *after = expand(p + 1, '!', out, &n);
            p = after ? after : p + 1;
            continue;
        }
        out[n++] = *p++;
    }
    out[n] = 0;
    return out;
}

// Programs

static int file(const W *path) { U a = GetFileAttributesW(path); return a != BAD && !(a & 16); }
// Find a program as given or with an extension, in the folder and then in PATH
static int find(const W *name, W *out) {
    static const W *const kinds[] = {L"", L".com", L".exe", L".bat", L".cmd"};
    U n = size(name), dot = 0, path = 0;
    for (U i = 0; i < n; ++i) {
        if (name[i] == '\\' || name[i] == '/' || name[i] == ':') path = 1, dot = 0;
        if (name[i] == '.') dot = 1;
    }
    W *list = buffer(), *try = buffer(); int found = 0;
    if (!path) GetEnvironmentVariableW(L"PATH", list, LINE);
    const W *p = list;
    for (int here = 1; !found && (here || *p); here = 0) {
        U k = 0;
        if (!here) {
            for (; *p && *p != ';'; ++p) if (*p != '"' && k < LINE - 2) try[k++] = *p;
            if (*p) ++p;
            if (!k) continue;
            if (try[k - 1] != '\\') try[k++] = '\\';
        }
        k = add(try, k, name);
        for (U i = !dot; i < 5 && !found; ++i) {
            add(try, k, kinds[i]);
            if (file(try)) found = GetFullPathNameW(try, LINE, out, 0) > 0;
        }
        if (path) break;
    }
    drop(list), drop(try);
    return found;
}
static int ends(const W *s, const W *with) { U a = size(s), b = size(with); return a >= b && is(s + a - b, with); }
static void run_batch(const W *path, const W *name, const W *tail);

// Ctrl+C ends the program that runs and what is left of the line, but not the
// command processor. A batch file asks first.
static volatile int interrupted;
static int cancelled;
static int CALL on_event(U event) {
    if (event > 1) return 0; // the window closes
    interrupted = 1;
    return 1;
}
// The handler has its own thread, which may be later than what the event ended.
static void await_interrupt(void) { for (U i = 0; i < 500 && !interrupted; ++i) Sleep(1); }
static int read_line(W *out);
static void check_interrupt(void) {
    if (!interrupted || stop == QUIT) return;
    W *answer = buffer(); int ends = 1;
    if (!script) say(L"\r\n");
    while (script) {
        interrupted = 0;
        say(L"\r\nStop the batch file (Y/N)? ");
        if (!read_line(answer) || interrupted) break;
        W c = lower(*skip(answer));
        ends = c != 'n';
        if (c == 'n' || c == 'y') break;
    }
    interrupted = 0;
    if (ends) stop = QUIT, cancelled = 1;
    drop(answer);
}
static U launch(const W *path, const W *name, const W *tail, int wait, const W *folder, U flags) {
    Startup s = {0}; Started p; W *line = buffer();
    s.size = sizeof s; s.flags = 0x100;
    for (U i = 0; i < 3; ++i) s.standard[i] = streams[i];
    U n = add(line, 0, L"\"");
    n = add(line, n, *name ? name : path);
    n = add(line, n, L"\"");
    if (*tail && !blank(*tail)) n = add(line, n, L" ");
    add(line, n, tail);
    int ok = CreateProcessW(path, line, 0, 0, 1, flags, 0, folder, &s, &p);
    drop(line);
    if (!ok) { U error = GetLastError(); fail(path, L" could not be started."); return level = error ? error : 1; }
    U code = 0;
    if (wait) WaitForSingleObject(p.process, BAD), GetExitCodeProcess(p.process, &code);
    if (code == INTERRUPTED) await_interrupt();
    CloseHandle(p.thread), CloseHandle(p.process);
    return wait ? level = code : 0;
}
// A finite, non-interactive wait for installations without timeout.exe.
// Prefer a real command on PATH. Do not silently ignore a keypress or
// turn an invalid argument into an indefinite wait.
static void timeout_command(const W *tail) {
    W *arg = buffer();
    int duration = 0, nobreak = 0;
    U seconds = 0;
    while (next(&tail, arg, 0)) {
        if (!nobreak && is(arg, L"/nobreak")) {
            nobreak = 1;
            continue;
        }
        if (duration) goto invalid;
        if (is(arg, L"/t") && !next(&tail, arg, 0)) goto invalid;
        if (!*arg) goto invalid;
        for (const W *p = arg; *p; ++p) {
            if (*p < '0' || *p > '9') goto invalid;
            seconds = seconds * 10 + (*p - '0');
            if (seconds > 99999) goto invalid;
        }
        duration = 1;
    }
    if (!duration || (!nobreak && seconds)) goto invalid;
    drop(arg);
    U start = GetTickCount(), length = seconds * 1000;
    while (!interrupted) {
        U elapsed = GetTickCount() - start;
        if (elapsed >= length) break;
        U remaining = length - elapsed;
        Sleep(remaining < 100 ? remaining : 100);
    }
    level = interrupted ? INTERRUPTED : 0;
    return;
invalid:
    drop(arg);
    fail(L"timeout: ", L"expected /t 0..99999 /nobreak.");
}
static void external(const W *name, const W *tail, int called) {
    W *path = buffer();
    if (!find(name, path)) {
        if (is(name, L"timeout") || is(name, L"timeout.exe")) timeout_command(tail);
        else fail(name, L" is not known as a command, program or batch file."), level = NOT_RUN;
    }
    else if (ends(path, L".bat") || ends(path, L".cmd")) {
        run_batch(path, name, tail);
        if (script && !called && !stop) stop = LEAVE; // without "call" there is no way back
    } else launch(path, name, tail, 1, 0, 0);
    drop(path);
}
static void start(const W *p) {
    W *word = buffer(), *path = buffer(), *folder = buffer(); int wait = 0, titled = 0; U flags = 16;
    for (;;) {
        p = skip(p);
        const W *before = p;
        if (*p == '"' && !titled) { next(&p, word, 0); titled = 1; continue; }
        if (*p != '/') { p = before; break; }
        next(&p, word, 0);
        if (is(word, L"/w") || is(word, L"/wait")) wait = 1;
        else if (is(word, L"/b")) flags = 0;
        else if (is(word, L"/d")) next(&p, folder, 0);
        else if (lower(word[1]) == 'd' && word[2]) add(folder, 0, word + 2);
        else if (is(word, L"/low")) flags |= 0x40;
        else if (is(word, L"/belownormal")) flags |= 0x4000;
        // Window state, other priorities and /i change nothing here.
    }
    level = 0;
    if (!next(&p, word, 0)) add(word, 0, L"cmd.exe");
    if (!find(word, path)) {
        if ((uintptr_t)ShellExecuteW(0, L"open", word, skip(p), *folder ? folder : 0, 1) <= 32)
            fail(word, L" was not found."), level = NOT_RUN;
    } else launch(path, word, p, wait, *folder ? folder : 0, flags);
    drop(word), drop(path), drop(folder);
}

// Files

// Call the function for each name that matches. The folder stays in front.
static U each(const W *pattern, int folders, U (*act)(const W *, const W *), const W *more) {
    U n = size(pattern), base = 0, done = 0; int wild = 0;
    for (U i = 0; i < n; ++i) {
        if (pattern[i] == '\\' || pattern[i] == '/' || pattern[i] == ':') base = i + 1;
        if (pattern[i] == '*' || pattern[i] == '?') wild = 1;
    }
    if (!wild) return GetFileAttributesW(pattern) == BAD ? 0 : act(pattern, more);
    Found *f = take(sizeof *f); W *full = buffer();
    H h = FindFirstFileW(pattern, f);
    if (h != ~(H)0) {
        do {
            int dots = f->name[0] == '.' && (!f->name[1] || (f->name[1] == '.' && !f->name[2]));
            if (dots || !(f->attributes & 16) != !folders) continue;
            for (U i = 0; i < base; ++i) full[i] = pattern[i];
            add(full, base, f->name);
            done += act(full, more);
            check_interrupt();
        } while (!stop && FindNextFileW(h, f));
        FindClose(h);
    }
    drop(f), drop(full);
    return done;
}
static U erase(const W *path, const W *more) { (void)more; return DeleteFileW(path) ? 1 : (level = 1, 0); }
static U clear(const W *path, const W *more) {
    W *all = buffer();
    // A link is removed itself. Its target belongs to somebody else.
    if (!(GetFileAttributesW(path) & 0x400)) {
        add(all, add(all, 0, path), L"\\*");
        each(all, 0, erase, 0);
        each(all, 1, clear, 0);
    }
    drop(all);
    (void)more;
    return RemoveDirectoryW(path) ? 1 : (level = 1, 0);
}
static U place(const W *from, const W *to, int move) {
    W *target = buffer(); U n = add(target, 0, to), a = GetFileAttributesW(to);
    if ((a != BAD && a & 16) || (n && to[n - 1] == '\\')) {
        const W *name = from;
        for (const W *p = from; *p; ++p) if (*p == '\\' || *p == '/' || *p == ':') name = p + 1;
        if (n && to[n - 1] != '\\') n = add(target, n, L"\\");
        add(target, n, name);
    }
    int ok = move ? MoveFileExW(from, target, 3) : CopyFileW(from, target, 0);
    drop(target);
    if (!ok) fail(from, move ? L" could not be moved." : L" could not be copied.");
    return ok != 0;
}
static U copy_one(const W *from, const W *to) { return place(from, to, 0); }
static U move_one(const W *from, const W *to) { return place(from, to, 1); }
static void make_folder(W *path) {
    for (U i = 1; path[i]; ++i)
        if ((path[i] == '\\' || path[i] == '/') && path[i - 1] != ':') {
            W c = path[i]; path[i] = 0; CreateDirectoryW(path, 0); path[i] = c;
        }
    if (!CreateDirectoryW(path, 0)) fail(path, L" could not be created, or it exists.");
}
static W *read_all(const W *path) {
    H h = CreateFileW(path, 0x80000000u, 3, 0, 3, 0, 0); int64_t bytes = 0; U got = 0;
    if (h == ~(H)0) return 0;
    W *text = 0;
    if (GetFileSizeEx(h, &bytes) && bytes < 16 << 20) {
        char *raw = take((U)bytes + 1);
        if (ReadFile(h, raw, (U)bytes, &got, 0)) {
            int mark = got > 2 && (uint8_t)raw[0] == 0xef && (uint8_t)raw[1] == 0xbb && (uint8_t)raw[2] == 0xbf;
            text = take(((uintptr_t)got + 1) * sizeof(W));
            MultiByteToWideChar(mark ? 65001 : 1, 0, raw + mark * 3, (int)got - mark * 3, text, (int)got);
        }
        drop(raw);
    }
    CloseHandle(h);
    return text;
}
// 0 at the end of the input. Ctrl+C gives an empty line.
static int read_line(W *out) {
    char c, *raw = take(LINE); U got, n = 0; int halted = 0;
    for (;;) {
        got = 0;
        int ok = ReadFile(streams[0], &c, 1, &got, 0);
        if (!got) { halted = GetLastError() == ABORTED; break; }
        if (!ok || c == '\n') break;
        if (c != '\r' && n < LINE - 1) raw[n++] = c;
    }
    if (halted) n = 0, await_interrupt();
    int ended = !got && !n && !halted;
    out[MultiByteToWideChar(65001, 0, raw, (int)n, out, LINE - 1)] = 0;
    drop(raw);
    return !ended;
}
// Commands that take files. Options start with a slash.
static void files(const W *name, const W *p) {
    W *a = buffer(), *b = buffer(), *word = buffer(); int all = 0, count = 0;
    int del = is(name, L"del") || is(name, L"erase"), rd = is(name, L"rd") || is(name, L"rmdir");
    int md = is(name, L"md") || is(name, L"mkdir"), type = is(name, L"type"), ren = is(name, L"ren") || is(name, L"rename");
    level = 0;
    while (next(&p, word, 0)) {
        if (*word == '/') { all |= lower(word[1]) == 's'; continue; }
        ++count;
        if (md) make_folder(word);
        else if (del) {
            U attributes = GetFileAttributesW(word);
            if (all) fail(L"del /s", L" is not available.");
            else if (attributes != BAD && attributes & 16) { add(word, size(word), L"\\*"); each(word, 0, erase, 0); }
            else if (!each(word, 0, erase, 0) && !level) put(streams[2], word), put(streams[2], L" was not found.\r\n");
        } else if (rd) {
            if (GetFileAttributesW(word) == BAD) level = 2;
            else if (all) clear(word, 0);
            else if (!RemoveDirectoryW(word)) fail(word, L" could not be removed.");
        } else if (type) {
            W *text = read_all(word);
            if (text) say(text);
            else fail(word, L" could not be read.");
            drop(text);
        } else add(count == 1 ? a : b, 0, word);
    }
    if (!count) fail(name, L" needs a file name.");
    else if (!md && !del && !rd && !type) {
        if (count > 2 || (ren && count != 2)) fail(name, L" with these files is not available.");
        else if (ren) {
            U base = 0; W *full = buffer();
            for (U i = 0; a[i]; ++i) if (a[i] == '\\' || a[i] == '/' || a[i] == ':') base = i + 1;
            for (U i = 0; i < base; ++i) full[i] = a[i];
            add(full, base, b);
            if (!MoveFileExW(a, full, 0)) fail(a, L" could not be renamed.");
            drop(full);
        } else if (!each(a, 0, is(name, L"copy") ? copy_one : move_one, count == 2 ? b : L".") && !level)
            fail(a, L" was not found.");
    }
    drop(a), drop(b), drop(word);
}

// The state of variables that setlocal keeps

static void save(void) {
    Saved *s = take(sizeof *s); W *all = GetEnvironmentStringsW(); U n = 0;
    while (all[n] || all[n + 1]) ++n;
    s->variables = take((n + 2) * sizeof(W));
    for (U i = 0; i < n; ++i) s->variables[i] = all[i];
    FreeEnvironmentStringsW(all);
    s->folder = buffer(); GetCurrentDirectoryW(LINE, s->folder);
    s->delayed = delayed; s->next = script->saved; script->saved = s;
}
static void set_each(W *list, int remove) {
    for (W *p = list; *p; p += size(p) + 1) {
        U equal = 1;
        while (p[equal] && p[equal] != '=') ++equal;
        if (*p == '=' || !p[equal]) continue;
        p[equal] = 0;
        SetEnvironmentVariableW(p, remove ? 0 : p + equal + 1);
        p[equal] = '=';
    }
}
static void restore(void) {
    Saved *s = script ? script->saved : 0;
    if (!s) return;
    W *now = GetEnvironmentStringsW(); U n = 0;
    while (now[n] || now[n + 1]) ++n;
    W *mine = take((n + 2) * sizeof(W));
    for (U i = 0; i < n; ++i) mine[i] = now[i];
    FreeEnvironmentStringsW(now);
    set_each(mine, 1), set_each(s->variables, 0);
    SetCurrentDirectoryW(s->folder);
    delayed = s->delayed; script->saved = s->next;
    drop(mine), drop(s->variables), drop(s->folder), drop(s);
}

// set /a: + - * / % & | ^ << >> ~ ! ( ) and = with names
static int sum(const W **p, int rank);
static int atom(const W **p) {
    *p = skip(*p);
    W c = **p;
    if (c == '-' || c == '+' || c == '~' || c == '!') { ++*p; int v = atom(p); return c == '-' ? (int)(0u - (U)v) : c == '~' ? ~v : c == '!' ? !v : v; }
    if (c == '(') { ++*p; int v = sum(p, 0); *p = skip(*p); if (**p == ')') ++*p; else level = 1; return v; }
    W *word = buffer(), *value = buffer(); U n = 0; int v = 0;
    while (**p && ((lower(**p) >= 'a' && lower(**p) <= 'z') || (**p >= '0' && **p <= '9') || **p == '_')) word[n++] = *(*p)++;
    if (!n) level = 1;
    else if (!integer(word, &v)) { if (*word >= '0' && *word <= '9') level = 1; else if (variable(word, value)) integer(value, &v); }
    drop(word), drop(value);
    return v;
}
static int sum(const W **p, int rank) {
    static const char signs[] = "|^&<+*"; // weakest first
    int v = atom(p);
    for (;;) {
        *p = skip(*p);
        W c = **p, kind = c == '>' ? '<' : c == '-' ? '+' : c == '/' || c == '%' ? '*' : c;
        int r = 0;
        while (signs[r] && signs[r] != (char)kind) ++r;
        if (!kind || !signs[r] || r < rank) return v;
        *p += r == 3 ? 2 : 1;
        int b = sum(p, r + 1);
        if ((c == '/' || c == '%') && (!b || (b == -1 && v == (int)0x80000000u))) { if (!b) level = 1; v = c == '/' ? v : 0; continue; }
        v = c == '|' ? v | b : c == '^' ? v ^ b : c == '&' ? v & b : c == '<' ? (int)((U)v << (b & 31)) : c == '>' ? v >> (b & 31)
          : c == '+' ? (int)((U)v + (U)b) : c == '-' ? (int)((U)v - (U)b) : c == '*' ? (int)((U)v * (U)b) : c == '/' ? v / b : v % b;
    }
}
static void calculate(const W *p) {
    W *plain = buffer(), *text = buffer(), digits[16]; U n = 0; int v = 0;
    for (; *p; ++p) if (*p != '"') plain[n++] = *p;
    const W *q = plain;
    level = 0;
    do {
        q = skip(q);
        const W *r = q; U k = 0, sign = 0;
        while (*r && ((lower(*r) >= 'a' && lower(*r) <= 'z') || (*r >= '0' && *r <= '9') || *r == '_')) text[k++] = *r++;
        text[k] = 0; r = skip(r);
        if (k && *r && r[1] == '=') sign = *r++;
        if (k && *r == '=') {
            ++r;
            v = sum(&r, 0);
            if (sign) {
                W *old = buffer(); int a = 0;
                if (variable(text, old)) integer(old, &a);
                v = sign == '+' ? a + v : sign == '-' ? a - v : sign == '*' ? a * v : sign == '/' && v ? a / v : sign == '%' && v ? a % v : (level = 1, a);
                drop(old);
            }
            number((U)v, digits);
            if (!level) SetEnvironmentVariableW(text, digits);
        } else r = q, v = sum(&r, 0);
        q = skip(r);
    } while (*q == ',' && ++q);
    if (*q || level) fail(L"set /a: ", L"the calculation is not valid.");
    else if (!script) number((U)v, digits), say(digits);
    drop(plain), drop(text);
}
static void set(const W *p) {
    p = skip(p);
    if (*p == '/' && lower(p[1]) == 'a') { calculate(p + 2); return; }
    int ask = *p == '/' && lower(p[1]) == 'p';
    if (ask) p = skip(p + 2);
    W *text = copy(p); W *q = text; U n, equal = 0;
    if (*q == '"') { ++q; for (n = size(q); n && q[n] != '"'; --n) {} if (n) q[n] = 0; }
    while (q[equal] && q[equal] != '=') ++equal;
    level = 0;
    if (q[equal]) {
        W *value = q + equal + 1; q[equal] = 0;
        W *answer = ask ? buffer() : 0;
        if (ask) { say(value); if (!read_line(answer) || !*answer) level = 1; else SetEnvironmentVariableW(q, answer); }
        else SetEnvironmentVariableW(q, *value ? value : 0);
        drop(answer);
    } else {
        W *all = GetEnvironmentStringsW(); int any = 0;
        for (n = size(q); n && blank(q[n - 1]); --n) q[n - 1] = 0;
        for (W *v = all; *v; v += size(v) + 1) {
            U i = 0;
            while (q[i] && lower(q[i]) == lower(v[i])) ++i;
            if (!q[i] && *v != '=') say(v), say(L"\r\n"), any = 1;
        }
        FreeEnvironmentStringsW(all);
        if (!any) fail(q, L" is not defined.");
    }
    drop(text);
}

// Batch files

static int jump(const W *label) {
    W *want = buffer(), *word = buffer(); U n = 0; int found = 0;
    label = skip(label); if (*label == ':') ++label;
    while (*label && !blank(*label) && *label != ':') want[n++] = *label++;
    if (is(want, L"eof")) { stop = LEAVE; found = 1; }
    for (U round = 0; round < 2 && !found && script; ++round) {
        U at = round ? 0 : script->at, end = round ? script->at : script->length;
        while (at < end && !found) {
            const W *p = skip(script->text + at);
            while (at < script->length && script->text[at++] != '\n') {}
            if (*p != ':') continue;
            p = skip(p + 1);
            for (n = 0; *p && !blank(*p) && *p != '\r' && *p != '\n' && *p != ':' && n < LINE - 1; ) word[n++] = *p++;
            word[n] = 0;
            if (is(word, want)) script->at = at, stop = JUMP, found = 1;
        }
    }
    if (!found) fail(want, L" is not a label of the batch file."), stop = LEAVE;
    drop(want), drop(word);
    return found;
}
static void shift(U from) {
    if (!script || from >= script->count) return;
    drop(script->arguments[from]);
    for (U i = from; i + 1 < script->count; ++i) script->arguments[i] = script->arguments[i + 1];
    --script->count;
}
static int line(const W **p, int run, int inside);
static void play(Script *s) {
    s->up = script; script = s;
    while (stop == ON && s->at < s->length) {
        W *all = 0;
        for (;;) { // a block in parentheses goes on in the next lines
            U first = s->at, end;
            while (s->at < s->length && s->text[s->at] != '\n') ++s->at;
            end = s->at;
            if (s->at < s->length) ++s->at;
            while (end > first && (s->text[end - 1] == '\r' || s->text[end - 1] == 26)) --end;
            // ^ at the end joins the next line.
            int join = end > first && s->text[end - 1] == '^' && !(end > first + 1 && s->text[end - 2] == '^');
            const W *start = skip(s->text + first);
            W *more = *start == ':' && !all ? take(sizeof(W)) : percent(s->text + first, s->text + end - join);
            if (all) {
                U n = size(all), k = size(more); W *both = take((n + k + 2) * sizeof(W));
                for (U i = 0; i < n; ++i) both[i] = all[i];
                for (U i = 0; i < k; ++i) both[n + i] = more[i];
                drop(all), drop(more), all = both;
            } else all = more;
            const W *check = all;
            if (join && s->at < s->length) continue;
            if (line(&check, 0, 0) >= 0 || s->at >= s->length) break;
            W *both = take((size(all) + 2) * sizeof(W)); U n = size(all);
            for (U i = 0; i < n; ++i) both[i] = all[i];
            both[n] = '\n';
            drop(all), all = both;
        }
        const W *p = skip(all);
        if (*p && echo && *p != '@') { W *folder = buffer(); GetCurrentDirectoryW(LINE, folder); say(folder), say(L">"), say(p), say(L"\r\n"); drop(folder); }
        if (line(&p, 1, 0) < 0) fail(L"", L"The batch file ends inside of a block."), stop = LEAVE;
        drop(all);
        if (stop == JUMP) stop = ON;
    }
    while (s->saved) restore();
    script = s->up;
    if (stop == LEAVE || stop == NO_LABEL) stop = ON;
}
static void run_text(W *text, U at, const W *path, const W *name, const W *tail) {
    if (depth >= NESTED) { fail(name, L": too many batch files call each other."); stop = QUIT; return; }
    Script *s = take(sizeof *s); W *word = buffer(); const W *p = skip(tail);
    s->text = text, s->length = size(text), s->at = at;
    s->path = copy(path), s->tail = copy(p);
    s->arguments[s->count++] = copy(name);
    while (s->count < ARGUMENTS && next(&p, word, 1)) s->arguments[s->count++] = copy(word);
    drop(word);
    ++depth; play(s); --depth;
    for (U i = 0; i < s->count; ++i) drop(s->arguments[i]);
    drop(s->path), drop(s->tail), drop(s);
}
static void run_batch(const W *path, const W *name, const W *tail) {
    W *text = read_all(path); int before = echo;
    if (!text) { fail(path, L" could not be read."); return; }
    run_text(text, 0, path, name, tail);
    if (!depth) echo = before;
    drop(text);
}

// One command without operators

static int option(const W *p, const W *word) { W *a = buffer(); int r = next(&p, a, 0) && is(a, word); drop(a); return r; }
static void command(const W *text, int called) {
    W *own = late(text), *name = buffer(); const W *p = skip(own), *q; U n = 0; int quoted = 0;
    if (!*p) goto done;
    for (q = p; *q && (quoted || (!separator(*q) && *q != '/' && !(n && *q == '(') )); ++q) {
        if (*q == '"') quoted = !quoted;
        else name[n++] = *q;
        name[n] = 0;
        // "echo.", "cd\" and "cd.." need no blank.
        if ((is(name, L"echo") && (q[1] == '.' || q[1] == ':')) || (is(name, L"cd") && (q[1] == '\\' || q[1] == '.'))) { ++q; break; }
    }
    if (*name == ':' || is(name, L"rem")) goto done;
    if (is(name, L"echo")) {
        if (*q == '.' || *q == ':') say(q + 1), say(L"\r\n");
        else if (option(q, L"off")) echo = 0;
        else if (option(q, L"on")) echo = 1;
        else if (!*skip(q)) say(echo ? L"ECHO is on.\r\n" : L"ECHO is off.\r\n");
        else say(q + 1), say(L"\r\n");
    } else if (is(name, L"set")) set(q);
    else if (is(name, L"exit")) {
        W *a = buffer(); int here = 0, code;
        if (next(&q, a, 0) && is(a, L"/b")) here = 1, next(&q, a, 0);
        if (integer(a, &code)) level = (U)code;
        stop = here && script ? LEAVE : QUIT;
        drop(a);
    } else if (is(name, L"goto")) {
        if (script && !*skip(q)) {
            fail(name, L" needs a label.");
            script->at = script->length;
            stop = NO_LABEL;
        } else jump(q);
    }
    else if (is(name, L"call")) {
        q = skip(q);
        if (*q == ':' && script) {
            W *label = buffer(); U at = script->at; const W *rest = q;
            next(&rest, label, 0);
            if (jump(label) && stop == JUMP) {
                U to = script->at;
                stop = ON; script->at = at;
                run_text(script->text, to, script->path, label, rest);
            } else if (stop == LEAVE) stop = ON;
            script->at = at;
            drop(label);
        } else { W *again = percent(q, q + size(q)); command(again, 1); drop(again); }
    } else if (is(name, L"start")) start(q);
    else if (is(name, L"shift")) { int from = 0; q = skip(q); if (*q == '/') integer(q + 1, &from); shift((U)from); }
    else if (is(name, L"setlocal")) {
        if (script) save();
        W *a = buffer();
        while (next(&q, a, 0)) if (is(a, L"enabledelayedexpansion")) delayed = 1; else if (is(a, L"disabledelayedexpansion")) delayed = 0;
        drop(a);
    } else if (is(name, L"endlocal")) restore();
    else if (is(name, L"cd") || is(name, L"chdir") || is(name, L"pushd")) {
        W *a = buffer(); const W *r = skip(q); n = 0;
        if (*r == '/' && lower(r[1]) == 'd') r = skip(r + 2);
        for (; *r; ++r) if (*r != '"') a[n++] = *r;
        while (n && blank(a[n - 1])) --n;
        a[n] = 0; level = 0;
        W *old = buffer(); GetCurrentDirectoryW(LINE, old);
        if (!n) say(old), say(L"\r\n");
        else if (!SetCurrentDirectoryW(a)) fail(a, L" is not a folder.");
        else if (is(name, L"pushd")) { struct Pushed *f = take(sizeof *f); f->folder = copy(old), f->next = pushed, pushed = f; }
        drop(a), drop(old);
    } else if (is(name, L"popd")) {
        struct Pushed *f = pushed;
        if (f) SetCurrentDirectoryW(f->folder), pushed = f->next, drop(f->folder), drop(f);
    } else if (is(name, L"md") || is(name, L"mkdir") || is(name, L"rd") || is(name, L"rmdir") || is(name, L"del") || is(name, L"erase") ||
               is(name, L"copy") || is(name, L"move") || is(name, L"ren") || is(name, L"rename") || is(name, L"type")) files(name, q);
    else if (is(name, L"ver")) say(L"\r\nWXE command processor of anyOS\r\n");
    else if (is(name, L"pause")) { W *a = buffer(); say(L"Press Enter to go on . . . "); read_line(a); drop(a); }
    else if (is(name, L"path")) { q = skip(q); if (*q == '=') ++q; if (*q) SetEnvironmentVariableW(L"PATH", *q == ';' ? 0 : q); else { W *a = buffer(); variable(L"PATH", a); say(a), say(L"\r\n"); drop(a); } }
    else if (n == 2 && name[1] == ':') { if (!SetCurrentDirectoryW(name)) fail(name, L" is not a drive."); }
    else if (is(name, L"title") || is(name, L"color") || is(name, L"cls") || is(name, L"verify") || is(name, L"break") || is(name, L"prompt")) {}
    else if (is(name, L"dir") || is(name, L"assoc") || is(name, L"ftype") || is(name, L"mklink") || is(name, L"date") || is(name, L"time") || is(name, L"vol"))
        fail(name, L" is not available.");
    else external(name, q, called);
done:
    drop(own), drop(name);
}

// Grammar. These functions return -1 if a block is still open. Without run
// they only move on.

// Redirections in front of, inside of or behind a command
static int redirect(const W **at, int run) {
    const W *p = *at; U from = 1; int append = 0, in, i;
    if (*p >= '0' && *p <= '2') from = (U)(*p++ - '0');
    else if (*p == '<') from = 0;
    in = *p++ == '<';
    if (!in && *p == '>') append = 1, ++p;
    if (*p == '&' && p[1] >= '0' && p[1] <= '2') {
        if (run) streams[from] = streams[p[1] - '0'];
        *at = p + 2;
        return 1;
    }
    W *name = buffer(), *real; int quoted = 0; U n = 0;
    p = skip(p);
    for (; *p && (quoted || (!separator(*p) && *p != '&' && *p != '|' && *p != ')' && *p != '<' && *p != '>' && *p != '\n')); ++p)
        if (*p == '"') quoted = !quoted;
        else name[n++] = *p;
    name[n] = 0; *at = p; i = 1;
    if (run) {
        real = late(name);
        Security s = {sizeof s, 0, 1};
        H h = CreateFileW(real, in ? 0x80000000u : 0x40000000u, 3, &s, in ? 3 : append ? 4 : 2, 0x80, 0);
        if (h == ~(H)0) fail(real, L" could not be opened."), i = 0;
        else { if (append) SetFilePointer(h, 0, 0, 2); streams[from] = h; }
        drop(real);
    }
    drop(name);
    return i;
}
static int redirects(const W *p) { return *p == '<' || *p == '>' || (*p >= '0' && *p <= '2' && (p[1] == '>' || p[1] == '<')); }
static void close_new(const H *old) {
    H now[3];
    for (U i = 0; i < 3; ++i) now[i] = streams[i], streams[i] = old[i];
    for (U i = 0; i < 3; ++i) {
        int mine = 1;
        for (U k = 0; k < 3; ++k) mine &= now[i] != old[k] && (k >= i || now[i] != now[k]);
        if (mine) CloseHandle(now[i]);
    }
}
static int word_is(const W *p, const W *word) {
    U n = size(word);
    for (U i = 0; i < n; ++i) if (lower(p[i]) != word[i]) return 0;
    return !p[n] || separator(p[n]) || p[n] == '(' || p[n] == '/' || p[n] == '\n' || p[n] == '"';
}
static int condition(const W **at, int run) {
    W *a = buffer(), *b = buffer(), *raw = buffer(); const W *p = *at; int fold = 0, not = 0, r = 0;
    for (;;) {
        p = skip(p);
        if (*p == '/' && lower(p[1]) == 'i') fold = 1, p += 2;
        else if (word_is(p, L"not")) not = !not, p += 3;
        else break;
    }
    U kind = word_is(p, L"exist") ? 5 : word_is(p, L"defined") ? 7 : word_is(p, L"errorlevel") ? 10 : 0;
    p = skip(p + kind);
    // The sides of a comparison end at a blank or at "==".
    for (int side = 0; side < (kind ? 1 : 2); ++side) {
        U n = 0; int quoted = 0;
        p = skip(p);
        for (; *p && *p != '\n' && (quoted || !(blank(*p) || (*p == '=' && p[1] == '='))); ++p) { if (*p == '"') quoted = !quoted; raw[n++] = *p; }
        raw[n] = 0;
        W *value = late(raw);
        add(side ? b : a, 0, value);
        drop(value);
        if (!side && !kind) {
            p = skip(p);
            if (*p == '=' && p[1] == '=') { p += 2; raw[0] = 0; add(raw, 0, L"=="); }
            else { for (n = 0; *p && !blank(*p) && n < 8; ) raw[n++] = *p++; raw[n] = 0; }
            int numbers = 0, x = 0, y = 0; const W *rest = skip(p); W *other = buffer(), *late_other; n = 0; quoted = 0;
            for (; *rest && *rest != '\n' && (quoted || !blank(*rest)); ++rest) { if (*rest == '"') quoted = !quoted; other[n++] = *rest; }
            other[n] = 0; late_other = late(other);
            if (integer(a, &x) && integer(late_other, &y)) numbers = 1;
            int equal = is(raw, L"=="), c = numbers && !equal ? (x > y) - (x < y) : order(a, late_other, fold);
            r = equal || is(raw, L"equ") ? !c : is(raw, L"neq") ? c != 0 : is(raw, L"lss") ? c < 0 : is(raw, L"leq") ? c <= 0
              : is(raw, L"gtr") ? c > 0 : is(raw, L"geq") ? c >= 0 : -1;
            if (r < 0 && run) fail(raw, L" is not a comparison."), stop = script ? LEAVE : QUIT;
            drop(other), drop(late_other);
        }
    }
    if (kind) {
        W *plain = buffer(); U n = 0; int v = 0;
        for (U i = 0; a[i]; ++i) if (a[i] != '"') plain[n++] = a[i];
        if (kind == 7) r = variable(plain, b);
        else if (kind == 10) r = integer(plain, &v) && (int)level >= v;
        else {
            U attributes = GetFileAttributesW(plain); int wild = 0;
            for (U i = 0; i < n; ++i) wild |= plain[i] == '*' || plain[i] == '?';
            r = attributes != BAD;
            if (wild) { Found *f = take(sizeof *f); H h = FindFirstFileW(plain, f); if ((r = h != ~(H)0)) FindClose(h); drop(f); }
        }
        drop(plain);
    }
    *at = p;
    drop(a), drop(b), drop(raw);
    return not ? !r : r;
}
static int unit_of(const W **at, int run, int inside);
static struct { const W *body; W name; int inside; } loop_now;
static U one_round(const W *value, const W *more) {
    (void)more;
    const W *body = loop_now.body; W name = loop_now.name; int inside = loop_now.inside;
    loop_values[name] = copy(value);
    unit_of(&body, 1, inside);
    drop(loop_values[name]); loop_values[name] = 0;
    loop_now.name = name, loop_now.inside = inside;
    return 1;
}
static int for_loop(const W **at, int run, int inside) {
    const W *p = skip(*at); W *list = buffer(), *word = buffer(); W kind = 0; U n = 0; int r = 0, quoted = 0;
    if (*p == '/') { kind = lower(p[1]); for (p += 2; *p && *p != '%'; ++p) {} }
    p = skip(p);
    W name = *p == '%' ? p[1] : 0;
    if (!name || name > 127) goto wrong;
    p = skip(p + 2);
    if (!word_is(p, L"in")) goto wrong;
    p = skip(p + 2);
    if (*p != '(') goto wrong;
    for (++p; *p && (quoted || *p != ')'); ++p) { if (*p == '"') quoted = !quoted; list[n++] = *p == '\n' ? ' ' : *p; }
    list[n] = 0;
    if (!*p) { r = -1; goto done; }
    p = skip(p + 1);
    if (!word_is(p, L"do")) goto wrong;
    p = skip(p + 2);
    const W *body = p;
    r = unit_of(&p, 0, inside);
    if (r < 0 || !run) goto done;
    if (kind && kind != 'l' && kind != 'd') { fail(L"for /", kind == 'f' ? L"f is not available." : L"r is not available."); stop = script ? LEAVE : QUIT; goto done; }
    W *values = late(list); const W *q = values;
    loop_now.name = name, loop_now.inside = inside;
    if (kind == 'l') {
        int v[3] = {0, 0, 0};
        for (U i = 0; i < 3; ++i) if (next(&q, word, 0)) integer(word, &v[i]);
        for (int i = v[0]; !stop && (v[1] >= 0 ? i <= v[2] : i >= v[2]); i += v[1]) { number((U)i, word); loop_now.body = body; one_round(word, 0); }
    } else while (!stop && next(&q, word, 1)) {
        int wild = 0;
        for (U i = 0; word[i]; ++i) wild |= word[i] == '*' || word[i] == '?';
        loop_now.body = body;
        if (wild) { W *plain = buffer(); n = 0; for (U i = 0; word[i]; ++i) if (word[i] != '"') plain[n++] = word[i]; each(plain, kind == 'd', one_round, 0); drop(plain); }
        else one_round(word, 0);
    }
    drop(values);
    goto done;
wrong:
    if (run) fail(L"for: ", L"the command is not valid."), stop = script ? LEAVE : QUIT;
    while (*p && *p != '\n') ++p;
done:
    *at = p;
    drop(list), drop(word);
    return r;
}
static const W *command_start(const W *p) {
    while (blank(*p) || *p == '@') ++p;
    return p;
}

// A block, "if", "for" or a plain command
static int unit_of(const W **at, int run, int inside) {
    const W *p = *at; H old[3] = {streams[0], streams[1], streams[2]}; int r = 0, ok = 1;
    p = command_start(p);
    if (*p == '(') {
        const W *body = ++p;
        r = line(&p, 0, 1);
        if (r >= 0 && *p != ')') r = -1;
        if (r >= 0) {
            for (p = skip(p + 1); redirects(p); p = skip(p)) ok &= redirect(&p, run);
            if (run && ok) line(&body, 1, 1);
        }
    } else if (word_is(p, L"if")) {
        p += 2;
        int yes = condition(&p, run);
        r = unit_of(&p, run && yes == 1 && !stop, inside);
        const W *q = p;
        while (blank(*q)) ++q;
        if (r >= 0 && word_is(q, L"else")) { p = q + 4; r = unit_of(&p, run && !yes && !stop, inside); }
    } else if (word_is(p, L"for")) {
        p += 3;
        r = for_loop(&p, run, inside);
    } else {
        W *text = buffer(); U n = 0; int quoted = 0;
        int remark = word_is(p, L"rem") || *p == ':';
        while (*p && *p != '\n' && n < LINE - 2) {
            if (*p == '"') quoted = !quoted;
            if (!quoted && !remark) {
                if (*p == '^') { if (*++p && *p != '\n') text[n++] = *p++; continue; }
                if (*p == '&' || *p == '|' || (inside && *p == ')')) break;
                if (*p == '<' || *p == '>' || (redirects(p) && (!n || blank(text[n - 1])))) { ok &= redirect(&p, run); continue; }
            }
            text[n++] = *p++;
        }
        text[n] = 0;
        if (run && ok && !stop) command(text, 0), check_interrupt();
        drop(text);
    }
    if (run) close_new(old);
    *at = p;
    return r;
}
// Commands with & && || and line ends between them
static int line(const W **at, int run, int inside) {
    const W *p = *at; int r, go = 1;
    for (;;) {
        while (blank(*p) || *p == '\n' || (*p == '&' && p[1] != '&')) ++p;
        if (!*p || (inside && *p == ')')) break;
        const W *before = p;
        int execute = run && go && !stop;
        r = unit_of(&p, execute, inside);
        // An empty goto ends batch input. Only the already expanded
        // chain after the outer group can continue, not a loop body.
        if (execute && stop == NO_LABEL && !inside && *command_start(before) == '(') stop = ON;
        if (r < 0) { *at = p; return r; }
        p = skip(p);
        if (*p == '&' && p[1] == '&') p += 2, go = go && !level;
        else if (*p == '|' && p[1] == '|') p += 2, go = go ? level != 0 : 1;
        else if (*p == '|') {
            if (run && go) fail(L"|", L" is not available."), stop = script ? LEAVE : QUIT;
            ++p;
        } else {
            go = 1;
            if (p == before) ++p; // a stray sign such as ")"
        }
    }
    *at = p;
    return inside && !*p ? -1 : 0;
}

static void direct(const W *text) {
    W *own = percent(text, text + size(text)); const W *p = own;
    if (line(&p, 1, 0) < 0) fail(L"", L"A closing parenthesis is missing.");
    drop(own);
}
void CALL mainCRTStartup(void) {
    const W *p = GetCommandLineW(); int quoted = 0, once = 0, stay = 0, strict = 0;
    for (U i = 0; i < 3; ++i) streams[i] = GetStdHandle((U)-10 - i);
    SetConsoleCtrlHandler(on_event, 1);
    for (; *p && (quoted || !blank(*p)); ++p) if (*p == '"') quoted = !quoted;
    for (p = skip(p); *p == '/' && !once && !stay; p = skip(p)) {
        W c = lower(p[1]);
        if (c == 'c' || c == 'r') once = 1;
        else if (c == 'k') stay = 1;
        else if (c == 'q') echo = 0;
        else if (c == 's') strict = 1;
        else if (c == 'v' && !(p[2] == ':' && lower(p[3]) == 'o' && lower(p[4]) == 'f')) delayed = 1;
        p += 2;
        if (*p == ':') while (*p && !blank(*p)) ++p;
    }
    if (*p && (once || stay)) {
        W *text = copy(p); U n = size(text), quotes = 0, last = 0; int special = 0;
        for (U i = 0; i < n; ++i) {
            W c = text[i];
            if (c == '"') ++quotes, last = i;
            special |= c == '&' || c == '<' || c == '>' || c == '(' || c == ')' || c == '@' || c == '^' || c == '|';
        }
        const W *run = text;
        if (*text == '"') {
            int keep = !strict && quotes == 2 && !special;
            if (keep) { W *name = buffer(), *path = buffer(); const W *q = text; next(&q, name, 0); keep = find(name, path); drop(name), drop(path); }
            // The outer quotes only hold the command together.
            if (!keep) { for (U i = last; quotes > 1 && i < n; ++i) text[i] = text[i + 1]; ++run; }
        }
        direct(run);
        drop(text);
    }
    if (!once) {
        W *text = buffer(), *folder = buffer();
        while (stop != QUIT || cancelled) {
            stop = ON, cancelled = 0;
            GetCurrentDirectoryW(LINE, folder);
            say(folder), say(L">");
            if (!read_line(text)) break;
            if (interrupted) say(L"\r\n");
            interrupted = 0;
            direct(text);
        }
    }
    ExitProcess(cancelled ? INTERRUPTED : level);
}
