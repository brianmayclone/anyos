// SPDX-License-Identifier: MIT
// regsvr32.exe for both widths: calls the registration function of a library.
// Exit codes as in Windows: 1 command line, 2 OLE, 3 library not loaded,
// 4 function missing, 5 function failed.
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
API W *CALL GetCommandLineW(void) NAME(GetCommandLineW);
API __declspec(noreturn) void CALL ExitProcess(U) NAME(ExitProcess);
API H CALL LoadLibraryExW(const W *, H, U) NAME(LoadLibraryExW);
API void *CALL GetProcAddress(H, const char *) NAME(GetProcAddress);
API U CALL GetLastError(void) NAME(GetLastError);
API int CALL CloseHandle(H) NAME(CloseHandle);
API U CALL OleInitialize(void *) NAME(OleInitialize);
API void CALL OleUninitialize(void) NAME(OleUninitialize);
API int CALL MessageBoxW(H, const W *, const W *, U) NAME(MessageBoxW);
#ifndef _M_IX86
API int CALL CreateProcessW(const W *, W *, void *, void *, int, U, void *, const W *, void *, void *);
API U CALL WaitForSingleObject(H, U);
API int CALL GetExitCodeProcess(H, U *);
#endif

enum { BAD_COMMAND = 1, NO_OLE, NOT_LOADED, NO_FUNCTION, FAILED };
static W file[1024], options[1024], text[1400];
static U length;
static int silent;

static void add(const W *s) {
    while (*s && length + 1 < sizeof text / sizeof *text) text[length++] = *s++;
    text[length] = 0;
}
static void add_code(U code) {
    // No initializer: clang 18 would copy it with memcpy, which is not linked.
    W digits[11];
    digits[0] = '0', digits[1] = 'x', digits[10] = 0;
    for (int i = 9; i > 1; --i, code >>= 4) digits[i] = L"0123456789ABCDEF"[code & 15];
    add(digits);
}
static __declspec(noreturn) void end(U status, const W *before, const W *after, U code) {
    if (!silent) {
        add(before), add(file), add(after);
        if (status) add(L" ("), add_code(code), add(L")");
        MessageBoxW(0, text, L"RegSvr32", status ? 0x10 : 0x40);
    }
    ExitProcess(status);
}
// One argument without its quotes. Returns 0 at the end of the line.
static int argument(const W **at, W *out, U cap) {
    const W *p = *at;
    while (*p == ' ' || *p == '\t') ++p;
    if (!*p) return 0;
    U n = 0;
    for (int quoted = 0; *p && (quoted || (*p != ' ' && *p != '\t')); ++p) {
        if (*p == '"') quoted = !quoted;
        else if (n + 1 < cap) out[n++] = *p;
        else ExitProcess(BAD_COMMAND);
    }
    out[n] = 0;
    *at = p;
    return 1;
}

static void call(H library, const char *name, const W *label, int with_options, int install) {
    void *function = GetProcAddress(library, name);
    if (!function) {
        add(label);
        end(NO_FUNCTION, L" was not found in ", L".", GetLastError());
    }
    U result = with_options ? ((U(CALL *)(int, const W *))function)(install, options) : ((U(CALL *)(void))function)();
    if (result >> 31) {
        add(label);
        end(FAILED, L" failed in ", L".", result);
    }
}

void mainCRTStartup(void) {
    const W *line = GetCommandLineW();
    W word[1024];
    int remove = 0, install = 0, skip = 0;
    argument(&line, word, 1024);
    while (argument(&line, word, 1024)) {
        if (word[0] != '/' && word[0] != '-') {
            U i = 0;
            if (file[0]) end(BAD_COMMAND, L"Only one library at a time: ", L"", 87);
            do file[i] = word[i]; while (word[i++]);
            continue;
        }
        W option = word[1] | 32;
        if (option == 'i' && (!word[2] || word[2] == ':')) {
            install = 1;
            for (U i = 0; word[2] && (options[i] = word[i + 3]); ++i) {}
        } else if (word[1] && word[2]) end(BAD_COMMAND, L"Unknown option: ", word, 87);
        else if (option == 'u') remove = 1;
        else if (option == 's') silent = 1;
        else if (option == 'n') skip = 1;
        else if (option != 'e' && option != 'c') end(BAD_COMMAND, L"Unknown option: ", word, 87);
    }
    if (!file[0] || (skip && !install)) end(BAD_COMMAND, L"Use: regsvr32 [/u] [/s] [/n] [/i[:text]] library", L"", 87);
    U status = OleInitialize(0);
    if (status >> 31) end(NO_OLE, L"OLE did not start for ", L".", status);
    H library = LoadLibraryExW(file, 0, 8); // LOAD_WITH_ALTERED_SEARCH_PATH
    if (!library) {
        U error = GetLastError();
#ifndef _M_IX86
        // A 32-bit library belongs to the 32-bit program.
        if (error == 193) {
            static const W other[] = L"C:\\Windows\\SysWOW64\\regsvr32.exe";
            U startup[26] = {sizeof startup};
            H process[3] = {0};
            if (CreateProcessW(other, GetCommandLineW(), 0, 0, 0, 0, 0, 0, startup, process)) {
                WaitForSingleObject(process[0], ~0u);
                GetExitCodeProcess(process[0], &status);
                ExitProcess(status);
            }
        }
#endif
        end(NOT_LOADED, L"Could not load ", L".", error);
    }
    if (remove) {
        if (install) call(library, "DllInstall", L"DllInstall", 1, 0);
        if (!skip) call(library, "DllUnregisterServer", L"DllUnregisterServer", 0, 0);
    } else {
        if (!skip) call(library, "DllRegisterServer", L"DllRegisterServer", 0, 0);
        if (install) call(library, "DllInstall", L"DllInstall", 1, 1);
    }
    OleUninitialize();
    end(0, remove ? L"Unregistered: " : L"Registered: ", L"", 0);
}
