// SPDX-License-Identifier: MIT
// Declarations of the Win32 debugging interface for freestanding tests.
#pragma once
#include <stddef.h>
#include <stdint.h>
#define WINAPI __stdcall
#define CALLBACK __stdcall
#define IMPORT __declspec(dllimport)
#define TRUE 1
#define FALSE 0
#define MAX_PATH 260
#define DBG_CONTINUE 0x10002u
#define DBG_EXCEPTION_NOT_HANDLED 0x80010001u
#define ERROR_SEM_TIMEOUT 121
#define EXCEPTION_BREAKPOINT 0x80000003u
#define EXCEPTION_SINGLE_STEP 0x80000004u
#define EXCEPTION_CONTINUE_SEARCH 0
#define EXCEPTION_CONTINUE_EXECUTION (-1)
#define CONTEXT_CONTROL 0x100001u
#define CONTEXT_REGISTERS 0x10000fu // all but the debug registers
#define DEBUG_ONLY_THIS_PROCESS 2
enum {
    EXCEPTION_DEBUG_EVENT = 1, CREATE_THREAD_DEBUG_EVENT, CREATE_PROCESS_DEBUG_EVENT, EXIT_THREAD_DEBUG_EVENT,
    EXIT_PROCESS_DEBUG_EVENT, LOAD_DLL_DEBUG_EVENT, UNLOAD_DLL_DEBUG_EVENT, OUTPUT_DEBUG_STRING_EVENT
};
typedef uint8_t BYTE;
typedef uint16_t WORD;
typedef uint32_t DWORD;
typedef uint64_t DWORD64;
typedef int BOOL;
typedef int32_t LONG;
typedef uintptr_t ULONG_PTR;
typedef void *HANDLE;
typedef DWORD(WINAPI *THREAD_START)(void *);
typedef struct EXCEPTION_RECORD {
    DWORD ExceptionCode, ExceptionFlags;
    struct EXCEPTION_RECORD *ExceptionRecord;
    void *ExceptionAddress;
    DWORD NumberParameters;
    ULONG_PTR ExceptionInformation[15];
} EXCEPTION_RECORD;
typedef struct __declspec(align(16)) {
    DWORD64 Home[6];
    DWORD ContextFlags, MxCsr;
    WORD Segments[6];
    DWORD EFlags;
    DWORD64 Dr[6], Rax, Rcx, Rdx, Rbx, Rsp, Rbp, Rsi, Rdi, R8, R9, R10, R11, R12, R13, R14, R15, Rip;
    BYTE Float[976];
} CONTEXT;
typedef struct { EXCEPTION_RECORD *ExceptionRecord; CONTEXT *ContextRecord; } EXCEPTION_POINTERS;
typedef struct { DWORD cb; void *Text[3]; DWORD Numbers[8]; WORD Show, Extra; void *Rest[4]; } STARTUPINFOW;
typedef struct { HANDLE hProcess, hThread; DWORD dwProcessId, dwThreadId; } PROCESS_INFORMATION;
typedef struct {
    HANDLE hFile, hProcess, hThread;
    void *lpBaseOfImage;
    DWORD dwDebugInfoFileOffset, nDebugInfoSize;
    void *lpThreadLocalBase, *lpStartAddress, *lpImageName;
    WORD fUnicode;
} CREATE_PROCESS_DEBUG_INFO;
typedef struct {
    DWORD dwDebugEventCode, dwProcessId, dwThreadId;
    union {
        struct { EXCEPTION_RECORD ExceptionRecord; DWORD dwFirstChance; } Exception;
        struct { HANDLE hThread; void *lpThreadLocalBase, *lpStartAddress; } CreateThread;
        CREATE_PROCESS_DEBUG_INFO CreateProcessInfo;
        struct { DWORD dwExitCode; } ExitThread, ExitProcess;
        struct { HANDLE hFile; void *lpBaseOfDll; DWORD Offset, Size; void *lpImageName; WORD fUnicode; } LoadDll;
        struct { char *lpDebugStringData; WORD fUnicode, nDebugStringLength; } DebugString;
    } u;
} DEBUG_EVENT;
_Static_assert(sizeof(DEBUG_EVENT) == 176 && sizeof(CONTEXT) == 1232 && sizeof(STARTUPINFOW) == 104, "layout");

IMPORT BOOL WINAPI IsDebuggerPresent(void);
IMPORT BOOL WINAPI CheckRemoteDebuggerPresent(HANDLE, BOOL *);
IMPORT void WINAPI OutputDebugStringA(const char *);
IMPORT void WINAPI RaiseException(DWORD, DWORD, DWORD, const ULONG_PTR *);
IMPORT void WINAPI DebugBreak(void);
IMPORT BOOL WINAPI DebugBreakProcess(HANDLE);
IMPORT BOOL WINAPI DebugActiveProcess(DWORD);
IMPORT BOOL WINAPI DebugActiveProcessStop(DWORD);
IMPORT BOOL WINAPI DebugSetProcessKillOnExit(BOOL);
IMPORT BOOL WINAPI WaitForDebugEvent(DEBUG_EVENT *, DWORD);
IMPORT BOOL WINAPI ContinueDebugEvent(DWORD, DWORD, DWORD);
IMPORT void *WINAPI AddVectoredExceptionHandler(DWORD, LONG(CALLBACK *)(EXCEPTION_POINTERS *));
IMPORT HANDLE WINAPI CreateThread(void *, size_t, THREAD_START, void *, DWORD, DWORD *);
IMPORT DWORD WINAPI WaitForSingleObject(HANDLE, DWORD);
IMPORT BOOL WINAPI GetExitCodeThread(HANDLE, DWORD *);
IMPORT BOOL WINAPI GetExitCodeProcess(HANDLE, DWORD *);
IMPORT BOOL WINAPI CloseHandle(HANDLE);
IMPORT HANDLE WINAPI LoadLibraryW(const wchar_t *);
IMPORT HANDLE WINAPI GetModuleHandleW(const wchar_t *);
IMPORT DWORD WINAPI GetModuleFileNameW(HANDLE, wchar_t *, DWORD);
IMPORT BOOL WINAPI CreateProcessW(const wchar_t *, wchar_t *, void *, void *, BOOL, DWORD, void *, const wchar_t *,
                                  STARTUPINFOW *, PROCESS_INFORMATION *);
IMPORT DWORD WINAPI GetFinalPathNameByHandleW(HANDLE, wchar_t *, DWORD, DWORD);
IMPORT BOOL WINAPI ReadProcessMemory(HANDLE, const void *, void *, size_t, size_t *);
IMPORT BOOL WINAPI WriteProcessMemory(HANDLE, void *, const void *, size_t, size_t *);
IMPORT BOOL WINAPI FlushInstructionCache(HANDLE, const void *, size_t);
IMPORT BOOL WINAPI GetThreadContext(HANDLE, CONTEXT *);
IMPORT BOOL WINAPI SetThreadContext(HANDLE, const CONTEXT *);
IMPORT DWORD WINAPI SuspendThread(HANDLE);
IMPORT DWORD WINAPI ResumeThread(HANDLE);
IMPORT HANDLE WINAPI GetCurrentProcess(void);
IMPORT DWORD WINAPI GetLastError(void);
IMPORT void WINAPI Sleep(DWORD);
IMPORT wchar_t *WINAPI GetCommandLineW(void);
IMPORT __declspec(noreturn) void WINAPI ExitProcess(DWORD);
// msvcrt
IMPORT int printf(const char *, ...);
IMPORT int strcmp(const char *, const char *);
IMPORT wchar_t *wcsstr(const wchar_t *, const wchar_t *);
IMPORT wchar_t *wcscpy(wchar_t *, const wchar_t *);
IMPORT wchar_t *wcscat(wchar_t *, const wchar_t *);
IMPORT wchar_t *_wcslwr(wchar_t *);
