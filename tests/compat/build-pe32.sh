#!/usr/bin/env bash
set -euo pipefail
out=${1:-i386.exe}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
cat > "$work/kernel32.def" <<'DEF'
LIBRARY KERNEL32.dll
EXPORTS
 GetConsoleCP@0
 GetConsoleOutputCP@0
 Sleep@4
 GetCurrentThreadId@0
 ExitProcess@4
 InitializeCriticalSectionAndSpinCount@8
 SetCriticalSectionSpinCount@8
 EnterCriticalSection@4
 TryEnterCriticalSection@4
 LeaveCriticalSection@4
 DeleteCriticalSection@4
 GetCurrentProcessId@0
 GetCurrentDirectoryW@8
 SetCurrentDirectoryW@4
 SetFilePointer@16
 SetEndOfFile@4
 OutputDebugStringA@4
 OutputDebugStringW@4
 ProcessIdToSessionId@8
 SetLastError@4
 GetLastError@0
 CompareStringW@24
 InitOnceExecuteOnce@16
 GlobalAlloc@8
 GlobalFree@4
 GlobalReAlloc@12
 GlobalSize@4
 GlobalLock@4
 GlobalUnlock@4
 GlobalHandle@4
 GlobalFlags@4
 GetStdHandle@4
 WriteFile@20
 ReadFile@20
 FindResourceW@12
 QueryActCtxW@28
 CreateActCtxW@4
 AddRefActCtx@4
 ReleaseActCtx@4
 GetCurrentActCtx@4
 ActivateActCtx@8
 DeactivateActCtx@8
 FindActCtxSectionStringW@20
 FormatMessageW@28
 FormatMessageA@28
 FindResourceA@12
 SizeofResource@8
 LoadResource@8
 LockResource@4
 GetDiskFreeSpaceA@20
 GetDiskFreeSpaceW@20
 GetDiskFreeSpaceExW@16
 GetDriveTypeW@4
 GetDriveTypeA@4
 GetTempPathW@8
 GetTempFileNameW@16
 FindFirstFileExW@24
 GetFullPathNameW@16
 GetLongPathNameW@12
 FindNextFileW@8
 FindClose@4
 DeleteFileW@4
 CreateDirectoryW@8
 RemoveDirectoryW@4
 MoveFileExW@12
 ReplaceFileW@24
 CreateFileW@28
 GetFileSizeEx@8
 GetFileType@4
 CreatePipe@16
 PeekNamedPipe@24
 SetHandleInformation@12
 GetHandleInformation@8
 DuplicateHandle@28
 RaiseException@16
 AddVectoredExceptionHandler@8
 RemoveVectoredExceptionHandler@4
 SetThreadStackGuarantee@4
 RtlUnwind@16
 InitializeSListHead@4
 InterlockedPushEntrySList@8
 InterlockedPopEntrySList@4
 InterlockedFlushSList@4
 QueryDepthSList@4
 LCIDToLocaleName@16
 LocaleNameToLCID@8
 LoadLibraryExA@12
 FreeLibraryAndExitThread@8
 SetDefaultDllDirectories@4
 SetProcessMitigationPolicy@12
 GetProcessMitigationPolicy@16
 GetProcessHeap@0
 HeapAlloc@12
 HeapReAlloc@16
 HeapSize@12
 HeapFree@12
 GetCommandLineA@0
 GetModuleHandleA@4
 GetProcAddress@8
 IsWow64Process@8
 IsProcessorFeaturePresent@4
 TlsAlloc@0
 TlsGetValue@4
 TlsSetValue@8
 TlsFree@4
 GetEnvironmentStringsW@0
 GetEnvironmentVariableW@12
 SetEnvironmentVariableW@8
 ExpandEnvironmentStringsW@12
 FreeEnvironmentStringsW@4
 VerSetConditionMask@16
 VerifyVersionInfoW@16
 CreateProcessW@40
 WaitForSingleObject@8
 WaitOnAddress@16
 WakeByAddressSingle@4
 WakeByAddressAll@4
 WaitForMultipleObjects@16
 CreateEventExW@16
 CreateEventExA@16
 CreateEventW@16
 CreateEventA@16
 OpenEventA@12
 OpenEventW@12
 CreateThread@24
 ResumeThread@4
 GetExitCodeThread@8
 FlsAlloc@4
 FlsFree@4
 FlsGetValue@4
 FlsSetValue@8
 CreateWaitableTimerW@12
 CreateTimerQueueTimer@28
 DeleteTimerQueueTimer@12
 SetWaitableTimerEx@28
 CancelWaitableTimer@4
 SetEvent@4
 ResetEvent@4
 CreateMutexW@12
 CreateMutexExW@16
 OpenMutexW@12
 OpenMutexA@12
 ReleaseMutex@4
 CreateSemaphoreW@16
 CreateSemaphoreExW@24
 CreateSemaphoreExA@24
 OpenSemaphoreA@12
 OpenSemaphoreW@12
 ReleaseSemaphore@12
 CreateIoCompletionPort@16
 GetQueuedCompletionStatus@20
 PostQueuedCompletionStatus@16
 GetProcessAffinityMask@12
 GetLogicalProcessorInformation@8
 SetProcessAffinityMask@8
 SetThreadAffinityMask@8
 GetSystemInfo@4
 GetPhysicallyInstalledSystemMemory@4
 K32GetModuleFileNameExW@16
 GetSystemPowerStatus@4
 GetModuleHandleExW@12
 GetComputerNameExW@12
 GetComputerNameW@8
 GetSystemTimePreciseAsFileTime@4
 GetLocaleInfoEx@16
 GetUserGeoID@4
 GetLocalTime@4
 GetSystemTime@4
 GetTimeZoneInformation@4
 SystemTimeToFileTime@8
 FileTimeToSystemTime@8
 TzSpecificLocalTimeToSystemTime@12
 SystemTimeToTzSpecificLocalTime@12
 QueryUnbiasedInterruptTime@4
 IsValidLocale@8
 ResolveLocaleName@12
 EnumSystemLocalesW@8
 EnumSystemLocalesEx@16
 GetStringTypeA@20
 GetStringTypeExA@20
 GetStringTypeW@16
 LCMapStringEx@36
 GetExitCodeProcess@8
 CloseHandle@4
 GetThreadTimes@20
 GetProcessTimes@20
 MultiByteToWideChar@24
 WideCharToMultiByte@32
 LocalFree@4
 MulDiv@12
 SetEnvironmentVariableW@8
 CopyFileW@12
DEF
printf 'LIBRARY USER32.dll\nEXPORTS\n CharNextA@4\n CharNextW@4\n CharNextExA@12\n CharPrevA@8\n CharPrevW@8\n CharPrevExA@16\n LoadCursorW@8\n SetCursor@4\n GetCursor@0\n LoadIconW@8\n LoadIconA@8\n LoadImageW@24\n DestroyIcon@4\n CopyIcon@4\n GetWindowThreadProcessId@8\n RegisterRawInputDevices@12\n GetRegisteredRawInputDevices@12\n GetRawInputDeviceInfoA@16\n GetRawInputData@20\n DrawTextW@20\n SetBkMode@8\n GetClientRect@8\n SetWindowPos@28\n MoveWindow@24\n GetWindowLongW@8\n GetWindowLongA@8\n IsDialogMessageA@8\n IsDialogMessageW@8\n GetNextDlgTabItem@12\n SetFocus@4\n SetWindowLongW@12\n SetWindowLongA@12\n InvalidateRect@12\n RedrawWindow@16\n UpdateWindow@4\n GetSystemMetrics@4\n RegisterWindowMessageW@4\n RegisterWindowMessageA@4\n UnregisterClassW@8\n PeekMessageW@20\n PostMessageW@16\n MsgWaitForMultipleObjectsEx@20\n GetMessageW@16\n DispatchMessageW@4\n RegisterClassExW@4\n CreateWindowExW@48\n DefWindowProcW@16\n SendMessageW@16\n MessageBoxW@16\n DialogBoxParamW@20\n CreateDialogParamW@20\n DestroyWindow@4\n EndDialog@8\n GetDlgItem@8\n GetDlgCtrlID@4\n SetDlgItemTextW@12\n GetDlgItemTextW@16\n EnableWindow@8\n IsWindowEnabled@4\n CheckDlgButton@12\n IsDlgButtonChecked@8\n SendDlgItemMessageW@20\n GetDC@4\n BeginPaint@8\n EndPaint@8\n BringWindowToTop@4\n SetForegroundWindow@4\n ShowWindow@8\n ReleaseDC@8\n GetDpiForSystem@0\n SetProcessDPIAware@0\n IsProcessDPIAware@0\n' > "$work/gui.def"
llvm-dlltool -m i386 -k -d "$work/gui.def" -l "$work/gui.lib"
printf 'LIBRARY SHELL32.dll\nEXPORTS\n IsUserAnAdmin@0 @680 NONAME\n ShellExecuteW@24\n ShellExecuteA@24\n ShellExecuteExW@4\n ShellExecuteExA@4\n SHCreateDirectory@8 @165 NONAME\n SHGetKnownFolderPath@16\n SHGetFolderPathW@20\n CommandLineToArgvW@8\n' > "$work/shell.def"
llvm-dlltool -m i386 -k -d "$work/shell.def" -l "$work/shell.lib"
cat > "$work/shlwapi.def" <<'DEF'
LIBRARY SHLWAPI.dll
EXPORTS
 PathBuildRootW@8
 PathIsRelativeW@4
 PathGetArgsW@4
 PathIsUNCW@4
 PathIsNetworkPathW@4
 PathGetCharTypeW@4
 PathGetDriveNumberW@4
 StrRetToBufW@16
 QISearch@16 @219 NONAME
DEF
llvm-dlltool -m i386 -k -d "$work/shlwapi.def" -l "$work/shlwapi.lib"
printf 'LIBRARY GDI32.dll\nEXPORTS\n GetDeviceCaps@8\n GetStockObject@4\n CreatePen@12\n Rectangle@20\n SelectObject@8\n GetCurrentObject@8\n SetTextColor@8\n SetBkColor@8\n SetDCBrushColor@8\n SetDCPenColor@8\n GetTextMetricsW@8\n GetTextExtentPoint32W@16\n CreateFontW@56\n CreateFontA@56\n CreateFontIndirectW@4\n CreateFontIndirectA@4\n CreateSolidBrush@4\n GetObjectA@12\n GetObjectW@12\n DeleteObject@4\n' > "$work/gdi.def"
llvm-dlltool -m i386 -k -d "$work/gdi.def" -l "$work/gdi.lib"
cat > "$work/combase.def" <<'DEF'
LIBRARY combase.dll
EXPORTS
 RoInitialize@4
 RoUninitialize@0
 RoActivateInstance@8
 RoGetActivationFactory@12
 WindowsCreateString@12
 WindowsCreateStringReference@16
 WindowsDeleteString@4
 WindowsDuplicateString@8
 WindowsGetStringRawBuffer@8
 WindowsStringHasEmbeddedNull@8
 WindowsConcatString@12
 WindowsCompareStringOrdinal@12
 WindowsGetStringLen@4
DEF
llvm-dlltool -m i386 -k -d "$work/combase.def" -l "$work/combase.lib"
cat > "$work/gdiplus.def" <<'DEF'
LIBRARY gdiplus.dll
EXPORTS
 GdiplusStartup@12
 GdiplusShutdown@4
 GdipCreateBitmapFromScan0@24
 GdipCreateFromHDC@8
 GdipCreateSolidFill@8
 GdipDeleteBrush@4
 GdipGetImageGraphicsContext@8
 GdipFillRectangleI@24
 GdipBitmapGetPixel@16
 GdipLoadImageFromStream@8
 GdipCreateBitmapFromStream@8
 GdipCreateBitmapFromHICON@8
 GdipCloneImage@8
 GdipDrawImageRectI@24
 GdipDisposeImage@4
 GdipDeleteGraphics@4
DEF
llvm-dlltool -m i386 -k -d "$work/gdiplus.def" -l "$work/gdiplus.lib"
cat > "$work/events.def" <<'DEF'
LIBRARY ADVAPI32.dll
EXPORTS
 RegisterEventSourceW@8
 DeregisterEventSource@4
 ReportEventW@36
 EventRegister@16
 EventUnregister@8
 EventSetInformation@20
 EventEnabled@12
 EventWrite@20
 EventWriteTransfer@28
 GetUserNameW@8
 OpenProcessToken@12
 ConvertStringSecurityDescriptorToSecurityDescriptorW@16
 DuplicateToken@12
 CreateWellKnownSid@16
 CheckTokenMembership@12
 RevertToSelf@0
 OpenThreadToken@16
 GetTokenInformation@20
 AllocateAndInitializeSid@44
 EqualSid@8
 FreeSid@4
 OpenSCManagerW@12
 OpenServiceW@12
 CloseServiceHandle@4
 QueryServiceStatus@8
 QueryServiceStatusEx@20
 QueryServiceConfigW@16
 RegOpenKeyExW@20
 RegOpenKeyExA@20
 RegOpenKeyA@12
 RegCreateKeyExA@36
 RegCreateKeyExW@36
 RegQueryValueExW@24
 RegGetValueW@28
 RegGetValueA@28
 RegQueryValueExA@24
 RegDeleteValueA@8
 RegEnumValueA@32
 RegSetValueExA@24
 RegSetValueExW@24
 RegCloseKey@4
 RegDeleteValueW@8
 RegDeleteTreeW@8
 RegDeleteKeyA@8
 RegDeleteKeyW@8
 RegDeleteKeyExW@16
DEF
llvm-dlltool -m i386 -k -d "$work/events.def" -l "$work/events.lib"
printf 'LIBRARY OLE32.dll\nEXPORTS\n CreateStreamOnHGlobal@12\n GetHGlobalFromStream@8\n CoCreateGuid@4\n CoTaskMemAlloc@4\n CoTaskMemFree@4\n StringFromGUID2@12\n StringFromCLSID@8\n IIDFromString@8\n StringFromIID@8\n' > "$work/ole.def"
llvm-dlltool -m i386 -k -d "$work/ole.def" -l "$work/ole.lib"
printf 'LIBRARY OLEAUT32.dll\nEXPORTS\n GetErrorInfo@8 @200 NONAME\n SetErrorInfo@8 @201 NONAME\n' > "$work/auto.def"
llvm-dlltool -m i386 -k -d "$work/auto.def" -l "$work/auto.lib"
printf 'LIBRARY SETUPAPI.dll\nEXPORTS\n SetupIterateCabinetW@16\n' > "$work/setupapi.def"
llvm-dlltool -m i386 -k -d "$work/setupapi.def" -l "$work/setupapi.lib"
python3 "$(dirname "$0")/windows_cabinet.py" > "$work/cabinet.inc"
printf 'LIBRARY CABINET.dll\nEXPORTS\n FDICreate @20 NONAME\n FDICopy @22 NONAME\n FDIDestroy @23 NONAME\n' > "$work/cabinet.def"
llvm-dlltool -m i386 -d "$work/cabinet.def" -l "$work/cabinet.lib"
cat > "$work/ws.def" <<'DEF'
LIBRARY WS2_32.dll
EXPORTS
 WSAStartup@8 @115 NONAME
 WSACleanup@0 @116 NONAME
 WSASetLastError@4
 WSAGetLastError@0
DEF
llvm-dlltool -m i386 -k -d "$work/ws.def" -l "$work/ws.lib"
printf 'LIBRARY Normaliz.dll\nEXPORTS\n IdnToAscii@20\n IdnToUnicode@20\n' > "$work/idn.def"
llvm-dlltool -m i386 -k -d "$work/idn.def" -l "$work/idn.lib"
printf 'LIBRARY Secur32.dll\nEXPORTS\n GetUserNameExW@12\n' > "$work/names.def"
llvm-dlltool -m i386 -k -d "$work/names.def" -l "$work/names.lib"
printf 'LIBRARY iphlpapi.dll\nEXPORTS\n GetAdaptersInfo@8\n' > "$work/iphelper.def"
llvm-dlltool -m i386 -k -d "$work/iphelper.def" -l "$work/iphelper.lib"
printf 'LIBRARY wininet.dll\nEXPORTS\n InternetQueryOptionW@16\n InternetSetStatusCallbackW@8\n InternetSetStatusCallbackA@8\n InternetOpenW@20\n InternetOpenUrlW@24\n InternetCloseHandle@4\n InternetConnectA@32\n HttpOpenRequestA@32\n HttpAddRequestHeadersA@16\n HttpSendRequestW@20\n InternetReadFile@16\n HttpQueryInfoA@20\n InternetCrackUrlA@16\n InternetCrackUrlW@16\n' > "$work/wininet.def"
llvm-dlltool -m i386 -k -d "$work/wininet.def" -l "$work/wininet.lib"
printf 'LIBRARY urlmon.dll\nEXPORTS\n CoInternetCreateSecurityManager@12\n' > "$work/urlmon.def"
llvm-dlltool -m i386 -k -d "$work/urlmon.def" -l "$work/urlmon.lib"
cat > "$work/http.def" <<'DEF'
LIBRARY WinHTTP.dll
EXPORTS
 WinHttpCrackUrl@16
 WinHttpGetIEProxyConfigForCurrentUser@4
 WinHttpOpen@20
 WinHttpConnect@16
 WinHttpOpenRequest@28
 WinHttpSetTimeouts@20
 WinHttpQueryOption@16
 WinHttpAddRequestHeaders@16
 WinHttpSendRequest@28
 WinHttpReceiveResponse@8
 WinHttpQueryHeaders@24
 WinHttpQueryDataAvailable@8
 WinHttpReadData@16
 WinHttpCloseHandle@4
DEF
llvm-dlltool -m i386 -k -d "$work/http.def" -l "$work/http.lib"
cat > "$work/ucrtbase.def" <<'DEF'
LIBRARY ucrtbase.dll
EXPORTS
 _initialize_onexit_table
 _register_onexit_function
 _execute_onexit_table
 _crt_atexit
 atexit
 _cexit
 _register_thread_local_exe_atexit_callback
 strerror
 strerror_s
 qsort
 _statusfp
 _time64
 _localtime64_s
 _gmtime64_s
 wcsftime
 strtod
 wcstod
 _wfsopen
 _wfopen
 fclose
 feof
 ferror
 clearerr
 fflush
 _fileno
 fseek
 _fseeki64
 _ftelli64
 ftell
 fread
 fwrite
 strtol
 strtoll
 strtoull
 wcstol
 wcstoul
 _wcstoi64
 _wcstoui64
 _wtoi64
 rand_s
 _beginthreadex
 _endthreadex
 _errno
 _msize
 malloc
 realloc
 free
 _configure_narrow_argv
 _configure_wide_argv
 __p___argc
 __p___argv
 __p___wargv
 __stdio_common_vsscanf
 __stdio_common_vswprintf
 __stdio_common_vsprintf
 __stdio_common_vsprintf_s
 __stdio_common_vsnprintf_s
 __stdio_common_vswprintf_s
 strncat_s
 _clearfp
 _itow_s
 _ui64tow_s
 _controlfp_s
 __fpe_flt_rounds
 __initialize_lconv_for_unsigned_char
 towlower
 towupper
 iswalpha
 iswspace
 isxdigit
 wcstok_s
 wcsnlen
 wcsncmp
 _wcsnicmp
 _strnicmp
 wmemcpy_s
 strcpy_s
 wcscspn
 strcspn
 strspn
 _wmakepath_s
 _wsplitpath_s
DEF
cat > "$work/rpc.def" <<'DEF'
LIBRARY rpcrt4.dll
EXPORTS
 UuidCreate@4
 UuidToStringW@8
 RpcStringFreeW@4
 RpcStringBindingComposeW@24
 RpcBindingFromStringBindingW@8
 RpcBindingToStringBindingW@8
 RpcBindingFree@4
 RpcBindingSetAuthInfoW@24
 RpcMgmtIsServerListening@4
 I_RpcSendReceive@4
 I_RpcGetBuffer@4
 I_RpcFreeBuffer@4
 RpcBindingInqAuthClientW@24
 RpcImpersonateClient@4
 RpcRevertToSelf@0
 RpcServerUseProtseqEpW@16
 RpcServerRegisterAuthInfoW@16
 RpcServerRegisterIf2@28
 RpcServerUnregisterIf@12
 RpcMgmtWaitServerListen@0
 RpcServerListen@12
 RpcMgmtStopServerListening@4
 NdrClientCall2
 NdrServerCall2@4
DEF
printf '%s\n' 'LIBRARY NETAPI32.dll' EXPORTS NetGetJoinInformation@12 NetApiBufferFree@4 >"$work/netapi.def"
llvm-dlltool -m i386 -k -d "$work/netapi.def" -l "$work/netapi.lib"
llvm-dlltool -m i386 -k -d "$work/rpc.def" -l "$work/rpc.lib"
llvm-dlltool -m i386 -d "$work/ucrtbase.def" -l "$work/ucrtbase.lib"
llvm-dlltool -m i386 -k -d "$work/kernel32.def" -l "$work/kernel32.lib"
clang --target=i686-pc-windows-msvc -O2 -ffreestanding -fno-stack-protector \
    -c "$(dirname "$0")/windows_spin.c" -o "$work/spin.obj"
lld-link /machine:x86 /entry:mainCRTStartup /subsystem:console /nodefaultlib \
    /out:"$(dirname "$out")/spin32.exe" "$work/spin.obj" "$work/kernel32.lib"
clang --target=i686-pc-windows-msvc -I"$work" -O2 -ffreestanding -fno-stack-protector \
    -Wall -Wextra -Werror -c "$(dirname "$0")/windows_i386.c" -o "$work/test.obj"
llvm-rc /fo "$work/dialog.res" "$(dirname "$0")/windows_i386.rc"
lld-link /machine:x86 /nodefaultlib /entry:mainCRTStartup /subsystem:console /include:__tls_used "$work/auto.lib" "$work/shlwapi.lib" \
    /base:0x400000 /dynamicbase /out:"$out" "$work/test.obj" "$work/netapi.lib" "$work/combase.lib" "$work/rpc.lib" "$work/kernel32.lib" "$work/ucrtbase.lib" "$work/shell.lib" "$work/gui.lib" "$work/gdi.lib" "$work/gdiplus.lib" "$work/events.lib" "$work/ws.lib" "$work/ole.lib" "$work/cabinet.lib" "$work/setupapi.lib" "$work/idn.lib" "$work/names.lib" "$work/http.lib" "$work/wininet.lib" "$work/urlmon.lib" "$work/iphelper.lib" "$work/dialog.res"

cat > "$work/kernel64.def" <<'DEF'
LIBRARY KERNEL32.dll
EXPORTS
 ExitProcess
 GetCurrentProcessId
 IsWow64Process
DEF
printf 'LIBRARY ADVAPI32.dll\nEXPORTS\n RegGetValueW\n RegOpenKeyExW\n RegOpenKeyExA\n RegOpenKeyA\n RegSetValueExW\n RegCloseKey\n' > "$work/adv64.def"
llvm-dlltool -m i386:x86-64 -d "$work/adv64.def" -l "$work/adv64.lib"
llvm-dlltool -m i386:x86-64 -d "$work/kernel64.def" -l "$work/kernel64.lib"
clang --target=x86_64-pc-windows-msvc -O2 -ffreestanding -fno-stack-protector \
    -Wall -Wextra -Werror -c "$(dirname "$0")/windows_child64.c" -o "$work/child.obj"
lld-link /machine:x64 /nodefaultlib /entry:mainCRTStartup /subsystem:console \
    /out:"$(dirname "$out")/child64.exe" "$work/child.obj" "$work/kernel64.lib" "$work/adv64.lib"
