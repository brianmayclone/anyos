#!/usr/bin/env bash
set -euo pipefail
out=${1:-hello.exe}
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
cat > "$tmp/kernel32.def" <<'DEF'
LIBRARY KERNEL32.dll
EXPORTS
 GlobalAlloc
 GlobalFree
 LocalFree
 GlobalReAlloc
 GlobalSize
 GlobalLock
 GlobalUnlock
 GlobalHandle
 GlobalFlags
 GetStdHandle
 WriteFile
 GetOverlappedResult
 ReadDirectoryChangesW
 CancelIo
 CancelIoEx
 FlushFileBuffers
 LockFile
 UnlockFile
 LockFileEx
 UnlockFileEx
 SetFilePointerEx
 SetEndOfFile
 ReadFile
 CreatePipe
 CreateNamedPipeW
 ConnectNamedPipe
 DisconnectNamedPipe
 WaitNamedPipeW
 GetNamedPipeServerProcessId
 GetNamedPipeClientProcessId
 CreateProcessW
 GetPriorityClass
 GetExitCodeProcess
 SetHandleInformation
 GetHandleInformation
 PeekNamedPipe
 CreateFileA
 CreateFileW
 DeleteFileW
 CreateDirectoryW
 RemoveDirectoryW
 CreateFileMappingA
 FlushViewOfFile
 MapViewOfFile
 UnmapViewOfFile
 CloseHandle
 GetCurrentProcessId
 OutputDebugStringA
 OutputDebugStringW
 GetCurrentDirectoryW
 SetCurrentDirectoryW
 Sleep
 ProcessIdToSessionId
 GetComputerNameA
 GetComputerNameW
 GetCurrentThreadId
 CreateThread
 ExitThread
 ResumeThread
 GetExitCodeThread
 GetThreadPriority
 SetThreadPriority
 InitializeCriticalSection
 InitializeCriticalSectionAndSpinCount
 SetCriticalSectionSpinCount
 EnterCriticalSection
 TryEnterCriticalSection
 LeaveCriticalSection
 DeleteCriticalSection
 AcquireSRWLockExclusive
 TryAcquireSRWLockExclusive
 ReleaseSRWLockExclusive
 AcquireSRWLockShared
 ReleaseSRWLockShared
 SleepConditionVariableSRW
 WakeConditionVariable
 GetLastError
 SetLastError
 GetCurrentProcess
 GetCurrentThread
 GetProcessTimes
 GetThreadTimes
 IsProcessorFeaturePresent
 IsWow64Process
 GetVersion
 GetVersionExA
 GetVersionExW
 VerSetConditionMask
 VerifyVersionInfoA
 VerifyVersionInfoW
 GetUserDefaultLocaleName
 LocaleNameToLCID
 LCIDToLocaleName
 GetUserPreferredUILanguages
 GetThreadPreferredUILanguages
 SetThreadPreferredUILanguages
 GetStringTypeA
 GetStringTypeExA
 GetStringTypeW
 GetLocaleInfoEx
 GetUserGeoID
 IsValidLocale
 ResolveLocaleName
 EnumSystemLocalesW
 EnumSystemLocalesEx
 FindFirstFileExW
 FindClose
 LCMapStringEx
 GetTickCount
 GetTickCount64
 SystemTimeToFileTime
 FileTimeToSystemTime
 GetSystemTime
 GetLocalTime
 GetTimeZoneInformation
 TzSpecificLocalTimeToSystemTime
 SystemTimeToTzSpecificLocalTime
 FileTimeToLocalFileTime
 LocalFileTimeToFileTime
 QueryUnbiasedInterruptTime
 ExpandEnvironmentStringsW
 CompareStringEx
 CompareStringW
 CompareStringOrdinal
 InitOnceBeginInitialize
 InitOnceComplete
 InitOnceExecuteOnce
 GetProcessHeap
 HeapAlloc
 HeapReAlloc
 HeapSize
 HeapFree
 GetModuleFileNameA
 GetModuleFileNameW
 GetSystemDirectoryA
 GetSystemDirectoryW
 GetWindowsDirectoryA
 GetSystemWindowsDirectoryA
 GetSystemWow64DirectoryA
 SetEnvironmentVariableW
 GetModuleHandleA
 FindResourceW
 QueryActCtxW
 CreateActCtxW
 AddRefActCtx
 ReleaseActCtx
 GetCurrentActCtx
 ActivateActCtx
 DeactivateActCtx
 FindActCtxSectionStringW
 FindResourceA
 LoadResource
 SizeofResource
 LockResource
 K32GetModuleFileNameExA
 K32GetModuleFileNameExW
 K32GetProcessImageFileNameA
 K32GetProcessImageFileNameW
 QueryFullProcessImageNameA
 QueryFullProcessImageNameW
 GetProcessAffinityMask
 SetProcessAffinityMask
 SetThreadAffinityMask
 GetSystemInfo
 EncodePointer
 DecodePointer
 LoadLibraryA
 LoadLibraryExA
 GetProcAddress
 CreateEventW
 CreateEventExW
 CreateEventExA
 CreateEventA
 OpenEventA
 OpenEventW
 SetEvent
 ResetEvent
 WaitForSingleObject
 WaitForSingleObjectEx
 WaitForMultipleObjectsEx
 CreateIoCompletionPort
 PostQueuedCompletionStatus
 GetQueuedCompletionStatus
 GetQueuedCompletionStatusEx
 CreateWaitableTimerA
 CreateWaitableTimerW
 CreateTimerQueueTimer
 DeleteTimerQueueTimer
 SetWaitableTimer
 SetWaitableTimerEx
 CancelWaitableTimer
 InitializeSListHead
 QueryDepthSList
 InterlockedPushEntrySList
 InterlockedPopEntrySList
 InterlockedFlushSList
 DuplicateHandle
 FlsAlloc
 FlsSetValue
 FlsGetValue
 FlsFree
 CreateMutexW
 CreateMutexExA
 CreateMutexExW
 OpenMutexA
 OpenMutexW
 ReleaseMutex
 CreateSemaphoreW
 CreateSemaphoreExW
 CreateSemaphoreExA
 OpenSemaphoreA
 OpenSemaphoreW
 ReleaseSemaphore
 TlsAlloc
 TlsSetValue
 TlsGetValue
 TlsFree
 ExitProcess
 GetTempPathW
 GetTempFileNameW
 CopyFileW
DEF
llvm-dlltool -m i386:x86-64 -d "$tmp/kernel32.def" -l "$tmp/kernel32.lib"
clang --target=x86_64-pc-windows-msvc -O2 -ffreestanding -fno-stack-protector \
    -c "$(dirname "$0")/windows_spin.c" -o "$tmp/spin.obj"
lld-link /entry:mainCRTStartup /subsystem:console /nodefaultlib \
    /out:"$(dirname "$out")/spin64.exe" "$tmp/spin.obj" "$tmp/kernel32.lib"
printf 'LIBRARY ucrtbase.dll\nEXPORTS\n _endthreadex\n wcsftime\n _get_wide_winmain_command_line\n _get_narrow_winmain_command_line\n _wtol\n _errno\n _get_initial_wide_environment\n _wmakepath_s\n _wsplitpath_s\n' > "$tmp/ucrt.def"
printf 'LIBRARY api-ms-win-crt-string-l1-1-0.dll\nEXPORTS\n wcsncpy_s\n strncpy_s\n strnlen\n tolower\n towlower\n towupper\n iswalpha\n iswspace\n isxdigit\n wcstok_s\n wcsnlen\n wcsncmp\n _wcsnicmp\n _strnicmp\n _strnicmp_l\n wmemcpy_s\n strcpy_s\n wcscspn\n strcspn\n strspn\n' > "$tmp/string.def"
printf 'LIBRARY api-ms-win-crt-convert-l1-1-0.dll\nEXPORTS\n _ui64toa_s\n strtod\n _strtod_l\n atof\n wcstod\n wcstol\n wcstoll\n strtoull\n _itow_s\n' > "$tmp/convert.def"
printf 'LIBRARY VCRUNTIME140.dll\nEXPORTS\n strchr\n' > "$tmp/vcrt.def"
printf 'LIBRARY api-ms-win-crt-stdio-l1-1-0.dll\nEXPORTS\n __stdio_common_vfwprintf\n fputwc\n _wsopen_s\n _read\n _write\n _close\n _lseeki64\n getc\n fgets\n fgetc\n ungetc\n ftell\n fseek\n feof\n _wfopen_s\n fclose\n fflush\n fread\n fwrite\n __stdio_common_vfprintf\n __acrt_iob_func\n _get_stream_buffer_pointers\n __stdio_common_vswprintf_s\n __stdio_common_vsnwprintf_s\n __stdio_common_vsnprintf_s\n __stdio_common_vswscanf\n __stdio_common_vsscanf\n' > "$tmp/stdio.def"
printf 'LIBRARY SHELL32.dll\nEXPORTS\n IsUserAnAdmin\n ShellExecuteW\n ShellExecuteA\n ShellExecuteExW\n ShellExecuteExA\n SHGetKnownFolderPath\n SHGetFolderPathW\n SHGetFolderPathA\n SHGetSpecialFolderPathW\n SHGetSpecialFolderPathA\n' > "$tmp/shell32.def"
printf 'LIBRARY SHLWAPI.dll\nEXPORTS\n SHCreateStreamOnFileEx\n' > "$tmp/shlwapi.def"
printf 'LIBRARY OLE32.dll\nEXPORTS\n CreateStreamOnHGlobal\n GetHGlobalFromStream\n CLSIDFromString\n CLSIDFromProgID\n CoCreateGuid\n CoInitializeEx\n CoInitialize\n CoUninitialize\n CoEnableCallCancellation\n CoDisableCallCancellation\n CoCancelCall\n CoGetApartmentType\n GetErrorInfo\n SetErrorInfo\n CoInitializeSecurity\n CoQueryAuthenticationServices\n CoRegisterClassObject\n CoRevokeClassObject\n CoGetClassObject\n CoCreateInstance\n StringFromGUID2\n StringFromCLSID\n IIDFromString\n StringFromIID\n CoTaskMemFree\n' > "$tmp/ole32.def"
printf 'LIBRARY NORMALIZ.dll\nEXPORTS\n IdnToAscii\n IdnToUnicode\n' > "$tmp/normaliz.def"
printf 'LIBRARY VERSION.dll\nEXPORTS\n GetFileVersionInfoSizeExW\n GetFileVersionInfoExW\n VerQueryValueW\n VerQueryValueA\n' > "$tmp/version.def"
printf 'LIBRARY WININET.dll\nEXPORTS\n InternetSetStatusCallbackW\n InternetSetStatusCallbackA\n InternetQueryOptionW\n InternetOpenW\n InternetOpenUrlW\n InternetConnectA\n HttpOpenRequestA\n HttpAddRequestHeadersA\n HttpSendRequestW\n HttpQueryInfoA\n InternetReadFile\n InternetCloseHandle\n' > "$tmp/wininet.def"
printf 'LIBRARY WINHTTP.dll\nEXPORTS\n WinHttpCrackUrl\n WinHttpOpen\n WinHttpConnect\n WinHttpOpenRequest\n WinHttpSetOption\n WinHttpQueryOption\n WinHttpSendRequest\n WinHttpReceiveResponse\n WinHttpQueryHeaders\n WinHttpQueryDataAvailable\n WinHttpReadData\n WinHttpCloseHandle\n' > "$tmp/winhttp.def"
printf 'LIBRARY SECUR32.dll\nEXPORTS\n GetUserNameExW\n' > "$tmp/secur32.def"
printf 'LIBRARY ADVAPI32.dll\nEXPORTS\n CryptAcquireContextA\n CryptAcquireContextW\n CryptGenRandom\n CryptReleaseContext\n CryptGenKey\n CryptImportKey\n CryptExportKey\n CryptDestroyKey\n CryptCreateHash\n CryptHashData\n CryptGetHashParam\n CryptDestroyHash\n RegisterEventSourceW\n DeregisterEventSource\n ReportEventW\n EventRegister\n EventUnregister\n EventSetInformation\n EventProviderEnabled\n EventEnabled\n EventWriteTransfer\n EventWrite\n OpenProcessToken\n OpenThreadToken\n GetTokenInformation\n DuplicateToken\n CheckTokenMembership\n GetLengthSid\n IsValidSid\n GetSecurityDescriptorOwner\n GetSecurityDescriptorGroup\n GetSecurityDescriptorDacl\n GetSecurityDescriptorSacl\n GetAclInformation\n AddAce\n SetEntriesInAclW\n ConvertStringSecurityDescriptorToSecurityDescriptorW\n SystemFunction036\n GetUserNameA\n GetUserNameW\n RegGetValueW\n OpenSCManagerW\n OpenServiceW\n CloseServiceHandle\n QueryServiceStatus\n QueryServiceStatusEx\n QueryServiceConfigW\n RegOpenKeyExW\n RegOpenKeyExA\n RegOpenKeyA\n RegCreateKeyExA\n RegCreateKeyExW\n RegSetValueExA\n RegSetValueExW\n RegDeleteValueW\n RegDeleteTreeW\n RegDeleteKeyA\n RegDeleteKeyW\n RegDeleteKeyExW\n RegCloseKey\n RegQueryInfoKeyA\n RegQueryInfoKeyW\n RegEnumValueW\n RegEnumKeyW\n RegEnumKeyA\n RegEnumKeyExA\n RegEnumKeyExW\n' > "$tmp/advapi32.def"
printf 'LIBRARY VCRUNTIME140.dll\nEXPORTS\n __std_type_info_name\n __std_type_info_compare\n __std_type_info_destroy_list\n' > "$tmp/rt.def"
printf 'LIBRARY USER32.dll\nEXPORTS\n CharNextA\n CharNextW\n CharNextExA\n CharPrevA\n CharPrevW\n CharPrevExA\n GetWindowThreadProcessId\n RegisterClassExW\n CreateWindowExW\n DestroyWindow\n PostThreadMessageW\n PostMessageW\n PeekMessageW\n GetMessageW\n DispatchMessageW\n MsgWaitForMultipleObjectsEx\n MsgWaitForMultipleObjects\n GetKeyboardLayout\n GetKeyboardLayoutList\n VkKeyScanExW\n VkKeyScanW\n MessageBoxA\n MessageBoxW\n RegisterWindowMessageA\n RegisterWindowMessageW\n RegisterClipboardFormatA\n RegisterClipboardFormatW\n GetClipboardFormatNameW\n' > "$tmp/user32.def"
cat >> "$tmp/user32.def" <<'DEF'
 RegisterRawInputDevices
 GetRegisteredRawInputDevices
 GetRawInputDeviceInfoA
 GetRawInputData
 GetMessagePos
 ToUnicodeEx
 ToUnicode
 DefWindowProcW
 ShowWindow
DEF
printf 'LIBRARY api-ms-win-crt-runtime-l1-1-0.dll\nEXPORTS\n _initialize_onexit_table\n _register_onexit_function\n _execute_onexit_table\n _crt_atexit\n atexit\n _cexit\n _register_thread_local_exe_atexit_callback\n exit\n _exit\n strerror\n strerror_s\n _clearfp\n _controlfp_s\n __fpe_flt_rounds\n _statusfp\n' > "$tmp/util_runtime.def"
printf 'LIBRARY api-ms-win-crt-utility-l1-1-0.dll\nEXPORTS\n qsort\n rand_s\n' > "$tmp/util_utility.def"
printf 'LIBRARY api-ms-win-crt-time-l1-1-0.dll\nEXPORTS\n _time64\n _gmtime64_s\n _localtime64_s\n' > "$tmp/util_time.def"
printf 'LIBRARY api-ms-win-crt-locale-l1-1-0.dll\nEXPORTS\n __initialize_lconv_for_unsigned_char\n _setmbcp\n _getmbcp\n _configthreadlocale\n _create_locale\n _wcreate_locale\n _get_current_locale\n _free_locale\n _lock_locales\n _unlock_locales\n setlocale\n' > "$tmp/locale.def"
printf 'LIBRARY api-ms-win-crt-math-l1-1-0.dll\nEXPORTS\n ceil\n floor\n floorf\n truncf\n _fpclass\n cbrt\n sqrt\n _isnan\n _finite\n _dtest\n _dclass\n powf\n _fdclass\n _fdsign\n round\n log\n log2\n log2f\n exp2\n exp2f\n log10\n exp\n pow\n sin\n cos\n tan\n asin\n acos\n atan\n atan2\n fmod\n sinf\n atan2f\n' > "$tmp/util_math.def"
printf 'LIBRARY api-ms-win-crt-heap-l1-1-0.dll\nEXPORTS\n _aligned_malloc\n _aligned_free\n _msize\n malloc\n realloc\n free\n' > "$tmp/util_heap.def"
cat > "$tmp/rpc.def" <<'DEF'
LIBRARY rpcrt4.dll
EXPORTS
 UuidCreate
 UuidToStringW
 RpcStringFreeW
 RpcStringBindingComposeW
 RpcBindingFromStringBindingW
 RpcBindingToStringBindingW
 RpcBindingFree
 RpcBindingSetAuthInfoW
 RpcMgmtIsServerListening
 I_RpcSendReceive
 I_RpcGetBuffer
 I_RpcFreeBuffer
 RpcBindingInqAuthClientW
 RpcImpersonateClient
 RpcRevertToSelf
 RpcServerUseProtseqEpW
 RpcServerRegisterAuthInfoW
 RpcServerRegisterIf2
 RpcServerUnregisterIf
 RpcMgmtWaitServerListen
 RpcServerListen
 RpcMgmtStopServerListening
 NdrClientCall2
 NdrServerCall2
DEF
python3 "$(dirname "$0")/windows_cabinet.py" > "$tmp/cabinet.inc"
printf 'LIBRARY CABINET.dll\nEXPORTS\n FDICreate @20 NONAME\n FDICopy @22 NONAME\n FDIDestroy @23 NONAME\n' > "$tmp/cabinet.def"
printf 'LIBRARY SETUPAPI.dll\nEXPORTS\n SetupIterateCabinetW\n' > "$tmp/setupapi.def"
for dll in shlwapi setupapi cabinet rpc locale util_heap util_math util_runtime util_time util_utility ucrt string user32 convert vcrt stdio shell32 ole32 advapi32 secur32 normaliz version winhttp wininet rt; do
    llvm-dlltool -m i386:x86-64 -d "$tmp/$dll.def" -l "$tmp/$dll.lib"
done
clang --target=x86_64-pc-windows-msvc -ffreestanding -fno-stack-protector -c "$(dirname "$0")/hello.c" -o "$tmp/hello.obj"
# WXE_JOB_STRESS=1 exercises 30 explicit terminations and 30 job closes
# before the normal ShellExecuteExW checks, with the original wait deadlines.
runtime_flags=()
if [[ ${WXE_JOB_STRESS:-0} == 1 ]]; then
    runtime_flags+=(-DWXE_JOB_STRESS)
fi
clang --target=x86_64-pc-windows-msvc -ffreestanding -fno-stack-protector -I"$tmp" \
    "${runtime_flags[@]}" -c "$(dirname "$0")/windows_runtime.c" -o "$tmp/runtime.obj"
clang --target=x86_64-pc-windows-msvc -ffreestanding -fno-stack-protector -c "$(dirname "$0")/windows_winsock.c" -o "$tmp/winsock.obj"
clang --target=x86_64-pc-windows-msvc -ffreestanding -fno-stack-protector -c "$(dirname "$0")/windows_msi.c" -o "$tmp/msi.obj"
llvm-rc /fo "$tmp/version.res" "$(dirname "$0")/windows_version.rc"
lld-link /entry:mainCRTStartup /subsystem:console /nodefaultlib /out:"$out" "$tmp/version.res" "$tmp/hello.obj" \
    "$tmp/runtime.obj" "$tmp/setupapi.lib" "$tmp/cabinet.lib" "$tmp/winsock.obj" "$tmp/msi.obj" "$tmp/kernel32.lib" "$tmp/ucrt.lib" "$tmp/string.lib" "$tmp/user32.lib" \
    "$tmp/locale.lib" "$tmp/rpc.lib" "$tmp/util_heap.lib" "$tmp/util_math.lib" "$tmp/util_runtime.lib" "$tmp/util_time.lib" "$tmp/util_utility.lib" \
    "$tmp/convert.lib" "$tmp/vcrt.lib" "$tmp/stdio.lib" "$tmp/shell32.lib" "$tmp/ole32.lib" "$tmp/shlwapi.lib" "$tmp/advapi32.lib" "$tmp/secur32.lib" "$tmp/normaliz.lib" "$tmp/version.lib" "$tmp/winhttp.lib" "$tmp/wininet.lib" "$tmp/rt.lib"
clang --target=x86_64-pc-windows-msvc -ffreestanding -fno-stack-protector -c "$(dirname "$0")/dialog.c" -o "$tmp/dialog.obj"
lld-link /entry:mainCRTStartup /subsystem:windows /nodefaultlib /out:"$(dirname "$out")/dialog.exe" "$tmp/dialog.obj" "$tmp/kernel32.lib" "$tmp/user32.lib"

dir=$(dirname "$out")
compile=(clang --target=x86_64-pc-windows-msvc -ffreestanding -fno-stack-protector -c "$(dirname "$0")/windows_dll.c")
"${compile[@]}" -DLIBRARY -o "$tmp/dll.obj"
lld-link /dll /nodefaultlib /entry:dllmain /base:0x100100000 /out:"$dir/adjacent.dll" \
    /implib:"$tmp/adjacent.lib" "$tmp/dll.obj" "$tmp/kernel32.lib"
clang --target=x86_64-pc-windows-msvc -ffreestanding -fno-stack-protector -c "$(dirname "$0")/windows_dependency.c" -o "$tmp/dependency.obj"
lld-link /dll /nodefaultlib /entry:attach /base:0x292000000 /out:"$dir/dependency.dll" \
    /implib:"$tmp/dependency.lib" "$tmp/dependency.obj"
"${compile[@]}" -DLIBRARY -DPLUGIN -o "$tmp/plugin.obj"
lld-link /dll /nodefaultlib /entry:dllmain /base:0x290000000 /out:"$dir/plugin.dll" \
    /implib:"$tmp/plugin.lib" "$tmp/plugin.obj" "$tmp/dependency.lib" "$tmp/kernel32.lib"
lld-link /dll /nodefaultlib /entry:reject /base:0x291000000 /out:"$dir/reject.dll" \
    /implib:"$tmp/reject.lib" "$tmp/dll.obj" "$tmp/kernel32.lib"
clang --target=x86_64-pc-windows-msvc -ffreestanding -fno-stack-protector -DREFUSED_IMPORT -c "$(dirname "$0")/windows_dependency.c" -o "$tmp/refused.obj"
lld-link /dll /nodefaultlib /entry:attach /base:0x293000000 /out:"$dir/blocked.dll" \
    "$tmp/refused.obj" "$tmp/reject.lib"
"${compile[@]}" -o "$tmp/client.obj"
lld-link /entry:mainCRTStartup /subsystem:console /nodefaultlib /out:"$dir/tls.exe" \
    "$tmp/client.obj" "$tmp/adjacent.lib" "$tmp/kernel32.lib" "$tmp/ucrt.lib"

printf 'LIBRARY KERNEL32.dll\nEXPORTS\n GetCommandLineA\n RaiseException\n AddVectoredExceptionHandler\n RemoveVectoredExceptionHandler\n SetUnhandledExceptionFilter\n RtlCaptureContext\n RtlCaptureStackBackTrace\n RtlPcToFileHeader\n RtlLookupFunctionEntry\n RtlVirtualUnwind\n RtlUnwindEx\n' > "$tmp/seh.def"
printf 'LIBRARY VCRUNTIME140.dll\nEXPORTS\n __C_specific_handler\n __std_terminate\n __CxxFrameHandler3\n _CxxThrowException\n __uncaught_exceptions\n __current_exception\n __current_exception_context\n __processing_throw\n __RTDynamicCast\n __RTtypeid\n __AdjustPointer\n __std_exception_copy\n __std_exception_destroy\n' > "$tmp/eh.def"
for dll in seh eh; do
    llvm-dlltool -m i386:x86-64 -d "$tmp/$dll.def" -l "$tmp/$dll.lib"
done
ehflags=(--target=x86_64-pc-windows-msvc -O1 -ffreestanding -fno-stack-protector -fexceptions -funwind-tables)
clang "${ehflags[@]}" -c "$(dirname "$0")/windows_exception.c" -o "$tmp/seh.obj"
clang++ "${ehflags[@]}" -fno-rtti -c "$(dirname "$0")/windows_throw.cpp" -o "$tmp/throw.obj"
clang++ "${ehflags[@]}" -frtti -c "$(dirname "$0")/windows_rtti.cpp" -o "$tmp/rtti.obj"
lld-link /entry:mainCRTStartup /subsystem:console /nodefaultlib /out:"$dir/exceptions.exe" \
    "$tmp/seh.obj" "$tmp/throw.obj" "$tmp/rtti.obj" "$tmp/seh.lib" "$tmp/eh.lib" "$tmp/kernel32.lib"
clang --target=x86_64-pc-windows-msvc -ffreestanding -fno-stack-protector -c \
    "$(dirname "$0")/windows_lifetime.c" -o "$tmp/lifetime.obj"
lld-link /entry:mainCRTStartup /subsystem:console /nodefaultlib /out:"$dir/lifetime.exe" \
    "$tmp/lifetime.obj" "$tmp/kernel32.lib" "$tmp/ucrt.lib"
