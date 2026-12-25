// SPDX-License-Identifier: MIT
// A program debugs a copy of itself through the Win32 debugging interface:
// events of the start, a breakpoint that is written into its code, one single
// step, exceptions of first and second chance, threads, libraries, output,
// attaching, detaching and the end. Exit code 0, or the number of the check.
#include "windows_debug_api.h"

// The compiler clears large structures with it.
void *memset(void *out, int value, size_t bytes) {
    for (volatile char *p = out; bytes--;) *p++ = (char)value;
    return out;
}

static int contains(const wchar_t *text, const wchar_t *part) {
    for (; *text; ++text) {
        int i = 0;
        while (part[i] && (text[i] | 32) == (part[i] | 32)) ++i;
        if (!part[i]) return 1;
    }
    return 0;
}

static volatile LONG hits;
__declspec(noinline) int target(int value) { return value * 3 + hits; }
static DWORD WINAPI worker(void *arg) { return (DWORD)(ULONG_PTR)arg + 1; }
static LONG CALLBACK handler(EXCEPTION_POINTERS *info) {
    if (info->ExceptionRecord->ExceptionCode != 0xe0001234) return EXCEPTION_CONTINUE_SEARCH;
    ++hits;
    return EXCEPTION_CONTINUE_EXECUTION;
}

static int debuggee(void) {
    if (!IsDebuggerPresent()) return 101;
    BOOL present = FALSE;
    if (!CheckRemoteDebuggerPresent(GetCurrentProcess(), &present) || !present) return 102;
    OutputDebugStringA("ready");
    // The debugger breaks here and changes the argument from 5 to 7.
    if (target(5) != 21) return 103;
    ULONG_PTR arguments[2] = {11, 22};
    RaiseException(0xe0001234, 0, 2, arguments); // left to the program
    if (hits != 1) return 104;
    RaiseException(0xe0005678, 0, 0, NULL); // dealt with by the debugger
    HANDLE thread = CreateThread(NULL, 0, worker, (void *)41, 0, NULL);
    DWORD code = 0;
    if (!thread || WaitForSingleObject(thread, 10000) || !GetExitCodeThread(thread, &code) || code != 42) return 105;
    CloseHandle(thread);
    if (!LoadLibraryW(L"version.dll")) return 106;
    DebugBreak();
    return 77;
}

static int waiting(void) {
    // Until the debugger has come and gone again
    for (int i = 0; i < 1000 && !IsDebuggerPresent(); ++i) Sleep(10);
    if (!IsDebuggerPresent()) return 111;
    for (int i = 0; i < 1000 && IsDebuggerPresent(); ++i) Sleep(10);
    return IsDebuggerPresent() ? 112 : 78;
}

#define CHECK(n, x) do { if (!(x)) { printf("DBG check %d failed, error %u\n", n, GetLastError()); return n; } } while (0)

static BOOL start(const wchar_t *mode, DWORD flags, PROCESS_INFORMATION *made) {
    wchar_t path[MAX_PATH], line[MAX_PATH + 32];
    STARTUPINFOW startup = {.cb = sizeof startup};
    GetModuleFileNameW(NULL, path, MAX_PATH);
    wcscpy(line, L"\"");
    wcscat(line, path);
    wcscat(line, L"\" ");
    wcscat(line, mode);
    return CreateProcessW(path, line, NULL, NULL, FALSE, flags, NULL, NULL, &startup, made);
}

static int launch(void) {
    PROCESS_INFORMATION made;
    CHECK(1, start(L"debuggee", DEBUG_ONLY_THIS_PROCESS, &made));
    HANDLE process = NULL, thread = NULL;
    BYTE *at = (BYTE *)target;
    BYTE saved = 0, int3 = 0xcc;
    int libraries = 0, ntdll = 0, breaks = 0, steps = 0, threads = 0, ends = 0, first = 0, own = 0, text = 0;
    DWORD worker_id = 0;
    for (;;) {
        DEBUG_EVENT e;
        DWORD status = DBG_CONTINUE;
        CHECK(2, WaitForDebugEvent(&e, 20000));
        CHECK(3, e.dwProcessId == made.dwProcessId);
        if (e.dwDebugEventCode == CREATE_PROCESS_DEBUG_EVENT) {
            CREATE_PROCESS_DEBUG_INFO *i = &e.u.CreateProcessInfo;
            CHECK(4, i->hProcess && i->hThread && i->hFile && i->lpThreadLocalBase);
            CHECK(5, i->lpBaseOfImage == (void *)GetModuleHandleW(NULL) && i->lpStartAddress);
            process = i->hProcess, thread = i->hThread;
            CloseHandle(i->hFile);
        } else if (e.dwDebugEventCode == LOAD_DLL_DEBUG_EVENT) {
            wchar_t name[MAX_PATH] = L"";
            HANDLE file = e.u.LoadDll.hFile;
            CHECK(6, file && e.u.LoadDll.lpBaseOfDll);
            CHECK(7, GetFinalPathNameByHandleW(file, name, MAX_PATH, 0));
            ++libraries;
            ntdll |= contains(name, L"ntdll.dll");
            CloseHandle(file);
        } else if (e.dwDebugEventCode == CREATE_THREAD_DEBUG_EVENT) {
            CONTEXT c = {.ContextFlags = CONTEXT_CONTROL};
            CHECK(8, e.u.CreateThread.hThread && e.u.CreateThread.lpThreadLocalBase);
            CHECK(9, e.u.CreateThread.lpStartAddress == worker);
            printf("DBG new thread context %d\n", GetThreadContext(e.u.CreateThread.hThread, &c));
            worker_id = e.dwThreadId, ++threads;
        } else if (e.dwDebugEventCode == EXIT_THREAD_DEBUG_EVENT) {
            CHECK(10, e.dwThreadId == worker_id && e.u.ExitThread.dwExitCode == 42);
            ++ends;
        } else if (e.dwDebugEventCode == OUTPUT_DEBUG_STRING_EVENT) {
            char read[16] = "";
            CHECK(11, e.u.DebugString.nDebugStringLength == 6 && !e.u.DebugString.fUnicode);
            CHECK(12, ReadProcessMemory(process, e.u.DebugString.lpDebugStringData, read, 6, NULL));
            CHECK(13, !strcmp(read, "ready"));
            ++text;
        } else if (e.dwDebugEventCode == EXCEPTION_DEBUG_EVENT) {
            EXCEPTION_RECORD *r = &e.u.Exception.ExceptionRecord;
            CONTEXT c = {.ContextFlags = CONTEXT_REGISTERS};
            CHECK(14, e.u.Exception.dwFirstChance);
            if (r->ExceptionCode == EXCEPTION_BREAKPOINT && !breaks) {
                // The one that every debugger sees first
                CHECK(15, libraries && ntdll);
                CHECK(16, ReadProcessMemory(process, at, &saved, 1, NULL) && saved == *at);
                CHECK(17, WriteProcessMemory(process, at, &int3, 1, NULL) && FlushInstructionCache(process, at, 1));
                CHECK(18, *at == saved);
                ++breaks;
            } else if (r->ExceptionCode == EXCEPTION_BREAKPOINT && breaks == 1) {
                CHECK(19, r->ExceptionAddress == at && GetThreadContext(thread, &c));
                CHECK(20, c.Rip == (DWORD64)at + 1 && c.Rcx == 5);
                CHECK(21, WriteProcessMemory(process, at, &saved, 1, NULL) && FlushInstructionCache(process, at, 1));
                c.Rip = (DWORD64)at, c.Rcx = 7, c.EFlags |= 0x100;
                CHECK(22, SetThreadContext(thread, &c));
                ++breaks;
            } else if (r->ExceptionCode == EXCEPTION_SINGLE_STEP) {
                CHECK(23, breaks == 2 && !steps && GetThreadContext(thread, &c));
                CHECK(24, c.Rip > (DWORD64)at && c.Rip < (DWORD64)at + 16 && !(c.EFlags & 0x100));
                ++steps;
            } else if (r->ExceptionCode == 0xe0001234) {
                CHECK(25, r->NumberParameters == 2 && r->ExceptionInformation[1] == 22);
                status = DBG_EXCEPTION_NOT_HANDLED, ++first;
            } else if (r->ExceptionCode == 0xe0005678) {
                ++own;
            } else {
                CHECK(26, r->ExceptionCode == EXCEPTION_BREAKPOINT && breaks == 2 && SuspendThread(thread) == 0 &&
                          ResumeThread(thread) == 1);
                ++breaks;
            }
        } else if (e.dwDebugEventCode == EXIT_PROCESS_DEBUG_EVENT) {
            printf("DBG end %u\n", e.u.ExitProcess.dwExitCode);
            CHECK(27, e.u.ExitProcess.dwExitCode == 77);
            CHECK(28, ContinueDebugEvent(e.dwProcessId, e.dwThreadId, DBG_CONTINUE));
            break;
        }
        CHECK(29, !ContinueDebugEvent(e.dwProcessId, e.dwThreadId + 99, status));
        CHECK(30, ContinueDebugEvent(e.dwProcessId, e.dwThreadId, status));
    }
    CHECK(31, breaks == 3 && steps == 1 && threads == 1 && ends == 1 && first == 1 && own == 1 && text == 1);
    CHECK(32, !WaitForSingleObject(made.hProcess, 10000));
    return 0;
}

static int attach(void) {
    PROCESS_INFORMATION made;
    CHECK(40, start(L"waiting", 0, &made));
    Sleep(300);
    CHECK(41, DebugActiveProcess(made.dwProcessId));
    CHECK(42, !DebugActiveProcess(made.dwProcessId) && DebugSetProcessKillOnExit(FALSE));
    HANDLE process = NULL;
    for (int breaks = 0; breaks < 2;) {
        DEBUG_EVENT e;
        CHECK(43, WaitForDebugEvent(&e, 20000));
        if (e.dwDebugEventCode == CREATE_PROCESS_DEBUG_EVENT) process = e.u.CreateProcessInfo.hProcess;
        if (e.dwDebugEventCode == EXCEPTION_DEBUG_EVENT && !breaks++) CHECK(44, DebugBreakProcess(process));
        CHECK(45, ContinueDebugEvent(e.dwProcessId, e.dwThreadId, DBG_CONTINUE));
    }
    DEBUG_EVENT none;
    CHECK(46, !WaitForDebugEvent(&none, 50) && GetLastError() == ERROR_SEM_TIMEOUT);
    CHECK(47, DebugActiveProcessStop(made.dwProcessId));
    DWORD code = 0;
    CHECK(48, !WaitForSingleObject(made.hProcess, 20000) && GetExitCodeProcess(made.hProcess, &code));
    CHECK(49, code == 78);
    return 0;
}

static DWORD WINAPI short_debugger(void *id) {
    return !DebugActiveProcess((DWORD)(ULONG_PTR)id);
}
// The end of the debugging thread ends the program.
static int abandoned(void) {
    PROCESS_INFORMATION made;
    CHECK(60, start(L"waiting", 0, &made));
    HANDLE thread = CreateThread(NULL, 0, short_debugger, (void *)(ULONG_PTR)made.dwProcessId, 0, NULL);
    DWORD code = 0;
    CHECK(61, thread && !WaitForSingleObject(thread, 10000) && GetExitCodeThread(thread, &code) && !code);
    CHECK(62, !WaitForSingleObject(made.hProcess, 10000));
    CHECK(63, GetExitCodeProcess(made.hProcess, &code) && code != 78);
    return 0;
}

void mainCRTStartup(void) {
    AddVectoredExceptionHandler(1, handler);
    if (contains(GetCommandLineW(), L" debuggee")) ExitProcess(debuggee());
    if (contains(GetCommandLineW(), L" waiting")) ExitProcess(waiting());
    int result = launch();
    printf("DBG launch %d\n", result);
    if (!result) result = attach();
    printf("DBG attach %d\n", result);
    if (!result) result = abandoned();
    printf("DBG result %d\n", result);
    ExitProcess(result);
}
