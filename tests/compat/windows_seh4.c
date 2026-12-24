// SPDX-License-Identifier: MIT
// What MSVC links into every x86 program for SEH4: the security cookie and
// the local handler that passes it to the C runtime. Also the names of the
// old msvcrt.dll next to it. Linked with windows_seh3.c.
typedef unsigned u32;
typedef unsigned short W;
u32 __security_cookie = 0xbb40e64e;
__declspec(dllimport) __declspec(noreturn) void __stdcall ExitProcess(u32);
__declspec(dllimport) int __cdecl _except_handler4_common(u32 *, void(__fastcall *)(u32), void *, void *, void *, void *);
__declspec(dllimport) int __cdecl _vsnwprintf(W *, u32, const W *, __builtin_va_list);
__declspec(dllimport) W *__cdecl _itow(int, W *, int);
__declspec(dllimport) const W *__cdecl wcsstr(const W *, const W *);
__declspec(dllimport) int __stdcall I_RpcMapWin32Status(u32);
__declspec(dllimport) void __cdecl __set_app_type(int);
__declspec(dllimport) int __cdecl __getmainargs(int *, char ***, char ***, int, const int *);
__declspec(dllimport) extern char *_acmdln;
static u32 checks;
void __fastcall __security_check_cookie(u32 value) {
    if (value != __security_cookie) ExitProcess(20);
    ++checks;
}
int __cdecl _except_handler4(void *record, void *frame, void *context, void *dispatcher) {
    return _except_handler4_common(&__security_cookie, __security_check_cookie, record, frame, context, dispatcher);
}
static int print(W *out, u32 size, const W *format, ...) {
    __builtin_va_list args;
    __builtin_va_start(args, format);
    int n = _vsnwprintf(out, size, format, args);
    __builtin_va_end(args);
    return n;
}
void more(void) {
    W text[16];
    int argc = 0, start = 0;
    char **argv = 0, **env = 0;
    __set_app_type(1);
    if (!_acmdln || !*_acmdln) ExitProcess(29);
    if (__getmainargs(&argc, &argv, &env, 0, &start) || argc != 1 || !argv || !argv[0] || argv[1] || !env) ExitProcess(30);
    if (!checks) ExitProcess(21);
    if (print(text, 16, L"%s-%d", L"ab", -7) != 5 || text[0] != 'a' || text[4] != '7' || text[5]) ExitProcess(22);
    text[3] = '#';
    if (print(text, 3, L"%s", L"xyz") != 3 || text[2] != 'z' || text[3] != '#') ExitProcess(23); // no terminator
    if (print(text, 3, L"%s", L"long") != -1) ExitProcess(24);
    if (_itow(-255, text, 10) != text || text[0] != '-' || text[3] != '5' || text[4]) ExitProcess(25);
    if (_itow(-1, text, 16)[7] != 'f' || text[8]) ExitProcess(26);
    static const W hay[] = L"aabaac";
    if (wcsstr(hay, L"aac") != hay + 3 || wcsstr(hay, L"") != hay || wcsstr(hay, L"aad")) ExitProcess(27);
    if (I_RpcMapWin32Status(5) != (int)0xc0000022 || I_RpcMapWin32Status(0)) ExitProcess(28);
}
