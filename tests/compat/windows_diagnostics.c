// SPDX-License-Identifier: MIT
// Win64, configured DHCP guest. Link with -nostdlib -Wl,-e,mainCRTStartup
// -ldbghelp -ldhcpcsvc -liphlpapi -lkernel32.
#include <windows.h>
#include <dbghelp.h>
#include <dhcpcsdk.h>
#include <iphlpapi.h>
#include <stddef.h>

static struct {
    SYMBOL_INFO info;
    char extra[255];
} symbol;
static CONTEXT context;
static STACKFRAME64 frame;
static IP_ADAPTER_INFO adapter;

__declspec(dllexport) __attribute__((noinline)) int check_stack(void) {
    HANDLE process = GetCurrentProcess();
    RtlCaptureContext(&context);
    frame.AddrPC.Offset = context.Rip;
    frame.AddrFrame.Offset = context.Rbp;
    frame.AddrStack.Offset = context.Rsp;
    frame.AddrPC.Mode = frame.AddrFrame.Mode = frame.AddrStack.Mode = AddrModeFlat;
    DWORD64 old = context.Rsp;
    DWORD64 here = context.Rip, caller = 0;
    for (int call = 0; call < 2; ++call) { // this frame first, then its caller
        if (!StackWalk64(IMAGE_FILE_MACHINE_AMD64, process, GetCurrentThread(), &frame, &context,
                         NULL, SymFunctionTableAccess64, SymGetModuleBase64, NULL))
            return 12;
        if (!call && (frame.AddrPC.Offset != here || frame.AddrStack.Offset != old)) return 12;
        if (!call) caller = frame.AddrReturn.Offset;
    }
    if (!caller || frame.AddrPC.Offset != caller || frame.AddrStack.Offset <= old) return 12;
    return 0;
}
static int check_session(void) {
    HANDLE process = GetCurrentProcess();
    if (SymInitialize(NULL, NULL, FALSE) || SymCleanup(process))
        return 1;
    if (!SymInitialize(process, "abc", TRUE) || SymInitialize(process, NULL, TRUE))
        return 2;
    WCHAR path[8];
    if (SymGetSearchPathW(process, path, 3) || GetLastError() != ERROR_INSUFFICIENT_BUFFER ||
        !SymGetSearchPathW(process, path, 8) || path[2] != 'c' || path[3])
        return 3;
    if (!SymSetSearchPathW(process, L"test") || !SymGetSearchPathW(process, path, 8) ||
        path[3] != 't' || path[4])
        return 4;
    SymSetOptions(SYMOPT_UNDNAME);
    if (SymGetOptions() != SYMOPT_UNDNAME)
        return 5;
    DWORD64 pc = (DWORD64)check_stack + 1, distance;
    if (SymGetModuleBase64(process, pc) != (DWORD64)GetModuleHandleA(NULL) ||
        !SymFunctionTableAccess64(process, pc))
        return 6;
    symbol.info.SizeOfStruct = sizeof(SYMBOL_INFO);
    symbol.info.MaxNameLen = 256;
    if (!SymFromAddr(process, pc, &distance, &symbol.info) || distance != 1 ||
        symbol.info.NameLen != 11 || symbol.info.Address + 1 != pc)
        return 7;
    const char *name = (const char *)&symbol.info + offsetof(SYMBOL_INFO, Name);
    for (unsigned i = 0; i < 12; i++)
        if (name[i] != "check_stack"[i])
            return 8;
    int status = check_stack();
    if (status)
        return status;
    char plain[5];
    if (UnDecorateSymbolName("start", plain, sizeof plain, 0) != 4 || plain[3] != 'r' || plain[4] ||
        UnDecorateSymbolName("ab", plain, sizeof plain, 0) != 2 || plain[2] || UnDecorateSymbolName("ab", plain, 0, 0))
        return 26;
    if (!SymCleanup(process) || SymGetModuleBase64(process, pc))
        return 9;
    return 0;
}

static int check_network(void) {
    DWORD size = sizeof(adapter), version;
    if (GetAdaptersInfo(&adapter, &size) || !adapter.DhcpEnabled)
        return 20;
    WCHAR name[260];
    for (unsigned i = 0; i < 260; i++)
        name[i] = (unsigned char)adapter.AdapterName[i];
    if (DhcpCApiInitialize(&version) || !version || DhcpCApiInitialize(&version))
        return 21;
    DhcpCApiCleanup();
    DHCPCAPI_PARAMS options[2] = {{.OptionId = 1}, {.OptionId = 252}};
    DHCPCAPI_PARAMS_ARRAY send = {0, NULL}, receive = {2, options};
    BYTE bytes[4];
    size = 0;
    if (DhcpRequestParams(2, NULL, name, NULL, send, receive, NULL, &size, NULL) != ERROR_MORE_DATA ||
        size != sizeof bytes)
        return 22;
    if (DhcpRequestParams(2, NULL, name, NULL, send, receive, bytes, &size, NULL) ||
        options[0].Data != bytes || options[0].nBytesData != sizeof bytes ||
        !bytes[0] || options[1].Data || options[1].nBytesData)
        return 23;
    if (!DhcpRequestParams(4, NULL, name, NULL, send, receive, bytes, &size, NULL))
        return 24;
    DhcpCApiCleanup();
    if (!DhcpRequestParams(2, NULL, name, NULL, send, receive, bytes, &size, NULL))
        return 25;
    return 0;
}
void mainCRTStartup(void) {
    int status = check_session();
    ExitProcess(status ? status : check_network());
}
