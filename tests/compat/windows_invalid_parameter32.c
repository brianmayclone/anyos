// SPDX-License-Identifier: MIT
// PE32 CRT runtime contract. The regular probe exits with zero or the line
// of the failed check. The three fatal probes must exit with 0xc0000417.
// Only invalidend32.exe may print "INVALID handler", exactly once.
typedef unsigned U;
typedef unsigned short W;
typedef void (__cdecl *Handler)(const W *, const W *, const W *, U, U);
typedef Handler (__cdecl *Setter)(Handler);
typedef Handler (__cdecl *Getter)(void);
typedef void (__cdecl *NoInfo)(void);
#define CRT __declspec(dllimport)
#define SYS __declspec(dllimport) __stdcall
CRT Handler __cdecl _set_invalid_parameter_handler(Handler);
CRT Handler __cdecl _get_invalid_parameter_handler(void);
CRT Handler __cdecl _set_thread_local_invalid_parameter_handler(Handler);
CRT Handler __cdecl _get_thread_local_invalid_parameter_handler(void);
CRT void __cdecl _invalid_parameter(const W *, const W *, const W *, U, U);
CRT void __cdecl _invalid_parameter_noinfo(void);
CRT void __cdecl _invalid_parameter_noinfo_noreturn(void);
CRT void __cdecl _invoke_watson(const W *, const W *, const W *, U, U);
SYS void ExitProcess(U);
SYS U LoadLibraryA(const char *);
SYS void *GetProcAddress(U, const char *);
SYS U CreateThread(void *, U, U (__stdcall *)(void *), void *, U, U *);
SYS U WaitForSingleObject(U, U);
SYS int GetExitCodeThread(U, U *);
SYS int CloseHandle(U);
SYS U GetStdHandle(U);
SYS int WriteFile(U, const char *, U, U *, void *);
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)

#if FATAL
#if FATAL != 3
static void __cdecl marker(const W *e, const W *fn, const W *file, U line, U reserved) {
    static const char message[] = "INVALID handler\n";
    U done;
    CHECK(WriteFile(GetStdHandle((U)-11), message, sizeof message - 1, &done, 0) && done == sizeof message - 1);
    CHECK(!e && !fn && !file && !line && !reserved);
}
#endif
void mainCRTStartup(void) {
#if FATAL != 3
    CHECK(!_set_invalid_parameter_handler(marker));
#endif
#if FATAL == 1
    _invalid_parameter_noinfo_noreturn();
#elif FATAL == 2
    _invoke_watson(L"expr", L"func", L"file", 123, 0);
#else
    _invalid_parameter_noinfo();
#endif
    ExitProcess(201); // returning is an error
}
#else
static const W expression[] = L"count > 0", function[] = L"process", file_name[] = L"data.c";
static volatile U global_calls, local_calls, worker_calls;
static void __cdecl global(const W *e, const W *fn, const W *file, U line, U reserved) {
    CHECK(e == expression && fn == function && file == file_name);
    CHECK(line == 0x12345678 && reserved == 0x89abcdef);
    ++global_calls;
}
static void __cdecl local(const W *e, const W *fn, const W *file, U line, U reserved) {
    CHECK(!e && !fn && !file && !line && !reserved);
    ++local_calls;
}
static void __cdecl other(const W *e, const W *fn, const W *file, U line, U reserved) {
    CHECK(!e && !fn && !file && !line && !reserved);
    ++worker_calls;
}
static void dispatch(void) {
    _invalid_parameter(expression, function, file_name, 0x12345678, 0x89abcdef);
}
static U __stdcall worker(void *arg) {
    (void)arg;
    CHECK(_get_invalid_parameter_handler() == global);
    CHECK(!_get_thread_local_invalid_parameter_handler());
    dispatch();
    CHECK(global_calls == 2 && !_set_thread_local_invalid_parameter_handler(other));
    _invalid_parameter_noinfo();
    CHECK(worker_calls == 1 && local_calls == 1);
    CHECK(_set_thread_local_invalid_parameter_handler(0) == other);
    CHECK(!_get_thread_local_invalid_parameter_handler());
    dispatch();
    CHECK(global_calls == 3);
    return 37;
}
void mainCRTStartup(void) {
    CHECK(!LoadLibraryA("api-ms-win-crt-runtime-l1-1-99.dll"));
    U h = LoadLibraryA("api-ms-win-crt-runtime-l1-1-0.dll");
    CHECK(h);
    Setter set = (Setter)GetProcAddress(h, "_set_invalid_parameter_handler");
    Getter get = (Getter)GetProcAddress(h, "_get_invalid_parameter_handler");
    Setter set_local = (Setter)GetProcAddress(h, "_set_thread_local_invalid_parameter_handler");
    Getter get_local = (Getter)GetProcAddress(h, "_get_thread_local_invalid_parameter_handler");
    NoInfo noinfo = (NoInfo)GetProcAddress(h, "_invalid_parameter_noinfo");
    CHECK(set && get && set_local && get_local && noinfo);
    CHECK(GetProcAddress(h, "_invalid_parameter"));
    CHECK(GetProcAddress(h, "_invalid_parameter_noinfo_noreturn"));
    CHECK(GetProcAddress(h, "_invoke_watson"));
    CHECK(!GetProcAddress(h, "_invalid_parameter_noinfo_extra"));

    // Alternate calls through the import table and through resolved addresses.
    CHECK(!get() && !get_local());
    CHECK(!set(other) && _get_invalid_parameter_handler() == other);
    CHECK(_set_invalid_parameter_handler(global) == other && get() == global);
    dispatch();
    CHECK(global_calls == 1);
    CHECK(!set_local(other) && _get_thread_local_invalid_parameter_handler() == other);
    CHECK(_set_thread_local_invalid_parameter_handler(local) == other && get_local() == local);
    noinfo();
    CHECK(local_calls == 1 && !worker_calls && global_calls == 1);
    U thread = CreateThread(0, 0, worker, 0, 0, 0), code;
    CHECK(thread && !WaitForSingleObject(thread, 5000));
    CHECK(GetExitCodeThread(thread, &code) && code == 37 && CloseHandle(thread));
    CHECK(get_local() == local && get() == global);
    _invalid_parameter_noinfo();
    CHECK(local_calls == 2 && worker_calls == 1 && global_calls == 3);
    CHECK(set_local(0) == local && !_get_thread_local_invalid_parameter_handler());
    dispatch();
    CHECK(global_calls == 4 && local_calls == 2 && worker_calls == 1);
    CHECK(set(0) == global && !_get_invalid_parameter_handler());
    CHECK(!_set_invalid_parameter_handler(0) && !_set_thread_local_invalid_parameter_handler(0));
    ExitProcess(0);
}
#endif
