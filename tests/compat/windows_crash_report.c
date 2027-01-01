// SPDX-License-Identifier: MIT
// What a crash reporter does with dbghelp.dll: a dump, names and the frames of
// the stack. Beside a dbghelp.dll of Microsoft it also tests the functions of
// kernel32.dll and msvcrt.dll that one needs. Status 0 is success.
// Our own dbghelp.dll gives 9: no dump and no frames in 64 bit yet, see #3123.
// Built by build-pe-crash-report.sh.
typedef unsigned U; typedef unsigned short W; typedef unsigned long long Q; typedef void *P;
#define API __declspec(dllimport)
API P LoadLibraryA(const char *); API P GetModuleHandleA(const char *); API P GetProcAddress(P, const char *); API U GetModuleFileNameA(P, char *, U); API P GetCurrentProcess(void);
API P GetCurrentThread(void); API U GetCurrentProcessId(void); API U GetLastError(void); API P CreateFileA(const char *, U, U, P, U, U, P);
API U GetFileSize(P, P); API void RtlCaptureContext(P); API void ExitProcess(U); API void Sleep(U); API void SetLastError(U);
API int printf(const char *, ...); API int fflush(P);
#define say(...) (printf(__VA_ARGS__), fflush(0))
int _fltused;
__declspec(noinline) __declspec(dllexport) void marked(void) { Sleep(0); }
#define F(n) P p##n = GetProcAddress(h, #n); say(#n " %s\n", p##n ? "there" : "MISSING")
// A large frame: the compiler calls __chkstk of kernel32.dll.
__declspec(noinline) int deep(int n) {
    volatile char room[70000];
    for (int i = 0; i < 70000; i += 1000) room[i] = (char)(i / 1000 + n);
    return room[69000] - (char)n == 69 && (!n || deep(n - 1));
}
__declspec(noinline) int runtime(void) {
    P m = LoadLibraryA("msvcrt.dll"); Q e[3] = {0}, c[3] = {0}; const char *text = "told", *s;
#define M(name, type) ((type)GetProcAddress(m, name))
    int letter = M("iswprint", int (*)(W))('a'), bell = M("iswprint", int (*)(W))(7), lead = M("_ismbblead", int (*)(U))('a');
    if (!letter || bell || lead) return 1;
    M("??0exception@@QEAA@AEBQEBDH@Z", P (*)(P, const char **, int))(e, &text, 1);
    M("??0exception@@QEAA@AEBV0@@Z", P (*)(P, P))(c, e);
    s = M("?what@exception@@UEBAPEBDXZ", const char *(*)(P))(c);
    if (s != text || !c[0]) return 2;
    M("??1exception@@UEAA@XZ", void (*)(P))(c);
    M("??0exception@@QEAA@AEBQEBD@Z", P (*)(P, const char **))(c, &text);
    s = ((const char *(*)(P))(*(P **)c)[1])(c); // through its table
    if (s == text || s[0] != 't' || s[4]) return 3;
    M("??1exception@@UEAA@XZ", void (*)(P))(c);
    Q t = 86400; W *w = M("_wctime", W *(*)(Q *))(&t);
    if (!w || w[24] != 10 || w[25] || w[20] != '1' || w[21] != '9' || w[22] != '7' || w[23] != '0') return 4;
    char out[4]; s = M("__unDName", char *(*)(char *, const char *, int, P, P, W))(out, "abcdef", 4, 0, 0, 0);
    if (s != out || out[2] != 'c' || out[3]) return 5;
    // The list of modules: the program comes first, with its address and name.
    P nt = LoadLibraryA("ntdll.dll"), b = ((P (*)(U, int))GetProcAddress(nt, "RtlCreateQueryDebugBuffer"))(0, 0);
    if (!b || ((int (*)(Q, U, P))GetProcAddress(nt, "RtlQueryProcessDebugInformation"))(GetCurrentProcessId(), 1, b)) return 6;
    unsigned char *all = *(unsigned char **)((char *)b + 0x60), *first = all + 8;
    if (*(U *)all < 3 || *(P *)(first + 16) != GetModuleHandleA(0) || first[40] != 'C' || first[39 + *(W *)(first + 38)] != '\\') return 7;
    return ((int (*)(P))GetProcAddress(nt, "RtlDestroyQueryDebugBuffer"))(b) ? 8 : 0;
}
__declspec(noinline) int work(void) {
    int r = runtime(), stack = deep(5); say("runtime %d stack %d\n", r, stack);
    if (r || !stack) return 128 + r;
    P h = LoadLibraryA("dbghelp.dll"); static char path[260]; int bad = 0, n = 0, ok;
    GetModuleFileNameA(h, path, 260); say("%s\n", path);
    F(SymInitialize); F(SymSetOptions); F(SymFromAddr); F(StackWalk64); F(SymFunctionTableAccess64); F(SymGetModuleBase64); F(MiniDumpWriteDump); F(UnDecorateSymbolName);
    P p = GetCurrentProcess();
    P f = CreateFileA("crash.dmp", 0xc0000000, 0, 0, 2, 0, 0); SetLastError(0);
    ok = ((int (*)(P, U, P, U, P, P, P))pMiniDumpWriteDump)(p, GetCurrentProcessId(), f, 0, 0, 0, 0);
    U e = GetLastError(); say("dump %d error %x size %u\n", ok, e, GetFileSize(f, 0)); bad |= !ok;
    if (!pSymInitialize) return 64;
    ((U (*)(U))pSymSetOptions)(6);
    ok = ((int (*)(P, P, int))pSymInitialize)(p, 0, 1); say("init %d %x\n", ok, GetLastError()); bad |= !ok << 1;
    static __declspec(align(16)) unsigned char s[512], c[1232], k[512]; Q d = 0;
    *(U *)s = 88; *(U *)(s + 80) = 255;
    ok = ((int (*)(P, Q, Q *, P))pSymFromAddr)(p, (Q)marked, &d, s); say("name %d %s %x\n", ok, s + 84, GetLastError()); bad |= !ok << 2;
    RtlCaptureContext(c);
    *(Q *)k = *(Q *)(c + 0xf8); *(Q *)(k + 32) = *(Q *)(c + 0xa0); *(Q *)(k + 48) = *(Q *)(c + 0x98); k[12] = k[44] = k[60] = 3;
    while (n < 20 && ((int (*)(U, P, P, P, P, P, P, P, P))pStackWalk64)(0x8664, p, GetCurrentThread(), k, c, 0, pSymFunctionTableAccess64, pSymGetModuleBase64, 0) && *(Q *)k) ++n;
    say("frames %d\n", n); bad |= (n < 2) << 3;
    static char u[128]; ok = ((U (*)(const char *, char *, U, U))pUnDecorateSymbolName)("?foo@@YAHH@Z", u, 128, 0); say("undecorated %d %s\n", ok, u);
    say("bad %d\n", bad); return bad;
}
void mainCRTStartup(void) { ExitProcess(work()); }
