use alloc::string::String;
use anyos_std::fs;

use crate::config::WxeConfig;

const DLL_MANIFEST: &str = "\
ntdll.dll
kernelbase.dll
kernel32.dll
msvcrt.dll
ucrtbase.dll
vcruntime140.dll
advapi32.dll
shell32.dll
setupapi.dll
shlwapi.dll
ole32.dll
oleaut32.dll
oleacc.dll
netapi32.dll
bcrypt.dll
msdelta.dll
rstrtmgr.dll
wtsapi32.dll
crypt32.dll
wintrust.dll
api-ms-win-core-fibers-l1-1-1.dll
api-ms-win-core-localization-l1-2-1.dll
api-ms-win-core-localization-obsolete-l1-2-0.dll
api-ms-win-appmodel-runtime-l1-1-2.dll
api-ms-win-security-systemfunctions-l1-1-0.dll
slc.dll
powrprof.dll
sppc.dll
osppc.dll
userenv.dll
api-ms-win-core-path-l1-1-0.dll
combase.dll
api-ms-win-core-winrt-l1-1-0.dll
api-ms-win-core-winrt-string-l1-1-0.dll
api-ms-win-appmodel-runtime-l1-1-0.dll
user32.dll
gdi32.dll
win32u.dll
wxegdi.dll
msimg32.dll
comctl32.dll
riched20.dll
comdlg32.dll
secur32.dll
d2d1.dll
dxgi.dll
d3d11.dll
d3d10_1.dll
dwrite.dll
dwmapi.dll
gdiplus.dll
uxtheme.dll
imm32.dll
winspool.drv
ws2_32.dll
winmm.dll
msi.dll
normaliz.dll
rpcrt4.dll
version.dll
propsys.dll
cryptui.dll
wevtapi.dll
httpapi.dll
winhttp.dll
iphlpapi.dll
urlmon.dll
wininet.dll
api-ms-win-core-file-l1-1-0.dll
api-ms-win-core-processthreads-l1-1-0.dll
api-ms-win-core-memory-l1-1-0.dll
api-ms-win-core-synch-l1-1-0.dll
api-ms-win-core-console-l1-1-0.dll
api-ms-win-core-errorhandling-l1-1-0.dll
api-ms-win-core-libraryloader-l1-2-0.dll
api-ms-win-core-heap-l1-1-0.dll
api-ms-win-core-timezone-l1-1-0.dll
api-ms-win-core-sysinfo-l1-2-1.dll
api-ms-win-core-profile-l1-1-0.dll
api-ms-win-core-string-l1-1-0.dll
api-ms-win-core-localization-l1-2-0.dll
api-ms-win-core-registry-l1-1-0.dll
api-ms-win-core-handle-l1-1-0.dll
api-ms-win-core-namedpipe-l1-1-0.dll
shcore.dll
api-ms-win-shcore-scaling-l1-1-1.dll
";

const DLL_ROUTES: &str = "\
# WXE DLL route manifest v3
# format: dll!export=route
api-ms-win-core-fibers-l1-1-1.dll!FlsAlloc=forward:kernelbase.dll!FlsAlloc
api-ms-win-core-fibers-l1-1-1.dll!FlsFree=forward:kernelbase.dll!FlsFree
api-ms-win-core-fibers-l1-1-1.dll!FlsGetValue=forward:kernelbase.dll!FlsGetValue
api-ms-win-core-fibers-l1-1-1.dll!FlsSetValue=forward:kernelbase.dll!FlsSetValue
api-ms-win-core-localization-l1-2-1.dll!GetLocaleInfoEx=forward:wxegdi.dll!GetLocaleInfoEx
api-ms-win-core-localization-l1-2-1.dll!GetLocaleInfoW=forward:wxegdi.dll!GetLocaleInfoW
api-ms-win-core-localization-l1-2-1.dll!LCMapStringEx=forward:wxegdi.dll!LCMapStringEx
api-ms-win-core-localization-l1-2-1.dll!CompareStringEx=forward:wxegdi.dll!CompareStringEx
api-ms-win-core-localization-l1-2-1.dll!CompareStringW=forward:wxegdi.dll!CompareStringW
api-ms-win-core-localization-l1-2-1.dll!EnumSystemLocalesEx=forward:wxegdi.dll!EnumSystemLocalesEx
api-ms-win-core-localization-l1-2-1.dll!GetUserDefaultLocaleName=forward:wxegdi.dll!GetUserDefaultLocaleName
api-ms-win-core-localization-l1-2-1.dll!GetSystemDefaultLocaleName=forward:wxegdi.dll!GetSystemDefaultLocaleName
api-ms-win-core-localization-l1-2-1.dll!IsValidLocaleName=forward:wxegdi.dll!IsValidLocaleName
api-ms-win-core-localization-l1-2-1.dll!ResolveLocaleName=forward:wxegdi.dll!ResolveLocaleName
api-ms-win-core-localization-l1-2-1.dll!LCIDToLocaleName=forward:wxegdi.dll!LCIDToLocaleName
api-ms-win-core-localization-l1-2-1.dll!LocaleNameToLCID=forward:wxegdi.dll!LocaleNameToLCID
api-ms-win-core-localization-obsolete-l1-2-0.dll!GetUserDefaultLCID=forward:wxegdi.dll!GetUserDefaultLCID
api-ms-win-core-localization-obsolete-l1-2-0.dll!GetSystemDefaultLCID=forward:wxegdi.dll!GetSystemDefaultLCID
api-ms-win-core-localization-obsolete-l1-2-0.dll!GetThreadLocale=forward:wxegdi.dll!GetThreadLocale
api-ms-win-core-localization-obsolete-l1-2-0.dll!IsValidLocale=forward:wxegdi.dll!IsValidLocale
api-ms-win-core-localization-obsolete-l1-2-0.dll!EnumSystemLocalesW=forward:wxegdi.dll!EnumSystemLocalesW
api-ms-win-core-localization-obsolete-l1-2-0.dll!LCMapStringW=forward:wxegdi.dll!LCMapStringW
api-ms-win-core-localization-obsolete-l1-2-0.dll!GetLocaleInfoW=forward:wxegdi.dll!GetLocaleInfoW
api-ms-win-appmodel-runtime-l1-1-2.dll!GetPackagesByPackageFamily=forward:wxegdi.dll!GetPackagesByPackageFamily
api-ms-win-appmodel-runtime-l1-1-2.dll!GetCurrentPackageFamilyName=forward:wxegdi.dll!GetCurrentPackageFamilyName
api-ms-win-appmodel-runtime-l1-1-2.dll!GetCurrentPackageId=forward:wxegdi.dll!GetCurrentPackageId
api-ms-win-appmodel-runtime-l1-1-2.dll!GetCurrentPackageFullName=forward:wxegdi.dll!GetCurrentPackageFullName
api-ms-win-appmodel-runtime-l1-1-2.dll!GetCurrentApplicationUserModelId=forward:wxegdi.dll!GetCurrentApplicationUserModelId
api-ms-win-security-systemfunctions-l1-1-0.dll!SystemFunction036=forward:wxegdi.dll!SystemFunction036
slc.dll!SLGetWindowsInformation=forward:wxegdi.dll!SLGetWindowsInformation
slc.dll!SLGetWindowsInformationDWORD=forward:wxegdi.dll!SLGetWindowsInformationDWORD
slc.dll!SLClose=forward:wxegdi.dll!SLClose
slc.dll!SLGetLicensingStatusInformation=forward:wxegdi.dll!SLGetLicensingStatusInformation
slc.dll!SLGetSLIDList=forward:wxegdi.dll!SLGetSLIDList
slc.dll!SLGetLicenseInformation=forward:wxegdi.dll!SLGetLicenseInformation
slc.dll!SLInstallLicense=forward:wxegdi.dll!SLInstallLicense
slc.dll!SLUninstallLicense=forward:wxegdi.dll!SLUninstallLicense
slc.dll!SLOpen=forward:wxegdi.dll!SLOpen
slc.dll!SLDepositMigrationBlob=forward:wxegdi.dll!SLDepositMigrationBlob
powrprof.dll!PowerDeterminePlatformRole=win32:power:role
powrprof.dll!PowerDeterminePlatformRoleEx=win32:power:role-ex
slc.dll!SLPersistApplicationPolicies=forward:wxegdi.dll!SLPersistApplicationPolicies
slc.dll!SLLoadApplicationPolicies=forward:wxegdi.dll!SLLoadApplicationPolicies
sppc.dll!SLPersistApplicationPolicies=forward:wxegdi.dll!SLPersistApplicationPolicies
sppc.dll!SLLoadApplicationPolicies=forward:wxegdi.dll!SLLoadApplicationPolicies
osppc.dll!SLPersistApplicationPolicies=forward:wxegdi.dll!SLPersistApplicationPolicies
osppc.dll!SLLoadApplicationPolicies=forward:wxegdi.dll!SLLoadApplicationPolicies
sppc.dll!SLClose=forward:wxegdi.dll!SLClose
sppc.dll!SLGetLicensingStatusInformation=forward:wxegdi.dll!SLGetLicensingStatusInformation
sppc.dll!SLGetSLIDList=forward:wxegdi.dll!SLGetSLIDList
sppc.dll!SLGetLicenseInformation=forward:wxegdi.dll!SLGetLicenseInformation
sppc.dll!SLInstallLicense=forward:wxegdi.dll!SLInstallLicense
sppc.dll!SLUninstallLicense=forward:wxegdi.dll!SLUninstallLicense
sppc.dll!SLOpen=forward:wxegdi.dll!SLOpen
sppc.dll!SLDepositMigrationBlob=forward:wxegdi.dll!SLDepositMigrationBlob
userenv.dll!GetProfileType=forward:wxegdi.dll!GetProfileType
userenv.dll!ExpandEnvironmentStringsForUserW=forward:wxegdi.dll!ExpandEnvironmentStringsForUserW
userenv.dll!GetUserProfileDirectoryW=forward:wxegdi.dll!GetUserProfileDirectoryW
api-ms-win-core-path-l1-1-0.dll!PathCchCanonicalize=forward:wxegdi.dll!PathCchCanonicalize
api-ms-win-core-winrt-l1-1-0.dll!RoInitialize=forward:wxegdi.dll!RoInitialize
api-ms-win-core-winrt-l1-1-0.dll!RoUninitialize=forward:wxegdi.dll!RoUninitialize
api-ms-win-core-winrt-l1-1-0.dll!RoGetActivationFactory=forward:wxegdi.dll!RoGetActivationFactory
api-ms-win-core-winrt-l1-1-0.dll!RoActivateInstance=forward:wxegdi.dll!RoActivateInstance
combase.dll!RoInitialize=forward:wxegdi.dll!RoInitialize
combase.dll!RoUninitialize=forward:wxegdi.dll!RoUninitialize
combase.dll!RoGetActivationFactory=forward:wxegdi.dll!RoGetActivationFactory
combase.dll!RoActivateInstance=forward:wxegdi.dll!RoActivateInstance
api-ms-win-core-winrt-string-l1-1-0.dll!WindowsCreateString=forward:wxegdi.dll!WindowsCreateString
api-ms-win-core-winrt-string-l1-1-0.dll!WindowsCreateStringReference=forward:wxegdi.dll!WindowsCreateStringReference
api-ms-win-core-winrt-string-l1-1-0.dll!WindowsDeleteString=forward:wxegdi.dll!WindowsDeleteString
api-ms-win-core-winrt-string-l1-1-0.dll!WindowsDuplicateString=forward:wxegdi.dll!WindowsDuplicateString
api-ms-win-core-winrt-string-l1-1-0.dll!WindowsConcatString=forward:wxegdi.dll!WindowsConcatString
api-ms-win-core-winrt-string-l1-1-0.dll!WindowsGetStringLen=forward:wxegdi.dll!WindowsGetStringLen
api-ms-win-core-winrt-string-l1-1-0.dll!WindowsGetStringRawBuffer=forward:wxegdi.dll!WindowsGetStringRawBuffer
api-ms-win-core-winrt-string-l1-1-0.dll!WindowsIsStringEmpty=forward:wxegdi.dll!WindowsIsStringEmpty
api-ms-win-core-winrt-string-l1-1-0.dll!WindowsStringHasEmbeddedNull=forward:wxegdi.dll!WindowsStringHasEmbeddedNull
api-ms-win-core-winrt-string-l1-1-0.dll!WindowsCompareStringOrdinal=forward:wxegdi.dll!WindowsCompareStringOrdinal
combase.dll!WindowsCreateString=forward:wxegdi.dll!WindowsCreateString
combase.dll!WindowsCreateStringReference=forward:wxegdi.dll!WindowsCreateStringReference
combase.dll!WindowsDeleteString=forward:wxegdi.dll!WindowsDeleteString
combase.dll!WindowsDuplicateString=forward:wxegdi.dll!WindowsDuplicateString
combase.dll!WindowsConcatString=forward:wxegdi.dll!WindowsConcatString
combase.dll!WindowsGetStringLen=forward:wxegdi.dll!WindowsGetStringLen
combase.dll!WindowsGetStringRawBuffer=forward:wxegdi.dll!WindowsGetStringRawBuffer
combase.dll!WindowsIsStringEmpty=forward:wxegdi.dll!WindowsIsStringEmpty
combase.dll!WindowsStringHasEmbeddedNull=forward:wxegdi.dll!WindowsStringHasEmbeddedNull
combase.dll!WindowsCompareStringOrdinal=forward:wxegdi.dll!WindowsCompareStringOrdinal
api-ms-win-appmodel-runtime-l1-1-0.dll!GetPackagesByPackageFamily=forward:wxegdi.dll!GetPackagesByPackageFamily
api-ms-win-appmodel-runtime-l1-1-0.dll!GetCurrentPackageFamilyName=forward:wxegdi.dll!GetCurrentPackageFamilyName
api-ms-win-appmodel-runtime-l1-1-0.dll!GetCurrentPackageId=forward:wxegdi.dll!GetCurrentPackageId
api-ms-win-appmodel-runtime-l1-1-0.dll!GetCurrentPackageFullName=forward:wxegdi.dll!GetCurrentPackageFullName
api-ms-win-appmodel-runtime-l1-1-0.dll!GetCurrentApplicationUserModelId=forward:wxegdi.dll!GetCurrentApplicationUserModelId
kernelbase.dll!GetPackagesByPackageFamily=forward:wxegdi.dll!GetPackagesByPackageFamily
kernelbase.dll!GetCurrentPackageFamilyName=forward:wxegdi.dll!GetCurrentPackageFamilyName
kernelbase.dll!GetCurrentPackageId=forward:wxegdi.dll!GetCurrentPackageId
kernelbase.dll!GetCurrentPackageFullName=forward:wxegdi.dll!GetCurrentPackageFullName
kernelbase.dll!GetCurrentApplicationUserModelId=forward:wxegdi.dll!GetCurrentApplicationUserModelId
kernel32.dll!GetPackagesByPackageFamily=forward:wxegdi.dll!GetPackagesByPackageFamily
kernel32.dll!GetCurrentPackageFamilyName=forward:wxegdi.dll!GetCurrentPackageFamilyName
kernel32.dll!GetCurrentPackageId=forward:wxegdi.dll!GetCurrentPackageId
kernel32.dll!GetCurrentPackageFullName=forward:wxegdi.dll!GetCurrentPackageFullName
kernel32.dll!GetCurrentApplicationUserModelId=forward:wxegdi.dll!GetCurrentApplicationUserModelId
ole32.dll!IIDFromString=forward:wxegdi.dll!IIDFromString
ole32.dll!CLSIDFromString=forward:wxegdi.dll!CLSIDFromString
ole32.dll!CLSIDFromProgID=forward:wxegdi.dll!CLSIDFromProgID
ole32.dll!CoInitializeSecurity=forward:wxegdi.dll!CoInitializeSecurity
ole32.dll!CoQueryAuthenticationServices=forward:wxegdi.dll!CoQueryAuthenticationServices
ole32.dll!CoRegisterClassObject=forward:wxegdi.dll!CoRegisterClassObject
ole32.dll!CoRevokeClassObject=forward:wxegdi.dll!CoRevokeClassObject
ole32.dll!CoRegisterActivationFilter=forward:wxegdi.dll!CoRegisterActivationFilter
ole32.dll!CoGetClassObject=forward:wxegdi.dll!CoGetClassObject
ole32.dll!CoCreateInstance=forward:wxegdi.dll!CoCreateInstance
oleacc.dll!AccessibleObjectFromWindow=forward:wxegdi.dll!AccessibleObjectFromWindow
ole32.dll!CoCreateGuid=win32:guid:create
ole32.dll!OleInitialize=forward:wxegdi.dll!OleInitialize
ole32.dll!OleUninitialize=forward:wxegdi.dll!OleUninitialize
ole32.dll!CoInitializeEx=forward:wxegdi.dll!CoInitializeEx
ole32.dll!CoInitialize=forward:wxegdi.dll!CoInitialize
ole32.dll!CoUninitialize=forward:wxegdi.dll!CoUninitialize
ole32.dll!CoEnableCallCancellation=forward:wxegdi.dll!CoEnableCallCancellation
ole32.dll!CoDisableCallCancellation=forward:wxegdi.dll!CoDisableCallCancellation
ole32.dll!CoCancelCall=forward:wxegdi.dll!CoCancelCall
ole32.dll!CoGetApartmentType=forward:wxegdi.dll!CoGetApartmentType
ole32.dll!GetErrorInfo=forward:wxegdi.dll!GetErrorInfo
ole32.dll!SetErrorInfo=forward:wxegdi.dll!SetErrorInfo
ole32.dll!StringFromGUID2=forward:wxegdi.dll!StringFromGUID2
ole32.dll!StringFromCLSID=forward:wxegdi.dll!StringFromCLSID
ole32.dll!StringFromIID=forward:wxegdi.dll!StringFromIID
ole32.dll!CreateStreamOnHGlobal=forward:wxegdi.dll!CreateStreamOnHGlobal
ole32.dll!GetHGlobalFromStream=forward:wxegdi.dll!GetHGlobalFromStream
ntdll.dll!RtlLookupFunctionEntry=forward:wxegdi.dll!RtlLookupFunctionEntry
ntdll.dll!RtlVirtualUnwind=forward:wxegdi.dll!RtlVirtualUnwind
ntdll.dll!RtlUnwindEx=forward:wxegdi.dll!RtlUnwindEx
ntdll.dll!RtlRaiseException=forward:wxegdi.dll!RtlRaiseException
ntdll.dll!RtlCaptureContext=forward:wxegdi.dll!RtlCaptureContext
ntdll.dll!RtlPcToFileHeader=forward:wxegdi.dll!RtlPcToFileHeader
ntdll.dll!NtTerminateProcess=nt:0x0001
ntdll.dll!ZwTerminateProcess=nt:0x0001
ntdll.dll!NtTerminateThread=nt:0x0002
ntdll.dll!ZwTerminateThread=nt:0x0002
ntdll.dll!NtClose=nt:0x0003
ntdll.dll!ZwClose=nt:0x0003
ntdll.dll!NtReadFile=nt:0x0004
ntdll.dll!ZwReadFile=nt:0x0004
ntdll.dll!NtWriteFile=nt:0x0005
ntdll.dll!ZwWriteFile=nt:0x0005
ntdll.dll!NtDelayExecution=nt:0x0006
ntdll.dll!ZwDelayExecution=nt:0x0006
ntdll.dll!NtQuerySystemTime=nt:0x0007
ntdll.dll!ZwQuerySystemTime=nt:0x0007
ntdll.dll!NtQueryPerformanceCounter=nt:0x0008
ntdll.dll!ZwQueryPerformanceCounter=nt:0x0008
ntdll.dll!NtAllocateVirtualMemory=nt:0x0009
ntdll.dll!ZwAllocateVirtualMemory=nt:0x0009
ntdll.dll!NtFreeVirtualMemory=nt:0x000a
ntdll.dll!ZwFreeVirtualMemory=nt:0x000a
ntdll.dll!NtProtectVirtualMemory=nt:0x000b
ntdll.dll!ZwProtectVirtualMemory=nt:0x000b
ntdll.dll!NtQueryInformationProcess=nt:0x000c
ntdll.dll!ZwQueryInformationProcess=nt:0x000c
ntdll.dll!NtQueryInformationThread=nt:0x000d
ntdll.dll!ZwQueryInformationThread=nt:0x000d
ntdll.dll!NtCreateFile=nt:0x000e
ntdll.dll!ZwCreateFile=nt:0x000e
ntdll.dll!NtOpenFile=nt:0x000f
ntdll.dll!ZwOpenFile=nt:0x000f
ntdll.dll!NtQuerySystemInformation=nt:0x0011
ntdll.dll!ZwQuerySystemInformation=nt:0x0011
ntdll.dll!NtQueryInformationFile=nt:0x0010
ntdll.dll!ZwQueryInformationFile=nt:0x0010
ntdll.dll!RtlGetCurrentPeb=rtl:peb
ntdll.dll!RtlGetVersion=rtl:version
ntdll.dll!RtlInitUnicodeString=rtl:unicode:init
ntdll.dll!RtlValidRelativeSecurityDescriptor=forward:wxegdi.dll!RtlValidRelativeSecurityDescriptor
ntdll.dll!RtlUpcaseUnicodeChar=forward:wxegdi.dll!RtlUpcaseUnicodeChar
ntdll.dll!RtlDosPathNameToNtPathName_U=rtl:path:dos-to-nt
ntdll.dll!RtlInitializeSRWLock=forward:kernelbase.dll!InitializeSRWLock
ntdll.dll!RtlAcquireSRWLockExclusive=forward:kernelbase.dll!AcquireSRWLockExclusive
ntdll.dll!RtlAcquireSRWLockShared=forward:kernelbase.dll!AcquireSRWLockShared
ntdll.dll!RtlReleaseSRWLockExclusive=forward:kernelbase.dll!ReleaseSRWLockExclusive
ntdll.dll!RtlReleaseSRWLockShared=forward:kernelbase.dll!ReleaseSRWLockShared
ntdll.dll!RtlTryAcquireSRWLockExclusive=forward:kernelbase.dll!TryAcquireSRWLockExclusive
ntdll.dll!RtlTryAcquireSRWLockShared=forward:kernelbase.dll!TryAcquireSRWLockShared
ntdll.dll!RtlRunOnceBeginInitialize=forward:wxegdi.dll!RtlRunOnceBeginInitialize
ntdll.dll!RtlRunOnceComplete=forward:wxegdi.dll!RtlRunOnceComplete
ntdll.dll!RtlAllocateHeap=rtl:heap:alloc
ntdll.dll!RtlFreeHeap=rtl:heap:free
ntdll.dll!RtlReAllocateHeap=rtl:heap:realloc
advapi32.dll!OpenSCManagerW=forward:wxegdi.dll!OpenSCManagerW
advapi32.dll!CreateServiceW=forward:wxegdi.dll!CreateServiceW
advapi32.dll!OpenServiceW=forward:wxegdi.dll!OpenServiceW
advapi32.dll!CloseServiceHandle=forward:wxegdi.dll!CloseServiceHandle
advapi32.dll!QueryServiceStatus=forward:wxegdi.dll!QueryServiceStatus
advapi32.dll!QueryServiceStatusEx=forward:wxegdi.dll!QueryServiceStatusEx
advapi32.dll!QueryServiceConfigW=forward:wxegdi.dll!QueryServiceConfigW
advapi32.dll!SetServiceObjectSecurity=forward:wxegdi.dll!SetServiceObjectSecurity
advapi32.dll!QueryServiceObjectSecurity=forward:wxegdi.dll!QueryServiceObjectSecurity
advapi32.dll!ChangeServiceConfig2W=forward:wxegdi.dll!ChangeServiceConfig2W
advapi32.dll!QueryServiceConfig2W=forward:wxegdi.dll!QueryServiceConfig2W
advapi32.dll!StartServiceW=forward:wxegdi.dll!StartServiceW
advapi32.dll!ControlService=forward:wxegdi.dll!ControlService
advapi32.dll!StartServiceCtrlDispatcherW=forward:wxegdi.dll!StartServiceCtrlDispatcherW
advapi32.dll!SetServiceStatus=forward:wxegdi.dll!SetServiceStatus
advapi32.dll!RegisterServiceCtrlHandlerExW=forward:wxegdi.dll!RegisterServiceCtrlHandlerExW
advapi32.dll!RegisterServiceCtrlHandlerW=forward:wxegdi.dll!RegisterServiceCtrlHandlerW
advapi32.dll!RegisterEventSourceW=forward:wxegdi.dll!RegisterEventSourceW
advapi32.dll!DeregisterEventSource=forward:wxegdi.dll!DeregisterEventSource
advapi32.dll!ReportEventW=forward:wxegdi.dll!ReportEventW
advapi32.dll!EventRegister=forward:wxegdi.dll!EventRegister
advapi32.dll!EventUnregister=forward:wxegdi.dll!EventUnregister
advapi32.dll!EventSetInformation=forward:wxegdi.dll!EventSetInformation
advapi32.dll!EventProviderEnabled=forward:wxegdi.dll!EventProviderEnabled
advapi32.dll!EventEnabled=forward:wxegdi.dll!EventEnabled
advapi32.dll!EventWriteTransfer=forward:wxegdi.dll!EventWriteTransfer
advapi32.dll!EventWrite=forward:wxegdi.dll!EventWrite
advapi32.dll!RegOpenKeyW=forward:wxegdi.dll!RegOpenKeyW
advapi32.dll!RegOpenKeyA=forward:wxegdi.dll!RegOpenKeyA
advapi32.dll!RegGetValueW=forward:wxegdi.dll!RegGetValueW
advapi32.dll!RegGetValueA=forward:wxegdi.dll!RegGetValueA
advapi32.dll!RegOpenKeyExW=forward:wxegdi.dll!RegOpenKeyExW
advapi32.dll!RegOpenKeyExA=forward:wxegdi.dll!RegOpenKeyExA
advapi32.dll!RegCreateKeyExA=forward:wxegdi.dll!RegCreateKeyExA
advapi32.dll!RegCreateKeyExW=forward:wxegdi.dll!RegCreateKeyExW
advapi32.dll!RegQueryValueExW=forward:wxegdi.dll!RegQueryValueExW
advapi32.dll!RegQueryValueExA=forward:wxegdi.dll!RegQueryValueExA
advapi32.dll!RegSetValueExA=forward:wxegdi.dll!RegSetValueExA
advapi32.dll!RegSetValueExW=forward:wxegdi.dll!RegSetValueExW
advapi32.dll!RegDeleteTreeW=forward:wxegdi.dll!RegDeleteTreeW
advapi32.dll!RegDeleteKeyA=forward:wxegdi.dll!RegDeleteKeyA
advapi32.dll!RegDeleteKeyW=forward:wxegdi.dll!RegDeleteKeyW
advapi32.dll!RegDeleteKeyExW=forward:wxegdi.dll!RegDeleteKeyExW
advapi32.dll!RegDeleteValueW=forward:wxegdi.dll!RegDeleteValueW
advapi32.dll!RegDeleteValueA=forward:wxegdi.dll!RegDeleteValueA
advapi32.dll!RegEnumKeyExW=forward:wxegdi.dll!RegEnumKeyExW
advapi32.dll!RegEnumValueW=forward:wxegdi.dll!RegEnumValueW
advapi32.dll!RegEnumValueA=forward:wxegdi.dll!RegEnumValueA
advapi32.dll!RegQueryInfoKeyA=forward:wxegdi.dll!RegQueryInfoKeyA
advapi32.dll!RegQueryInfoKeyW=forward:wxegdi.dll!RegQueryInfoKeyW
advapi32.dll!RegCloseKey=forward:wxegdi.dll!RegCloseKey
ucrtbase.dll!terminate=forward:wxegdi.dll!terminate
ucrtbase.dll!set_terminate=forward:wxegdi.dll!set_terminate
ucrtbase.dll!_get_terminate=forward:wxegdi.dll!_get_terminate
ucrtbase.dll!_wcsdup=crt:leaf
ucrtbase.dll!_beginthreadex=win32:thread:create
ucrtbase.dll!_endthreadex=win32:thread:exit
ucrtbase.dll!wcscat=crt:leaf
ucrtbase.dll!strlen=crt:leaf
ucrtbase.dll!strncpy=crt:leaf
ucrtbase.dll!strncmp=crt:leaf
ucrtbase.dll!wcslen=crt:leaf
ucrtbase.dll!wcscpy=crt:leaf
ucrtbase.dll!wcsncpy=crt:leaf
ucrtbase.dll!wcschr=crt:leaf
ucrtbase.dll!wcscmp=crt:leaf
ucrtbase.dll!_wtof=crt:leaf
msvcrt.dll!terminate=forward:wxegdi.dll!terminate
msvcrt.dll!set_terminate=forward:wxegdi.dll!set_terminate
msvcrt.dll!_get_terminate=forward:wxegdi.dll!_get_terminate
msvcrt.dll!_wcsdup=crt:leaf
msvcrt.dll!_beginthreadex=win32:thread:create
msvcrt.dll!_endthreadex=win32:thread:exit
msvcrt.dll!wcscat=crt:leaf
msvcrt.dll!strlen=crt:leaf
msvcrt.dll!strchr=crt:leaf
msvcrt.dll!strrchr=crt:leaf
msvcrt.dll!strcmp=crt:leaf
msvcrt.dll!strcpy=crt:leaf
msvcrt.dll!strncpy=crt:leaf
msvcrt.dll!strcat=crt:leaf
msvcrt.dll!_strdup=crt:leaf
msvcrt.dll!strstr=crt:leaf
msvcrt.dll!_stricmp=crt:leaf
msvcrt.dll!_get_osfhandle=win32:osf-handle
msvcrt.dll!_open_osfhandle=crt:open-handle
msvcrt.dll!_close=crt:close
msvcrt.dll!_fstat64=crt:fstat64
msvcrt.dll!_findfirst64=crt:find-first
msvcrt.dll!_wfindfirst64=crt:find-first-w
msvcrt.dll!_findnext64=crt:find-next
msvcrt.dll!_wfindnext64=crt:find-next-w
msvcrt.dll!_findclose=crt:find-close
msvcrt.dll!fputc=crt:fputc
msvcrt.dll!fputs=crt:leaf
msvcrt.dll!fwrite=crt:fwrite
msvcrt.dll!_getpid=win32:id:process
msvcrt.dll!abort=crt:leaf
msvcrt.dll!strncmp=crt:leaf
msvcrt.dll!wcslen=crt:leaf
msvcrt.dll!wcscpy=crt:leaf
msvcrt.dll!wcsncpy=crt:leaf
msvcrt.dll!wcschr=crt:leaf
msvcrt.dll!wcscmp=crt:leaf
msvcrt.dll!_wtof=crt:leaf
msvcrt.dll!memcpy=ucrt:memcpy
msvcrt.dll!memmove=ucrt:memmove
msvcrt.dll!memcmp=ucrt:memcmp
msvcrt.dll!memchr=crt:leaf
msvcrt.dll!memset=ucrt:memset
# Direct2D software targets use the native WXE GDI surfaces.
d2d1.dll!D2D1CreateFactory=forward:wxegdi.dll!D2D1CreateFactory
d3d11.dll!D3D11CreateDeviceAndSwapChain=forward:wxegdi.dll!D3D11CreateDeviceAndSwapChain
d3d11.dll!D3D11CreateDevice=forward:wxegdi.dll!D3D11CreateDevice
d3d10_1.dll!D3D10CreateDevice1=forward:wxegdi.dll!D3D10CreateDevice1
dxgi.dll!CreateDXGIFactory1=forward:wxegdi.dll!CreateDXGIFactory1
d2d1.dll!D2D1MakeRotateMatrix=crt:leaf
dwrite.dll!DWriteCreateFactory=forward:wxegdi.dll!DWriteCreateFactory
dwmapi.dll!DwmSetWindowAttribute=win32:unsupported
dwmapi.dll!DwmIsCompositionEnabled=forward:wxegdi.dll!DwmIsCompositionEnabled
dwmapi.dll!DwmFlush=forward:wxegdi.dll!DwmFlush
dwmapi.dll!DwmGetWindowAttribute=forward:wxegdi.dll!DwmGetWindowAttribute
gdiplus.dll!GdiplusStartup=forward:wxegdi.dll!GdiplusStartup
gdiplus.dll!GdiplusShutdown=forward:wxegdi.dll!GdiplusShutdown
gdiplus.dll!GdipAlloc=forward:wxegdi.dll!GdipAlloc
gdiplus.dll!GdipFree=forward:wxegdi.dll!GdipFree
gdiplus.dll!GdipCreateSolidFill=forward:wxegdi.dll!GdipCreateSolidFill
gdiplus.dll!GdipCloneBrush=forward:wxegdi.dll!GdipCloneBrush
gdiplus.dll!GdipDeleteBrush=forward:wxegdi.dll!GdipDeleteBrush
gdiplus.dll!GdipLoadImageFromStream=forward:wxegdi.dll!GdipLoadImageFromStream
gdiplus.dll!GdipCreateBitmapFromStream=forward:wxegdi.dll!GdipCreateBitmapFromStream
gdiplus.dll!GdipCreateBitmapFromScan0=forward:wxegdi.dll!GdipCreateBitmapFromScan0
gdiplus.dll!GdipGetImageEncodersSize=forward:wxegdi.dll!GdipGetImageEncodersSize
gdiplus.dll!GdipGetImageEncoders=forward:wxegdi.dll!GdipGetImageEncoders
gdiplus.dll!GdipSaveImageToStream=forward:wxegdi.dll!GdipSaveImageToStream
gdiplus.dll!GdipSaveImageToFile=forward:wxegdi.dll!GdipSaveImageToFile
gdiplus.dll!GdipLoadImageFromFile=forward:wxegdi.dll!GdipLoadImageFromFile
gdiplus.dll!GdipCreateBitmapFromFile=forward:wxegdi.dll!GdipCreateBitmapFromFile
gdiplus.dll!GdipCreateBitmapFromHBITMAP=forward:wxegdi.dll!GdipCreateBitmapFromHBITMAP
gdiplus.dll!GdipCloneImage=forward:wxegdi.dll!GdipCloneImage
gdiplus.dll!GdipGetImageWidth=forward:wxegdi.dll!GdipGetImageWidth
gdiplus.dll!GdipGetImageHeight=forward:wxegdi.dll!GdipGetImageHeight
gdiplus.dll!GdipBitmapGetPixel=forward:wxegdi.dll!GdipBitmapGetPixel
gdiplus.dll!GdipDisposeImage=forward:wxegdi.dll!GdipDisposeImage
gdiplus.dll!GdipGetImageGraphicsContext=forward:wxegdi.dll!GdipGetImageGraphicsContext
gdiplus.dll!GdipCreateFromHDC=forward:wxegdi.dll!GdipCreateFromHDC
gdiplus.dll!GdipDeleteGraphics=forward:wxegdi.dll!GdipDeleteGraphics
gdiplus.dll!GdipSetCompositingQuality=forward:wxegdi.dll!GdipSetCompositingQuality
gdiplus.dll!GdipGetCompositingQuality=forward:wxegdi.dll!GdipGetCompositingQuality
gdiplus.dll!GdipFillEllipseI=forward:wxegdi.dll!GdipFillEllipseI
gdiplus.dll!GdipSetSmoothingMode=forward:wxegdi.dll!GdipSetSmoothingMode
gdiplus.dll!GdipGetSmoothingMode=forward:wxegdi.dll!GdipGetSmoothingMode
gdiplus.dll!GdipSetInterpolationMode=forward:wxegdi.dll!GdipSetInterpolationMode
gdiplus.dll!GdipGetInterpolationMode=forward:wxegdi.dll!GdipGetInterpolationMode
gdiplus.dll!GdipSetCompositingMode=forward:wxegdi.dll!GdipSetCompositingMode
gdiplus.dll!GdipGetCompositingMode=forward:wxegdi.dll!GdipGetCompositingMode
gdiplus.dll!GdipSetTextRenderingHint=forward:wxegdi.dll!GdipSetTextRenderingHint
gdiplus.dll!GdipGetTextRenderingHint=forward:wxegdi.dll!GdipGetTextRenderingHint
gdiplus.dll!GdipSetPageUnit=forward:wxegdi.dll!GdipSetPageUnit
gdiplus.dll!GdipGetPageUnit=forward:wxegdi.dll!GdipGetPageUnit
gdiplus.dll!GdipDrawImageRectI=forward:wxegdi.dll!GdipDrawImageRectI
gdiplus.dll!GdipFillRectangleI=forward:wxegdi.dll!GdipFillRectangleI
uxtheme.dll!IsThemeActive=stub:zero
uxtheme.dll!IsAppThemed=stub:zero
uxtheme.dll!OpenThemeData=stub:zero
uxtheme.dll!SetWindowTheme=win32:unsupported
imm32.dll!ImmDisableIME=forward:wxegdi.dll!ImmDisableIME
imm32.dll!ImmGetContext=stub:zero
imm32.dll!ImmAssociateContext=stub:zero
imm32.dll!ImmGetProperty=stub:zero
imm32.dll!ImmReleaseContext=stub:zero
winspool.drv!EnumPrintersW=crt:leaf
winspool.drv!GetDefaultPrinterW=crt:leaf
winspool.drv!OpenPrinterW=stub:zero
winspool.drv!ClosePrinter=stub:zero
winspool.drv!GetPrinterW=stub:zero
vcruntime140.dll!__CxxFrameHandler3=forward:wxegdi.dll!__CxxFrameHandler3
vcruntime140.dll!__C_specific_handler=forward:wxegdi.dll!__C_specific_handler
vcruntime140.dll!__std_terminate=forward:wxegdi.dll!__std_terminate
vcruntime140.dll!__current_exception=forward:wxegdi.dll!__current_exception
vcruntime140.dll!__current_exception_context=forward:wxegdi.dll!__current_exception_context
vcruntime140.dll!__processing_throw=forward:wxegdi.dll!__processing_throw
vcruntime140.dll!__uncaught_exceptions=forward:wxegdi.dll!__uncaught_exceptions
vcruntime140.dll!__uncaught_exception=forward:wxegdi.dll!__uncaught_exception
vcruntime140.dll!_CxxThrowException=forward:wxegdi.dll!_CxxThrowException
vcruntime140.dll!__RTtypeid=forward:wxegdi.dll!__RTtypeid
vcruntime140.dll!__RTDynamicCast=forward:wxegdi.dll!__RTDynamicCast
vcruntime140.dll!__AdjustPointer=forward:wxegdi.dll!__AdjustPointer
vcruntime140.dll!__std_exception_copy=forward:wxegdi.dll!__std_exception_copy
vcruntime140.dll!__std_exception_destroy=forward:wxegdi.dll!__std_exception_destroy
vcruntime140.dll!memcpy=ucrt:memcpy
vcruntime140.dll!memmove=ucrt:memmove
vcruntime140.dll!memcmp=ucrt:memcmp
vcruntime140.dll!memchr=crt:leaf
vcruntime140.dll!strchr=crt:leaf
vcruntime140.dll!strrchr=crt:leaf
ucrtbase.dll!strchr=crt:leaf
ucrtbase.dll!strrchr=crt:leaf
api-ms-win-crt-string-l1-1-0.dll!strchr=crt:leaf
api-ms-win-crt-string-l1-1-0.dll!strrchr=crt:leaf
vcruntime140.dll!wcschr=crt:leaf
vcruntime140.dll!wcsrchr=forward:wxegdi.dll!wcsrchr
vcruntime140.dll!__std_type_info_name=forward:wxegdi.dll!__std_type_info_name
vcruntime140.dll!__std_type_info_compare=forward:wxegdi.dll!__std_type_info_compare
vcruntime140.dll!__std_type_info_destroy_list=forward:wxegdi.dll!__std_type_info_destroy_list
msvcrt.dll!strerror=forward:wxegdi.dll!strerror
msvcrt.dll!strerror_s=forward:wxegdi.dll!strerror_s
msvcrt.dll!_clearfp=forward:wxegdi.dll!_clearfp
msvcrt.dll!_statusfp=forward:wxegdi.dll!_statusfp
ucrtbase.dll!strerror=forward:wxegdi.dll!strerror
ucrtbase.dll!strerror_s=forward:wxegdi.dll!strerror_s
ucrtbase.dll!_clearfp=forward:wxegdi.dll!_clearfp
ucrtbase.dll!_statusfp=forward:wxegdi.dll!_statusfp
api-ms-win-crt-runtime-l1-1-0.dll!strerror=forward:wxegdi.dll!strerror
api-ms-win-crt-runtime-l1-1-0.dll!strerror_s=forward:wxegdi.dll!strerror_s
api-ms-win-crt-runtime-l1-1-0.dll!_clearfp=forward:wxegdi.dll!_clearfp
api-ms-win-crt-runtime-l1-1-0.dll!_statusfp=forward:wxegdi.dll!_statusfp
msvcrt.dll!qsort=forward:wxegdi.dll!qsort
ucrtbase.dll!qsort=forward:wxegdi.dll!qsort
api-ms-win-crt-utility-l1-1-0.dll!qsort=forward:wxegdi.dll!qsort
msvcrt.dll!ceil=forward:wxegdi.dll!ceil
msvcrt.dll!floor=forward:wxegdi.dll!floor
msvcrt.dll!floorf=forward:wxegdi.dll!floorf
msvcrt.dll!sqrt=forward:wxegdi.dll!sqrt
msvcrt.dll!_isnan=forward:wxegdi.dll!_isnan
msvcrt.dll!_fdclass=forward:wxegdi.dll!_fdclass
msvcrt.dll!_fdsign=forward:wxegdi.dll!_fdsign
msvcrt.dll!round=forward:wxegdi.dll!round
msvcrt.dll!log=forward:wxegdi.dll!log
msvcrt.dll!log10=forward:wxegdi.dll!log10
msvcrt.dll!exp=forward:wxegdi.dll!exp
msvcrt.dll!pow=forward:wxegdi.dll!pow
ucrtbase.dll!ceil=forward:wxegdi.dll!ceil
ucrtbase.dll!floor=forward:wxegdi.dll!floor
ucrtbase.dll!floorf=forward:wxegdi.dll!floorf
ucrtbase.dll!sqrt=forward:wxegdi.dll!sqrt
ucrtbase.dll!_isnan=forward:wxegdi.dll!_isnan
ucrtbase.dll!_fdclass=forward:wxegdi.dll!_fdclass
ucrtbase.dll!_fdsign=forward:wxegdi.dll!_fdsign
ucrtbase.dll!round=forward:wxegdi.dll!round
ucrtbase.dll!log=forward:wxegdi.dll!log
ucrtbase.dll!log10=forward:wxegdi.dll!log10
ucrtbase.dll!exp=forward:wxegdi.dll!exp
ucrtbase.dll!pow=forward:wxegdi.dll!pow
api-ms-win-crt-math-l1-1-0.dll!ceil=forward:wxegdi.dll!ceil
api-ms-win-crt-math-l1-1-0.dll!floor=forward:wxegdi.dll!floor
api-ms-win-crt-math-l1-1-0.dll!floorf=forward:wxegdi.dll!floorf
api-ms-win-crt-math-l1-1-0.dll!sqrt=forward:wxegdi.dll!sqrt
api-ms-win-crt-math-l1-1-0.dll!_isnan=forward:wxegdi.dll!_isnan
api-ms-win-crt-math-l1-1-0.dll!_fdclass=forward:wxegdi.dll!_fdclass
api-ms-win-crt-math-l1-1-0.dll!_fdsign=forward:wxegdi.dll!_fdsign
api-ms-win-crt-math-l1-1-0.dll!round=forward:wxegdi.dll!round
api-ms-win-crt-math-l1-1-0.dll!log=forward:wxegdi.dll!log
api-ms-win-crt-math-l1-1-0.dll!log10=forward:wxegdi.dll!log10
api-ms-win-crt-math-l1-1-0.dll!exp=forward:wxegdi.dll!exp
api-ms-win-crt-math-l1-1-0.dll!pow=forward:wxegdi.dll!pow
msvcrt.dll!strtod=forward:wxegdi.dll!strtod
msvcrt.dll!wcstod=forward:wxegdi.dll!wcstod
ucrtbase.dll!strtod=forward:wxegdi.dll!strtod
ucrtbase.dll!wcstod=forward:wxegdi.dll!wcstod
api-ms-win-crt-convert-l1-1-0.dll!strtod=forward:wxegdi.dll!strtod
api-ms-win-crt-convert-l1-1-0.dll!wcstod=forward:wxegdi.dll!wcstod
msvcrt.dll!rand_s=forward:wxegdi.dll!rand_s
ucrtbase.dll!rand_s=forward:wxegdi.dll!rand_s
api-ms-win-crt-utility-l1-1-0.dll!rand_s=forward:wxegdi.dll!rand_s
msvcrt.dll!_time64=forward:wxegdi.dll!_time64
msvcrt.dll!_gmtime64_s=forward:wxegdi.dll!_gmtime64_s
msvcrt.dll!_localtime64_s=forward:wxegdi.dll!_localtime64_s
ucrtbase.dll!_time64=forward:wxegdi.dll!_time64
ucrtbase.dll!_gmtime64_s=forward:wxegdi.dll!_gmtime64_s
ucrtbase.dll!_localtime64_s=forward:wxegdi.dll!_localtime64_s
ucrtbase.dll!_Strftime=forward:wxegdi.dll!_Strftime
ucrtbase.dll!strftime=forward:wxegdi.dll!strftime
api-ms-win-crt-time-l1-1-0.dll!_time64=forward:wxegdi.dll!_time64
api-ms-win-crt-time-l1-1-0.dll!_gmtime64_s=forward:wxegdi.dll!_gmtime64_s
api-ms-win-crt-time-l1-1-0.dll!_localtime64_s=forward:wxegdi.dll!_localtime64_s
api-ms-win-crt-time-l1-1-0.dll!_Strftime=forward:wxegdi.dll!_Strftime
api-ms-win-crt-time-l1-1-0.dll!strftime=forward:wxegdi.dll!strftime
ucrtbase.dll!ceilf=crt:leaf
api-ms-win-crt-time-l1-1-0.dll!wcsftime=forward:wxegdi.dll!wcsftime
ucrtbase.dll!wcsftime=forward:wxegdi.dll!wcsftime
msvcrt.dll!wcsftime=forward:wxegdi.dll!wcsftime
api-ms-win-crt-time-l1-1-0.dll!_ftime64=crt:ftime64
api-ms-win-crt-time-l1-1-0.dll!_ftime64_s=crt:ftime64
msvcrt.dll!ceilf=crt:leaf
vcruntime140.dll!memset=ucrt:memset
msvcrt.dll!_aligned_malloc=forward:wxegdi.dll!_aligned_malloc
msvcrt.dll!_aligned_free=forward:wxegdi.dll!_aligned_free
msvcrt.dll!malloc=ucrt:malloc
msvcrt.dll!_msize=forward:wxegdi.dll!_msize
msvcrt.dll!calloc=ucrt:calloc
msvcrt.dll!free=ucrt:free
msvcrt.dll!realloc=ucrt:realloc
msvcrt.dll!exit=ucrt:exit
msvcrt.dll!__getmainargs=crt:getmainargs
msvcrt.dll!__wgetmainargs=crt:wgetmainargs
msvcrt.dll!_errno=ucrt:errno-ptr
msvcrt.dll!_initterm=ucrt:initterm
msvcrt.dll!__iob_func=ucrt:iob
msvcrt.dll!localeconv=crt:localeconv
api-ms-win-crt-string-l1-1-0.dll!isalpha=forward:wxegdi.dll!isalpha
api-ms-win-crt-string-l1-1-0.dll!isalnum=forward:wxegdi.dll!isalnum
api-ms-win-crt-string-l1-1-0.dll!isdigit=forward:wxegdi.dll!isdigit
api-ms-win-crt-string-l1-1-0.dll!isxdigit=forward:wxegdi.dll!isxdigit
api-ms-win-crt-string-l1-1-0.dll!islower=forward:wxegdi.dll!islower
api-ms-win-crt-string-l1-1-0.dll!isupper=forward:wxegdi.dll!isupper
api-ms-win-crt-string-l1-1-0.dll!iscntrl=forward:wxegdi.dll!iscntrl
api-ms-win-crt-string-l1-1-0.dll!isprint=forward:wxegdi.dll!isprint
api-ms-win-crt-string-l1-1-0.dll!ispunct=forward:wxegdi.dll!ispunct
api-ms-win-crt-string-l1-1-0.dll!isspace=forward:wxegdi.dll!isspace
api-ms-win-crt-string-l1-1-0.dll!iswalpha=forward:wxegdi.dll!iswalpha
api-ms-win-crt-string-l1-1-0.dll!iswalnum=forward:wxegdi.dll!iswalnum
api-ms-win-crt-string-l1-1-0.dll!iswdigit=forward:wxegdi.dll!iswdigit
api-ms-win-crt-string-l1-1-0.dll!iswxdigit=forward:wxegdi.dll!iswxdigit
api-ms-win-crt-string-l1-1-0.dll!iswspace=forward:wxegdi.dll!iswspace
api-ms-win-crt-string-l1-1-0.dll!towlower=forward:wxegdi.dll!towlower
api-ms-win-crt-string-l1-1-0.dll!towupper=forward:wxegdi.dll!towupper
api-ms-win-crt-string-l1-1-0.dll!wcstok_s=forward:wxegdi.dll!wcstok_s
api-ms-win-crt-string-l1-1-0.dll!wcsncmp=forward:wxegdi.dll!wcsncmp
api-ms-win-crt-string-l1-1-0.dll!wcsnlen=forward:wxegdi.dll!wcsnlen
api-ms-win-crt-string-l1-1-0.dll!_wcsnicmp=forward:wxegdi.dll!_wcsnicmp
api-ms-win-crt-string-l1-1-0.dll!_strnicmp=forward:wxegdi.dll!_strnicmp
api-ms-win-crt-string-l1-1-0.dll!strcpy_s=forward:wxegdi.dll!strcpy_s
api-ms-win-crt-string-l1-1-0.dll!strcat_s=forward:wxegdi.dll!strcat_s
api-ms-win-crt-string-l1-1-0.dll!strcspn=forward:wxegdi.dll!strcspn
api-ms-win-crt-string-l1-1-0.dll!strspn=forward:wxegdi.dll!strspn
api-ms-win-crt-string-l1-1-0.dll!strncat_s=forward:wxegdi.dll!strncat_s
api-ms-win-crt-string-l1-1-0.dll!wcsncat_s=forward:wxegdi.dll!wcsncat_s
api-ms-win-crt-string-l1-1-0.dll!wmemcpy_s=forward:wxegdi.dll!wmemcpy_s
ucrtbase.dll!isalpha=forward:wxegdi.dll!isalpha
ucrtbase.dll!isalnum=forward:wxegdi.dll!isalnum
ucrtbase.dll!isdigit=forward:wxegdi.dll!isdigit
ucrtbase.dll!isxdigit=forward:wxegdi.dll!isxdigit
ucrtbase.dll!islower=forward:wxegdi.dll!islower
ucrtbase.dll!isupper=forward:wxegdi.dll!isupper
ucrtbase.dll!iscntrl=forward:wxegdi.dll!iscntrl
ucrtbase.dll!isprint=forward:wxegdi.dll!isprint
ucrtbase.dll!ispunct=forward:wxegdi.dll!ispunct
ucrtbase.dll!isspace=forward:wxegdi.dll!isspace
ucrtbase.dll!iswalpha=forward:wxegdi.dll!iswalpha
ucrtbase.dll!iswalnum=forward:wxegdi.dll!iswalnum
ucrtbase.dll!iswdigit=forward:wxegdi.dll!iswdigit
ucrtbase.dll!iswxdigit=forward:wxegdi.dll!iswxdigit
ucrtbase.dll!iswspace=forward:wxegdi.dll!iswspace
ucrtbase.dll!towlower=forward:wxegdi.dll!towlower
ucrtbase.dll!towupper=forward:wxegdi.dll!towupper
ucrtbase.dll!wcstok_s=forward:wxegdi.dll!wcstok_s
ucrtbase.dll!wcsncmp=forward:wxegdi.dll!wcsncmp
ucrtbase.dll!wcsnlen=forward:wxegdi.dll!wcsnlen
ucrtbase.dll!_wcsnicmp=forward:wxegdi.dll!_wcsnicmp
ucrtbase.dll!_strnicmp=forward:wxegdi.dll!_strnicmp
ucrtbase.dll!strcpy_s=forward:wxegdi.dll!strcpy_s
ucrtbase.dll!strcat_s=forward:wxegdi.dll!strcat_s
ucrtbase.dll!strcspn=forward:wxegdi.dll!strcspn
ucrtbase.dll!strspn=forward:wxegdi.dll!strspn
api-ms-win-crt-filesystem-l1-1-0.dll!_access=forward:wxegdi.dll!_access
api-ms-win-crt-environment-l1-1-0.dll!_wdupenv_s=forward:wxegdi.dll!_wdupenv_s
ucrtbase.dll!_wdupenv_s=forward:wxegdi.dll!_wdupenv_s
msvcrt.dll!_wdupenv_s=forward:wxegdi.dll!_wdupenv_s
api-ms-win-crt-filesystem-l1-1-0.dll!_waccess=forward:wxegdi.dll!_waccess
ucrtbase.dll!_access=forward:wxegdi.dll!_access
ucrtbase.dll!_waccess=forward:wxegdi.dll!_waccess
msvcrt.dll!_access=forward:wxegdi.dll!_access
msvcrt.dll!_waccess=forward:wxegdi.dll!_waccess
ucrtbase.dll!_wsplitpath_s=forward:wxegdi.dll!_wsplitpath_s
ucrtbase.dll!strncat_s=forward:wxegdi.dll!strncat_s
ucrtbase.dll!wcsncat_s=forward:wxegdi.dll!wcsncat_s
ucrtbase.dll!wmemcpy_s=forward:wxegdi.dll!wmemcpy_s
api-ms-win-crt-string-l1-1-0.dll!_wcsdup=crt:leaf
api-ms-win-crt-string-l1-1-0.dll!_strdup=crt:leaf
api-ms-win-crt-string-l1-1-0.dll!wcsncpy_s=forward:wxegdi.dll!wcsncpy_s
api-ms-win-crt-string-l1-1-0.dll!_wcsupr_s=forward:wxegdi.dll!_wcsupr_s
api-ms-win-crt-string-l1-1-0.dll!_wcslwr_s=forward:wxegdi.dll!_wcslwr_s
api-ms-win-crt-string-l1-1-0.dll!strncpy_s=forward:wxegdi.dll!strncpy_s
api-ms-win-crt-string-l1-1-0.dll!strnlen=forward:wxegdi.dll!strnlen
ucrtbase.dll!strncpy_s=forward:wxegdi.dll!strncpy_s
ucrtbase.dll!strnlen=forward:wxegdi.dll!strnlen
ucrtbase.dll!_ui64toa_s=forward:wxegdi.dll!_ui64toa_s
api-ms-win-crt-string-l1-1-0.dll!wcscpy_s=forward:wxegdi.dll!wcscpy_s
api-ms-win-crt-string-l1-1-0.dll!wcscat_s=forward:wxegdi.dll!wcscat_s
api-ms-win-crt-string-l1-1-0.dll!_stricmp=crt:leaf
api-ms-win-crt-string-l1-1-0.dll!tolower=crt:leaf
api-ms-win-crt-string-l1-1-0.dll!toupper=crt:leaf
ucrtbase.dll!tolower=crt:leaf
ucrtbase.dll!toupper=crt:leaf
msvcrt.dll!tolower=crt:leaf
msvcrt.dll!toupper=crt:leaf
api-ms-win-crt-string-l1-1-0.dll!_wcsicmp=forward:wxegdi.dll!_wcsicmp
api-ms-win-crt-string-l1-1-0.dll!wcscmp=crt:leaf
api-ms-win-crt-string-l1-1-0.dll!strcmp=crt:leaf
api-ms-win-crt-string-l1-1-0.dll!strncmp=crt:leaf
ucrtbase.dll!_wtol=forward:wxegdi.dll!_wtol
ucrtbase.dll!strtol=forward:wxegdi.dll!strtol
ucrtbase.dll!strtoul=forward:wxegdi.dll!strtoul
ucrtbase.dll!strtoll=forward:wxegdi.dll!strtoll
ucrtbase.dll!strtoull=forward:wxegdi.dll!strtoull
ucrtbase.dll!wcstol=forward:wxegdi.dll!wcstol
ucrtbase.dll!wcstoul=forward:wxegdi.dll!wcstoul
ucrtbase.dll!wcstoll=forward:wxegdi.dll!wcstoll
ucrtbase.dll!wcstoull=forward:wxegdi.dll!wcstoull
ucrtbase.dll!_strtoi64=forward:wxegdi.dll!_strtoi64
ucrtbase.dll!_strtoui64=forward:wxegdi.dll!_strtoui64
ucrtbase.dll!_wcstoi64=forward:wxegdi.dll!_wcstoi64
ucrtbase.dll!_wcstoui64=forward:wxegdi.dll!_wcstoui64
ucrtbase.dll!atoi=forward:wxegdi.dll!atoi
ucrtbase.dll!atol=forward:wxegdi.dll!atol
ucrtbase.dll!atoll=forward:wxegdi.dll!atoll
ucrtbase.dll!_atoi64=forward:wxegdi.dll!_atoi64
ucrtbase.dll!_wtoi=forward:wxegdi.dll!_wtoi
ucrtbase.dll!_wtoi64=forward:wxegdi.dll!_wtoi64
ucrtbase.dll!_itow_s=forward:wxegdi.dll!_itow_s
ucrtbase.dll!_ltow_s=forward:wxegdi.dll!_ltow_s
ucrtbase.dll!_ultow_s=forward:wxegdi.dll!_ultow_s
ucrtbase.dll!_i64tow_s=forward:wxegdi.dll!_i64tow_s
ucrtbase.dll!_ui64tow_s=forward:wxegdi.dll!_ui64tow_s
ucrtbase.dll!_itoa_s=forward:wxegdi.dll!_itoa_s
ucrtbase.dll!_ultoa_s=forward:wxegdi.dll!_ultoa_s
ucrtbase.dll!_i64toa_s=forward:wxegdi.dll!_i64toa_s
ucrtbase.dll!_stricmp=crt:leaf
ucrtbase.dll!_wcsicmp=forward:wxegdi.dll!_wcsicmp
ucrtbase.dll!wcscpy_s=forward:wxegdi.dll!wcscpy_s
ucrtbase.dll!wcscat_s=forward:wxegdi.dll!wcscat_s
ucrtbase.dll!wcsncpy_s=forward:wxegdi.dll!wcsncpy_s
ucrtbase.dll!_wcsupr_s=forward:wxegdi.dll!_wcsupr_s
ucrtbase.dll!_wcslwr_s=forward:wxegdi.dll!_wcslwr_s
ucrtbase.dll!_get_wide_winmain_command_line=forward:wxegdi.dll!_get_wide_winmain_command_line
ucrtbase.dll!_get_narrow_winmain_command_line=forward:wxegdi.dll!_get_narrow_winmain_command_line
ucrtbase.dll!__p___argc=ucrt:argc-ptr
ucrtbase.dll!__p__commode=ucrt:commode
ucrtbase.dll!__p__fmode=ucrt:fmode
ucrtbase.dll!_set_fmode=crt:leaf
ucrtbase.dll!_set_app_type=crt:leaf
ucrtbase.dll!_query_app_type=crt:leaf
ucrtbase.dll!__acrt_iob_func=crt:leaf
ucrtbase.dll!_get_stream_buffer_pointers=crt:leaf
ucrtbase.dll!fputc=crt:fputc
ucrtbase.dll!fputs=crt:leaf
ucrtbase.dll!fwrite=crt:fwrite
ucrtbase.dll!_get_osfhandle=win32:osf-handle
ucrtbase.dll!_open_osfhandle=crt:open-handle
ucrtbase.dll!_close=crt:close
ucrtbase.dll!_fstat64=crt:fstat64
ucrtbase.dll!__p___argv=ucrt:argv-ptr
ucrtbase.dll!__p___wargv=ucrt:wargv-ptr
ucrtbase.dll!_errno=ucrt:errno-ptr
ucrtbase.dll!_get_initial_narrow_environment=ucrt:narrow-env-get
ucrtbase.dll!_get_initial_wide_environment=ucrt:wide-env-get
ucrtbase.dll!__stdio_common_vfprintf=crt:vfprintf
ucrtbase.dll!__stdio_common_vswprintf=forward:wxegdi.dll!__stdio_common_vswprintf
ucrtbase.dll!__stdio_common_vswprintf_s=forward:wxegdi.dll!__stdio_common_vswprintf_s
ucrtbase.dll!__stdio_common_vsnwprintf_s=forward:wxegdi.dll!__stdio_common_vsnwprintf_s
ucrtbase.dll!__stdio_common_vsprintf=forward:wxegdi.dll!__stdio_common_vsprintf
ucrtbase.dll!__stdio_common_vsprintf_s=forward:wxegdi.dll!__stdio_common_vsprintf_s
ucrtbase.dll!__stdio_common_vsnprintf_s=forward:wxegdi.dll!__stdio_common_vsnprintf_s
ucrtbase.dll!__stdio_common_vsscanf=forward:wxegdi.dll!__stdio_common_vsscanf
ucrtbase.dll!__stdio_common_vswscanf=forward:wxegdi.dll!__stdio_common_vswscanf
ucrtbase.dll!_initterm=ucrt:initterm
ucrtbase.dll!_initterm_e=ucrt:initterm-e
ucrtbase.dll!_initialize_onexit_table=forward:wxegdi.dll!_initialize_onexit_table
ucrtbase.dll!_register_onexit_function=forward:wxegdi.dll!_register_onexit_function
ucrtbase.dll!_execute_onexit_table=forward:wxegdi.dll!_execute_onexit_table
ucrtbase.dll!_crt_atexit=forward:wxegdi.dll!_crt_atexit
ucrtbase.dll!atexit=forward:wxegdi.dll!atexit
ucrtbase.dll!_register_thread_local_exe_atexit_callback=forward:wxegdi.dll!_register_thread_local_exe_atexit_callback
ucrtbase.dll!_cexit=forward:wxegdi.dll!_cexit
ucrtbase.dll!exit=forward:wxegdi.dll!exit
ucrtbase.dll!_exit=forward:wxegdi.dll!_exit
ucrtbase.dll!abort=crt:leaf
api-ms-win-crt-heap-l1-1-0.dll!malloc=ucrt:malloc
api-ms-win-crt-heap-l1-1-0.dll!_msize=forward:wxegdi.dll!_msize
api-ms-win-crt-heap-l1-1-0.dll!calloc=ucrt:calloc
api-ms-win-crt-heap-l1-1-0.dll!realloc=ucrt:realloc
api-ms-win-crt-heap-l1-1-0.dll!free=ucrt:free
ucrtbase.dll!malloc=ucrt:malloc
ucrtbase.dll!_msize=forward:wxegdi.dll!_msize
ucrtbase.dll!calloc=ucrt:calloc
ucrtbase.dll!realloc=ucrt:realloc
ucrtbase.dll!free=ucrt:free
ucrtbase.dll!memcpy=ucrt:memcpy
ucrtbase.dll!memmove=ucrt:memmove
ucrtbase.dll!memset=ucrt:memset
ucrtbase.dll!memcmp=ucrt:memcmp
ucrtbase.dll!memchr=crt:leaf
ole32.dll!CoTaskMemFree=ucrt:free
ole32.dll!CoTaskMemAlloc=ucrt:malloc
ole32.dll!CoGetMalloc=forward:wxegdi.dll!CoGetMalloc
ole32.dll!CoTaskMemRealloc=forward:wxegdi.dll!CoTaskMemRealloc
setupapi.dll!SetupIterateCabinetW=forward:wxegdi.dll!SetupIterateCabinetW
shell32.dll!Shell_NotifyIconW=forward:wxegdi.dll!Shell_NotifyIconW
shell32.dll!Shell_NotifyIconA=forward:wxegdi.dll!Shell_NotifyIconA
shell32.dll!SHCreateDirectory=forward:wxegdi.dll!SHCreateDirectory
shell32.dll!SHGetKnownFolderPath=forward:wxegdi.dll!SHGetKnownFolderPath
shell32.dll!ShellExecuteExW=forward:wxegdi.dll!ShellExecuteExW
shell32.dll!ShellExecuteExA=forward:wxegdi.dll!ShellExecuteExA
shell32.dll!SHGetFolderPathA=forward:wxegdi.dll!SHGetFolderPathA
shell32.dll!SHGetFolderPathW=forward:wxegdi.dll!SHGetFolderPathW
shell32.dll!SHGetSpecialFolderPathA=forward:wxegdi.dll!SHGetSpecialFolderPathA
shell32.dll!SHGetSpecialFolderPathW=forward:wxegdi.dll!SHGetSpecialFolderPathW
shell32.dll!CommandLineToArgvW=win32:argv-w
kernel32.dll!RtlLookupFunctionEntry=forward:wxegdi.dll!RtlLookupFunctionEntry
kernel32.dll!RtlVirtualUnwind=forward:wxegdi.dll!RtlVirtualUnwind
kernel32.dll!RtlUnwindEx=forward:wxegdi.dll!RtlUnwindEx
kernel32.dll!RtlCaptureContext=forward:wxegdi.dll!RtlCaptureContext
kernel32.dll!RtlPcToFileHeader=forward:wxegdi.dll!RtlPcToFileHeader
kernel32.dll!RaiseException=forward:wxegdi.dll!RaiseException
kernel32.dll!SetUnhandledExceptionFilter=forward:wxegdi.dll!SetUnhandledExceptionFilter
kernel32.dll!UnhandledExceptionFilter=forward:wxegdi.dll!UnhandledExceptionFilter
kernel32.dll!CreateDirectoryW=win32:file:mkdir
kernel32.dll!RemoveDirectoryW=win32:file:rmdir
kernelbase.dll!RemoveDirectoryW=win32:file:rmdir
kernel32.dll!GetTempPathW=win32:file:temp-path
# WXE launches desktop accounts. Their TEMP and TMP point at the same guest directory.
kernelbase.dll!GetTempPath2W=win32:file:temp-path
kernel32.dll!GetTempPath2W=forward:kernelbase.dll!GetTempPath2W
kernel32.dll!GetTempFileNameW=win32:file:temp-file
kernel32.dll!MoveFileExW=win32:file:move-ex
kernel32.dll!DeleteFileW=win32:file:delete-w
kernel32.dll!ReplaceFileW=win32:file:replace-w
kernel32.dll!lstrlenA=forward:wxegdi.dll!lstrlenA
kernel32.dll!lstrlenW=forward:wxegdi.dll!lstrlenW
kernel32.dll!GetCPInfo=forward:wxegdi.dll!GetCPInfo
kernel32.dll!GetCPInfoExW=forward:wxegdi.dll!GetCPInfoExW
kernel32.dll!IsValidCodePage=forward:wxegdi.dll!IsValidCodePage
kernel32.dll!LocalFree=win32:local-free
kernel32.dll!GetStartupInfoA=win32:startup-info-w
kernel32.dll!GetStartupInfoW=win32:startup-info-w
kernelbase.dll!RaiseException=forward:wxegdi.dll!RaiseException
kernelbase.dll!SetUnhandledExceptionFilter=forward:wxegdi.dll!SetUnhandledExceptionFilter
kernelbase.dll!UnhandledExceptionFilter=forward:wxegdi.dll!UnhandledExceptionFilter
kernel32.dll!WxeExitProcess=win32:process:exit
kernelbase.dll!ExitProcess=forward:wxegdi.dll!WxeDispatchExit
kernelbase.dll!GetCommandLineA=win32:process:cmdline-a
kernelbase.dll!GetCommandLineW=win32:process:cmdline-w
kernelbase.dll!GetEnvironmentStringsA=win32:env:block-a
kernelbase.dll!GetEnvironmentStringsW=win32:env:block-w
kernelbase.dll!ExpandEnvironmentStringsW=win32:env:expand-w
kernelbase.dll!FreeEnvironmentStringsA=win32:env:free
kernelbase.dll!FreeEnvironmentStringsW=win32:env:free
kernelbase.dll!GetCurrentProcess=win32:pseudo:process
kernelbase.dll!IsProcessorFeaturePresent=forward:wxegdi.dll!IsProcessorFeaturePresent
kernel32.dll!IsProcessorFeaturePresent=forward:wxegdi.dll!IsProcessorFeaturePresent
kernelbase.dll!IsWow64Process=forward:wxegdi.dll!IsWow64Process
kernel32.dll!IsWow64Process=forward:wxegdi.dll!IsWow64Process
kernelbase.dll!GetVersionExW=forward:wxegdi.dll!GetVersionExW
kernel32.dll!GetVersionExW=forward:wxegdi.dll!GetVersionExW
kernel32.dll!GetProductInfo=forward:wxegdi.dll!GetProductInfo
kernelbase.dll!GetProductInfo=forward:wxegdi.dll!GetProductInfo
kernel32.dll!VerSetConditionMask=forward:wxegdi.dll!VerSetConditionMask
kernel32.dll!VerifyVersionInfoW=forward:wxegdi.dll!VerifyVersionInfoW
kernel32.dll!GetSystemDefaultLangID=forward:wxegdi.dll!GetSystemDefaultLangID
kernel32.dll!GetUserDefaultLangID=forward:wxegdi.dll!GetUserDefaultLangID
kernel32.dll!GetSystemDefaultUILanguage=forward:wxegdi.dll!GetSystemDefaultUILanguage
kernel32.dll!GetUserDefaultUILanguage=forward:wxegdi.dll!GetUserDefaultUILanguage
kernel32.dll!GetUserDefaultLCID=forward:wxegdi.dll!GetUserDefaultLCID
kernel32.dll!GetSystemDefaultLCID=forward:wxegdi.dll!GetSystemDefaultLCID
kernel32.dll!LCIDToLocaleName=forward:wxegdi.dll!LCIDToLocaleName
kernel32.dll!LocaleNameToLCID=forward:wxegdi.dll!LocaleNameToLCID
kernel32.dll!GetSystemDefaultLocaleName=forward:wxegdi.dll!GetSystemDefaultLocaleName
kernel32.dll!GetUserDefaultLocaleName=forward:wxegdi.dll!GetUserDefaultLocaleName
kernel32.dll!GetThreadLocale=forward:wxegdi.dll!GetThreadLocale
kernel32.dll!GetSystemPreferredUILanguages=forward:wxegdi.dll!GetSystemPreferredUILanguages
kernel32.dll!GetUserPreferredUILanguages=forward:wxegdi.dll!GetUserPreferredUILanguages
kernel32.dll!IsValidLocaleName=forward:wxegdi.dll!IsValidLocaleName
kernel32.dll!GetLocaleInfoEx=forward:wxegdi.dll!GetLocaleInfoEx
kernel32.dll!GetUserGeoID=forward:wxegdi.dll!GetUserGeoID
kernel32.dll!IsValidLocale=forward:wxegdi.dll!IsValidLocale
kernel32.dll!ResolveLocaleName=forward:wxegdi.dll!ResolveLocaleName
kernel32.dll!EnumSystemLocalesW=forward:wxegdi.dll!EnumSystemLocalesW
kernel32.dll!EnumSystemLocalesEx=forward:wxegdi.dll!EnumSystemLocalesEx
kernel32.dll!GetLocaleInfoW=forward:wxegdi.dll!GetLocaleInfoW
kernel32.dll!AreFileApisANSI=forward:wxegdi.dll!AreFileApisANSI
kernel32.dll!GetStringTypeW=forward:wxegdi.dll!GetStringTypeW
kernel32.dll!GetStringTypeExW=forward:wxegdi.dll!GetStringTypeExW
kernel32.dll!LCMapStringEx=forward:wxegdi.dll!LCMapStringEx
kernel32.dll!LCMapStringW=forward:wxegdi.dll!LCMapStringW
kernel32.dll!IdnToAscii=forward:wxegdi.dll!IdnToAscii
kernel32.dll!IdnToUnicode=forward:wxegdi.dll!IdnToUnicode
normaliz.dll!IdnToAscii=forward:wxegdi.dll!IdnToAscii
normaliz.dll!IdnToUnicode=forward:wxegdi.dll!IdnToUnicode
rpcrt4.dll!UuidCreate=forward:wxegdi.dll!UuidCreate
rpcrt4.dll!UuidToStringW=forward:wxegdi.dll!UuidToStringW
rpcrt4.dll!RpcStringFreeW=forward:wxegdi.dll!RpcStringFreeW
rpcrt4.dll!RpcStringBindingComposeW=forward:wxegdi.dll!RpcStringBindingComposeW
rpcrt4.dll!RpcBindingFromStringBindingW=forward:wxegdi.dll!RpcBindingFromStringBindingW
rpcrt4.dll!RpcBindingToStringBindingW=forward:wxegdi.dll!RpcBindingToStringBindingW
rpcrt4.dll!RpcBindingSetOption=forward:wxegdi.dll!RpcBindingSetOption
rpcrt4.dll!RpcBindingInqOption=forward:wxegdi.dll!RpcBindingInqOption
rpcrt4.dll!RpcBindingFree=forward:wxegdi.dll!RpcBindingFree
rpcrt4.dll!RpcBindingSetAuthInfoW=forward:wxegdi.dll!RpcBindingSetAuthInfoW
rpcrt4.dll!RpcMgmtIsServerListening=forward:wxegdi.dll!RpcMgmtIsServerListening
rpcrt4.dll!I_RpcSendReceive=forward:wxegdi.dll!I_RpcSendReceive
rpcrt4.dll!I_RpcGetBuffer=forward:wxegdi.dll!I_RpcGetBuffer
rpcrt4.dll!I_RpcFreeBuffer=forward:wxegdi.dll!I_RpcFreeBuffer
rpcrt4.dll!RpcBindingInqAuthClientW=forward:wxegdi.dll!RpcBindingInqAuthClientW
rpcrt4.dll!RpcImpersonateClient=forward:wxegdi.dll!RpcImpersonateClient
rpcrt4.dll!RpcRevertToSelf=forward:wxegdi.dll!RpcRevertToSelf
rpcrt4.dll!RpcServerUseProtseqEpW=forward:wxegdi.dll!RpcServerUseProtseqEpW
rpcrt4.dll!RpcServerRegisterAuthInfoW=forward:wxegdi.dll!RpcServerRegisterAuthInfoW
rpcrt4.dll!RpcServerRegisterIf2=forward:wxegdi.dll!RpcServerRegisterIf2
rpcrt4.dll!RpcServerRegisterIf3=forward:wxegdi.dll!RpcServerRegisterIf3
rpcrt4.dll!RpcServerUnregisterIf=forward:wxegdi.dll!RpcServerUnregisterIf
rpcrt4.dll!RpcMgmtWaitServerListen=forward:wxegdi.dll!RpcMgmtWaitServerListen
rpcrt4.dll!RpcServerListen=forward:wxegdi.dll!RpcServerListen
rpcrt4.dll!RpcMgmtStopServerListening=forward:wxegdi.dll!RpcMgmtStopServerListening
rpcrt4.dll!NdrClientCall2=forward:wxegdi.dll!NdrClientCall2
rpcrt4.dll!NdrServerCall2=forward:wxegdi.dll!NdrServerCall2
version.dll!GetFileVersionInfoSizeW=forward:wxegdi.dll!GetFileVersionInfoSizeW
version.dll!GetFileVersionInfoSizeA=forward:wxegdi.dll!GetFileVersionInfoSizeA
version.dll!GetFileVersionInfoW=forward:wxegdi.dll!GetFileVersionInfoW
version.dll!GetFileVersionInfoA=forward:wxegdi.dll!GetFileVersionInfoA
version.dll!GetFileVersionInfoSizeExW=forward:wxegdi.dll!GetFileVersionInfoSizeExW
version.dll!GetFileVersionInfoSizeExA=forward:wxegdi.dll!GetFileVersionInfoSizeExA
version.dll!GetFileVersionInfoExW=forward:wxegdi.dll!GetFileVersionInfoExW
version.dll!GetFileVersionInfoExA=forward:wxegdi.dll!GetFileVersionInfoExA
version.dll!VerQueryValueW=forward:wxegdi.dll!VerQueryValueW
version.dll!VerQueryValueA=forward:wxegdi.dll!VerQueryValueA
kernelbase.dll!GetCurrentThread=win32:pseudo:thread
kernelbase.dll!OpenProcess=win32:process:open
kernelbase.dll!GetProcessId=win32:process:id
kernelbase.dll!GetCurrentProcessId=win32:id:process
kernelbase.dll!DisableThreadLibraryCalls=win32:thread:disable-calls
kernelbase.dll!OpenThread=win32:thread:open
kernelbase.dll!CreateThread=win32:thread:create
kernelbase.dll!FreeLibrary=win32:module:free
kernelbase.dll!FreeLibraryAndExitThread=win32:module:free-exit
kernelbase.dll!ExitThread=win32:thread:exit
kernelbase.dll!ResumeThread=win32:thread:resume
kernelbase.dll!InitializeSRWLock=crt:leaf
kernelbase.dll!AcquireSRWLockExclusive=crt:leaf
kernelbase.dll!AcquireSRWLockShared=crt:leaf
kernelbase.dll!TryAcquireSRWLockExclusive=crt:leaf
kernelbase.dll!TryAcquireSRWLockShared=crt:leaf
kernelbase.dll!ReleaseSRWLockExclusive=crt:leaf
kernelbase.dll!ReleaseSRWLockShared=crt:leaf
kernelbase.dll!InitializeCriticalSection=crt:leaf
kernelbase.dll!InitializeCriticalSectionAndSpinCount=crt:leaf
kernelbase.dll!EnterCriticalSection=crt:leaf
kernelbase.dll!TryEnterCriticalSection=crt:leaf
kernelbase.dll!LeaveCriticalSection=crt:leaf
kernelbase.dll!SleepConditionVariableSRW=crt:leaf
kernelbase.dll!SleepConditionVariableCS=crt:leaf
kernelbase.dll!InitializeCriticalSectionEx=win32:cs:init-ex
kernelbase.dll!DeleteCriticalSection=win32:cs:delete
kernelbase.dll!InitializeConditionVariable=win32:cv:init
kernelbase.dll!WakeConditionVariable=win32:cv:wake
kernelbase.dll!WakeAllConditionVariable=win32:cv:broadcast
kernelbase.dll!GetThreadPriority=win32:thread:get-priority
kernelbase.dll!SetThreadPriority=win32:thread:set-priority
kernelbase.dll!GetExitCodeThread=win32:thread:status
kernelbase.dll!GetCurrentThreadId=win32:id:thread
kernelbase.dll!GetCurrentDirectoryW=win32:dir:get-w
kernelbase.dll!SetCurrentDirectoryW=win32:dir:set-w
kernelbase.dll!GetModuleHandleExA=win32:module:handle-ex-a
kernelbase.dll!GetModuleHandleExW=win32:module:handle-ex-w
kernelbase.dll!GetModuleHandleA=win32:module:handle-a
kernelbase.dll!GetModuleHandleW=win32:module:handle-w
kernelbase.dll!GetProcAddress=win32:module:proc
kernelbase.dll!LoadLibraryA=win32:module:load-a
kernelbase.dll!LoadLibraryExA=forward:wxegdi.dll!LoadLibraryExA
kernelbase.dll!LoadLibraryW=win32:module:load-w
kernelbase.dll!LoadLibraryExW=win32:module:load-ex-w
kernelbase.dll!GetStdHandle=win32:console:std-handle
kernelbase.dll!SetStdHandle=win32:console:set-std-handle
kernelbase.dll!CreateFileA=win32:file:create-a
kernelbase.dll!CreateFileW=win32:file:create-w
kernel32.dll!WxeSpawnChild=win32:child:spawn
kernel32.dll!WxePollIdle=win32:child:idle
kernel32.dll!WxePollChild=win32:child:poll
kernel32.dll!CreateProcessW=forward:wxegdi.dll!CreateProcessW
kernel32.dll!CreateProcessA=forward:wxegdi.dll!CreateProcessA
kernel32.dll!GetPriorityClass=forward:wxegdi.dll!GetPriorityClass
kernel32.dll!GetExitCodeProcess=forward:wxegdi.dll!GetExitCodeProcess
kernel32.dll!WxePipe=win32:pipe:create
kernel32.dll!WxeLicenseStart=win32:license:start
kernel32.dll!WxeMsiStart=win32:msi:start
kernel32.dll!WxeHttpStart=win32:http:start
kernel32.dll!WxeNetworkInfo=win32:net:info
iphlpapi.dll!GetAdaptersInfo=forward:wxegdi.dll!GetAdaptersInfo
urlmon.dll!CoInternetCreateSecurityManager=forward:wxegdi.dll!CoInternetCreateSecurityManager
wininet.dll!InternetQueryOptionW=forward:wxegdi.dll!InternetQueryOptionW
wininet.dll!InternetSetStatusCallbackW=forward:wxegdi.dll!InternetSetStatusCallbackW
wininet.dll!InternetSetStatusCallbackA=forward:wxegdi.dll!InternetSetStatusCallbackA
wininet.dll!InternetOpenW=forward:wxegdi.dll!InternetOpenW
wininet.dll!InternetOpenUrlW=forward:wxegdi.dll!InternetOpenUrlW
wininet.dll!InternetCloseHandle=forward:wxegdi.dll!InternetCloseHandle
wininet.dll!InternetConnectA=forward:wxegdi.dll!InternetConnectA
wininet.dll!HttpOpenRequestA=forward:wxegdi.dll!HttpOpenRequestA
wininet.dll!HttpAddRequestHeadersA=forward:wxegdi.dll!HttpAddRequestHeadersA
wininet.dll!HttpSendRequestW=forward:wxegdi.dll!HttpSendRequestW
wininet.dll!InternetReadFile=forward:wxegdi.dll!InternetReadFile
wininet.dll!HttpQueryInfoA=forward:wxegdi.dll!HttpQueryInfoA
wininet.dll!InternetCrackUrlA=forward:wxegdi.dll!InternetCrackUrlA
wininet.dll!InternetCrackUrlW=forward:wxegdi.dll!InternetCrackUrlW
propsys.dll!VariantToString=forward:wxegdi.dll!VariantToString
cryptui.dll!CryptUIDlgSelectCertificateFromStore=forward:wxegdi.dll!CryptUIDlgSelectCertificateFromStore
wevtapi.dll!EvtQuery=forward:wxegdi.dll!EvtQuery
wevtapi.dll!EvtClose=forward:wxegdi.dll!EvtClose
wevtapi.dll!EvtCreateRenderContext=forward:wxegdi.dll!EvtCreateRenderContext
wevtapi.dll!EvtNext=forward:wxegdi.dll!EvtNext
wevtapi.dll!EvtRender=forward:wxegdi.dll!EvtRender
httpapi.dll!HttpInitialize=forward:wxegdi.dll!HttpInitialize
httpapi.dll!HttpTerminate=forward:wxegdi.dll!HttpTerminate
httpapi.dll!HttpCreateServerSession=forward:wxegdi.dll!HttpCreateServerSession
httpapi.dll!HttpCloseServerSession=forward:wxegdi.dll!HttpCloseServerSession
httpapi.dll!HttpCreateUrlGroup=forward:wxegdi.dll!HttpCreateUrlGroup
httpapi.dll!HttpCloseUrlGroup=forward:wxegdi.dll!HttpCloseUrlGroup
httpapi.dll!HttpCreateRequestQueue=forward:wxegdi.dll!HttpCreateRequestQueue
httpapi.dll!HttpCloseRequestQueue=forward:wxegdi.dll!HttpCloseRequestQueue
httpapi.dll!HttpShutdownRequestQueue=forward:wxegdi.dll!HttpShutdownRequestQueue
httpapi.dll!HttpAddUrlToUrlGroup=forward:wxegdi.dll!HttpAddUrlToUrlGroup
httpapi.dll!HttpSetUrlGroupProperty=forward:wxegdi.dll!HttpSetUrlGroupProperty
httpapi.dll!HttpReceiveHttpRequest=forward:wxegdi.dll!HttpReceiveHttpRequest
httpapi.dll!HttpSendHttpResponse=forward:wxegdi.dll!HttpSendHttpResponse
winhttp.dll!WinHttpGetIEProxyConfigForCurrentUser=forward:wxegdi.dll!WinHttpGetIEProxyConfigForCurrentUser
winhttp.dll!WinHttpCrackUrl=forward:wxegdi.dll!WinHttpCrackUrl
kernel32.dll!LocalAlloc=forward:wxegdi.dll!LocalAlloc
kernel32.dll!LocalReAlloc=forward:wxegdi.dll!LocalReAlloc
kernel32.dll!GlobalAlloc=forward:wxegdi.dll!GlobalAlloc
kernel32.dll!GlobalFree=forward:wxegdi.dll!GlobalFree
kernel32.dll!GlobalReAlloc=forward:wxegdi.dll!GlobalReAlloc
kernel32.dll!GlobalLock=forward:wxegdi.dll!GlobalLock
kernel32.dll!GlobalUnlock=forward:wxegdi.dll!GlobalUnlock
kernel32.dll!GlobalFlags=forward:wxegdi.dll!GlobalFlags
kernel32.dll!GlobalSize=forward:wxegdi.dll!GlobalSize
kernel32.dll!GlobalHandle=forward:wxegdi.dll!GlobalHandle
winhttp.dll!WinHttpCloseHandle=forward:wxegdi.dll!WinHttpCloseHandle
winhttp.dll!WinHttpOpen=forward:wxegdi.dll!WinHttpOpen
winhttp.dll!WinHttpConnect=forward:wxegdi.dll!WinHttpConnect
winhttp.dll!WinHttpOpenRequest=forward:wxegdi.dll!WinHttpOpenRequest
winhttp.dll!WinHttpSetTimeouts=forward:wxegdi.dll!WinHttpSetTimeouts
winhttp.dll!WinHttpAddRequestHeaders=forward:wxegdi.dll!WinHttpAddRequestHeaders
winhttp.dll!WinHttpSetStatusCallback=forward:wxegdi.dll!WinHttpSetStatusCallback
winhttp.dll!WinHttpSetOption=forward:wxegdi.dll!WinHttpSetOption
winhttp.dll!WinHttpQueryOption=forward:wxegdi.dll!WinHttpQueryOption
winhttp.dll!WinHttpSendRequest=forward:wxegdi.dll!WinHttpSendRequest
winhttp.dll!WinHttpReceiveResponse=forward:wxegdi.dll!WinHttpReceiveResponse
winhttp.dll!WinHttpQueryDataAvailable=forward:wxegdi.dll!WinHttpQueryDataAvailable
winhttp.dll!WinHttpReadData=forward:wxegdi.dll!WinHttpReadData
winhttp.dll!WinHttpQueryHeaders=forward:wxegdi.dll!WinHttpQueryHeaders
kernel32.dll!WxeDescriptor=win32:pipe:descriptor
kernel32.dll!WxePeek=win32:pipe:peek
kernel32.dll!WxeReadFile=win32:file:read
kernelbase.dll!ReadFile=forward:wxegdi.dll!WxeDispatchRead
kernel32.dll!CreatePipe=forward:wxegdi.dll!CreatePipe
kernel32.dll!GetHandleInformation=forward:wxegdi.dll!GetHandleInformation
kernel32.dll!SetHandleInformation=forward:wxegdi.dll!SetHandleInformation
kernel32.dll!PeekNamedPipe=forward:wxegdi.dll!PeekNamedPipe
kernelbase.dll!WriteFile=win32:file:write
kernelbase.dll!LockFile=win32:file:lockfile
kernel32.dll!LockFile=forward:kernelbase.dll!LockFile
kernelbase.dll!UnlockFile=win32:file:unlockfile
kernel32.dll!UnlockFile=forward:kernelbase.dll!UnlockFile
kernelbase.dll!LockFileEx=win32:file:lockfileex
kernel32.dll!LockFileEx=forward:kernelbase.dll!LockFileEx
kernelbase.dll!UnlockFileEx=win32:file:unlockfileex
kernel32.dll!UnlockFileEx=forward:kernelbase.dll!UnlockFileEx
kernelbase.dll!FlushFileBuffers=win32:file:flush
kernel32.dll!FlushFileBuffers=forward:kernelbase.dll!FlushFileBuffers
kernelbase.dll!GetOverlappedResult=win32:file:result
kernel32.dll!WxeCloseHandle=win32:handle:close
kernelbase.dll!CloseHandle=forward:wxegdi.dll!WxeDispatchClose
kernelbase.dll!GetFileInformationByHandleEx=win32:file:handle-info-ex
kernelbase.dll!GetFileTime=forward:wxegdi.dll!GetFileTime
kernelbase.dll!CompareFileTime=forward:wxegdi.dll!CompareFileTime
kernelbase.dll!GetFileInformationByHandle=win32:file:handle-info
kernelbase.dll!GetFileAttributesExW=win32:file:attr-ex-w
kernelbase.dll!GetDriveTypeA=win32:file:drive-a
kernelbase.dll!GetDriveTypeW=win32:file:drive-w
kernelbase.dll!GetDiskFreeSpaceA=win32:file:disk-clusters-a
kernelbase.dll!GetDiskFreeSpaceW=win32:file:disk-clusters-w
kernelbase.dll!SetFileTime=win32:file:set-time
kernelbase.dll!GetVolumeInformationW=win32:file:volume-w
kernelbase.dll!GetDiskFreeSpaceExW=win32:file:disk-space-w
kernelbase.dll!FormatMessageA=forward:wxegdi.dll!FormatMessageA
kernelbase.dll!FormatMessageW=forward:wxegdi.dll!FormatMessageW
kernelbase.dll!SearchPathW=forward:wxegdi.dll!SearchPathW
kernelbase.dll!GetFullPathNameW=win32:file:full-path-w
kernelbase.dll!GetLongPathNameW=win32:file:long-path-w
kernelbase.dll!DeviceIoControl=win32:file:device-control
kernelbase.dll!GetFileType=win32:file:type
kernelbase.dll!GetShortPathNameA=forward:wxegdi.dll!GetShortPathNameA
kernelbase.dll!GetShortPathNameW=forward:wxegdi.dll!GetShortPathNameW
kernelbase.dll!GetFileAttributesA=win32:file:attributes-a
kernelbase.dll!SetFileAttributesA=win32:file:set-attributes-a
kernelbase.dll!SetFileAttributesW=win32:file:set-attributes-w
kernelbase.dll!GetFileAttributesW=win32:file:attributes-w
kernelbase.dll!GetFileSize=win32:file:size
kernelbase.dll!CreateFileMappingA=win32:file:section
kernelbase.dll!CreateFileMappingW=win32:file:section
kernelbase.dll!FlushViewOfFile=win32:file:flush-view
kernelbase.dll!MapViewOfFile=win32:file:map
kernelbase.dll!UnmapViewOfFile=win32:file:unmap
kernelbase.dll!SetEndOfFile=win32:file:end
kernelbase.dll!FindNextFileW=win32:file:find-next-w
kernelbase.dll!FindFirstFileW=win32:file:find-first-w
kernelbase.dll!FindFirstFileExW=forward:wxegdi.dll!FindFirstFileExW
kernelbase.dll!CopyFileExW=forward:wxegdi.dll!CopyFileExW
kernelbase.dll!CreateSymbolicLinkW=win32:file:symbolic-link-w
kernelbase.dll!CreateHardLinkW=win32:file:hard-link-w
kernelbase.dll!CopyFileW=forward:wxegdi.dll!CopyFileW
kernelbase.dll!FindClose=win32:file:find-close
kernelbase.dll!MultiByteToWideChar=win32:text:to-wide
kernelbase.dll!WideCharToMultiByte=win32:text:from-wide
kernelbase.dll!lstrcmpW=win32:text:compare-w
kernelbase.dll!GetFileSizeEx=win32:file:size-ex
kernelbase.dll!SetFilePointer=win32:file:pointer
kernelbase.dll!SetFilePointerEx=win32:file:pointer-ex
kernelbase.dll!Sleep=win32:time:sleep
kernelbase.dll!InitOnceBeginInitialize=forward:wxegdi.dll!InitOnceBeginInitialize
kernelbase.dll!InitOnceComplete=forward:wxegdi.dll!InitOnceComplete
kernelbase.dll!InitOnceExecuteOnce=forward:wxegdi.dll!InitOnceExecuteOnce
kernelbase.dll!QueryPerformanceCounter=win32:time:qpc
kernelbase.dll!GetTickCount=forward:wxegdi.dll!GetTickCount
kernelbase.dll!GetTickCount64=forward:wxegdi.dll!GetTickCount64
kernelbase.dll!QueryPerformanceFrequency=win32:time:qpf
kernelbase.dll!GetProcessTimes=win32:time:process
kernelbase.dll!GetThreadTimes=win32:time:thread
kernelbase.dll!GetSystemTimeAsFileTime=win32:time:filetime
# As on PE32, use the best available guest UTC clock (currently milliseconds).
kernelbase.dll!GetSystemTimePreciseAsFileTime=win32:time:filetime
kernel32.dll!GetSystemTimePreciseAsFileTime=forward:kernelbase.dll!GetSystemTimePreciseAsFileTime
kernelbase.dll!VirtualAlloc=win32:memory:alloc
kernelbase.dll!VirtualFree=win32:memory:free
kernelbase.dll!VirtualProtect=win32:memory:protect
kernelbase.dll!HeapCreate=win32:heap:create
kernelbase.dll!HeapDestroy=win32:heap:destroy
kernelbase.dll!HeapAlloc=win32:heap:alloc
kernelbase.dll!HeapFree=win32:heap:free
kernelbase.dll!HeapReAlloc=win32:heap:realloc
kernelbase.dll!HeapSize=forward:wxegdi.dll!HeapSize
kernelbase.dll!GetProcessHeap=win32:heap:process
kernelbase.dll!GetLastError=win32:last-error:get
kernelbase.dll!SetLastError=win32:last-error:set
kernelbase.dll!GetSystemInfo=win32:system:info
kernelbase.dll!GlobalMemoryStatusEx=forward:wxegdi.dll!GlobalMemoryStatusEx
kernelbase.dll!GetPhysicallyInstalledSystemMemory=forward:wxegdi.dll!GetPhysicallyInstalledSystemMemory
kernelbase.dll!GetSystemPowerStatus=forward:wxegdi.dll!GetSystemPowerStatus
kernelbase.dll!GetNativeSystemInfo=win32:system:info
kernelbase.dll!CreateMutexA=win32:mutex:create
kernelbase.dll!CreateMutexW=win32:mutex:create-w
kernelbase.dll!CreateMutexExA=win32:mutex:create-ex
kernelbase.dll!CreateMutexExW=win32:mutex:create-ex-w
kernelbase.dll!OpenMutexA=win32:mutex:open
kernelbase.dll!OpenMutexW=win32:mutex:open-w
kernelbase.dll!ReleaseMutex=win32:mutex:release
kernelbase.dll!CreateSemaphoreA=win32:semaphore:create
kernelbase.dll!CreateSemaphoreW=win32:semaphore:create-w
kernelbase.dll!CreateSemaphoreExA=win32:semaphore:create-ex
kernelbase.dll!CreateSemaphoreExW=win32:semaphore:create-ex-w
kernelbase.dll!OpenSemaphoreA=win32:semaphore:open
kernelbase.dll!OpenSemaphoreW=win32:semaphore:open-w
kernelbase.dll!ReleaseSemaphore=win32:semaphore:release
kernelbase.dll!CreateEventA=win32:event:create
kernelbase.dll!CreateEventW=win32:event:create-w
kernelbase.dll!CreateEventExA=win32:event:create-ex
kernelbase.dll!CreateEventExW=win32:event:create-ex-w
kernelbase.dll!OpenEventA=win32:event:open
kernelbase.dll!OpenEventW=win32:event:open-w
kernelbase.dll!SetEvent=win32:event:set
kernelbase.dll!ResetEvent=win32:event:reset
kernelbase.dll!DuplicateHandle=win32:handle:duplicate
kernel32.dll!WxeWaitForSingleObject=win32:handle:wait
kernel32.dll!WxeWaitAll=win32:handle:wait-all
kernelbase.dll!WaitForSingleObject=forward:wxegdi.dll!WaitForSingleObject
kernelbase.dll!WaitForSingleObjectEx=forward:wxegdi.dll!WaitForSingleObjectEx
kernelbase.dll!CreateIoCompletionPort=forward:wxegdi.dll!CreateIoCompletionPort
kernelbase.dll!PostQueuedCompletionStatus=forward:wxegdi.dll!PostQueuedCompletionStatus
kernelbase.dll!GetQueuedCompletionStatus=forward:wxegdi.dll!GetQueuedCompletionStatus
kernelbase.dll!CreateWaitableTimerA=forward:wxegdi.dll!CreateWaitableTimerA
kernelbase.dll!CreateWaitableTimerW=forward:wxegdi.dll!CreateWaitableTimerW
kernelbase.dll!SetWaitableTimer=forward:wxegdi.dll!SetWaitableTimer
kernelbase.dll!SetWaitableTimerEx=forward:wxegdi.dll!SetWaitableTimerEx
kernelbase.dll!CancelWaitableTimer=forward:wxegdi.dll!CancelWaitableTimer
kernelbase.dll!CreateThreadpool=forward:wxegdi.dll!CreateThreadpool
kernelbase.dll!SetThreadpoolThreadMinimum=forward:wxegdi.dll!SetThreadpoolThreadMinimum
kernelbase.dll!SetThreadpoolThreadMaximum=forward:wxegdi.dll!SetThreadpoolThreadMaximum
kernelbase.dll!CloseThreadpool=forward:wxegdi.dll!CloseThreadpool
kernelbase.dll!CreateThreadpoolCleanupGroup=forward:wxegdi.dll!CreateThreadpoolCleanupGroup
kernelbase.dll!CreateThreadpoolWork=forward:wxegdi.dll!CreateThreadpoolWork
kernelbase.dll!SubmitThreadpoolWork=forward:wxegdi.dll!SubmitThreadpoolWork
kernelbase.dll!WaitForThreadpoolWorkCallbacks=forward:wxegdi.dll!WaitForThreadpoolWorkCallbacks
kernelbase.dll!CloseThreadpoolWork=forward:wxegdi.dll!CloseThreadpoolWork
kernelbase.dll!CloseThreadpoolCleanupGroupMembers=forward:wxegdi.dll!CloseThreadpoolCleanupGroupMembers
kernelbase.dll!CloseThreadpoolCleanupGroup=forward:wxegdi.dll!CloseThreadpoolCleanupGroup
kernelbase.dll!CreateTimerQueueTimer=forward:wxegdi.dll!CreateTimerQueueTimer
kernelbase.dll!DeleteTimerQueueTimer=forward:wxegdi.dll!DeleteTimerQueueTimer
kernelbase.dll!InitializeSListHead=forward:wxegdi.dll!InitializeSListHead
kernelbase.dll!QueryDepthSList=forward:wxegdi.dll!QueryDepthSList
kernelbase.dll!InterlockedPushEntrySList=forward:wxegdi.dll!InterlockedPushEntrySList
kernelbase.dll!InterlockedPopEntrySList=forward:wxegdi.dll!InterlockedPopEntrySList
kernelbase.dll!InterlockedFlushSList=forward:wxegdi.dll!InterlockedFlushSList
kernelbase.dll!FlsAlloc=win32:fls:alloc
kernelbase.dll!FlsFree=crt:leaf
kernelbase.dll!FlsGetValue=win32:fls:get
kernelbase.dll!FlsSetValue=win32:fls:set
kernelbase.dll!TlsAlloc=win32:tls:alloc
kernelbase.dll!TlsFree=win32:tls:free
kernelbase.dll!TlsGetValue=win32:tls:get
kernelbase.dll!TlsSetValue=win32:tls:set
kernelbase.dll!GetConsoleCP=win32:console:output-cp
kernelbase.dll!GetConsoleOutputCP=win32:console:output-cp
kernelbase.dll!GetACP=win32:acp
kernelbase.dll!GetOEMCP=win32:acp
kernelbase.dll!GetConsoleMode=win32:console:get-mode
kernelbase.dll!SetConsoleMode=win32:console:set-mode
kernelbase.dll!SetConsoleCtrlHandler=forward:wxegdi.dll!SetConsoleCtrlHandler
kernelbase.dll!ReadConsoleA=win32:console:read-a
kernelbase.dll!ReadConsoleW=win32:console:read-w
kernelbase.dll!WriteConsoleA=win32:console:write-a
kernelbase.dll!WriteConsoleW=win32:console:write-w
kernel32.dll!GetEnvironmentVariableW=win32:env:get-w
kernel32.dll!SetEnvironmentVariableW=win32:env:set-w
kernel32.dll!GetModuleFileNameA=win32:module:filename-a
kernel32.dll!GetModuleFileNameW=win32:module:filename-w
kernel32.dll!GetSystemDirectoryA=forward:wxegdi.dll!GetSystemDirectoryA
kernel32.dll!GetSystemDirectoryW=forward:wxegdi.dll!GetSystemDirectoryW
kernel32.dll!GetWindowsDirectoryA=forward:wxegdi.dll!GetWindowsDirectoryA
kernel32.dll!GetWindowsDirectoryW=forward:wxegdi.dll!GetWindowsDirectoryW
kernel32.dll!GetSystemWindowsDirectoryA=forward:wxegdi.dll!GetWindowsDirectoryA
kernel32.dll!GetSystemWindowsDirectoryW=forward:wxegdi.dll!GetWindowsDirectoryW
kernel32.dll!GetSystemWow64DirectoryA=forward:wxegdi.dll!GetSystemWow64DirectoryA
kernel32.dll!GetSystemWow64DirectoryW=forward:wxegdi.dll!GetSystemWow64DirectoryW
kernel32.dll!K32GetModuleFileNameExA=forward:wxegdi.dll!K32GetModuleFileNameExA
kernel32.dll!K32GetModuleFileNameExW=forward:wxegdi.dll!K32GetModuleFileNameExW
kernel32.dll!K32GetProcessImageFileNameA=forward:wxegdi.dll!K32GetProcessImageFileNameA
kernel32.dll!K32GetProcessImageFileNameW=forward:wxegdi.dll!K32GetProcessImageFileNameW
kernel32.dll!QueryFullProcessImageNameA=forward:wxegdi.dll!QueryFullProcessImageNameA
kernel32.dll!QueryFullProcessImageNameW=forward:wxegdi.dll!QueryFullProcessImageNameW
kernel32.dll!GetProcessAffinityMask=forward:wxegdi.dll!GetProcessAffinityMask
kernel32.dll!GetLogicalProcessorInformation=forward:wxegdi.dll!GetLogicalProcessorInformation
kernel32.dll!GetErrorMode=forward:wxegdi.dll!GetErrorMode
kernel32.dll!SetErrorMode=forward:wxegdi.dll!SetErrorMode
kernel32.dll!EncodePointer=forward:wxegdi.dll!EncodePointer
kernel32.dll!DecodePointer=forward:wxegdi.dll!DecodePointer
kernel32.dll!MulDiv=forward:wxegdi.dll!MulDiv
kernel32.dll!GetPrivateProfileIntW=forward:wxegdi.dll!GetPrivateProfileIntW
kernel32.dll!CompareStringEx=forward:wxegdi.dll!CompareStringEx
kernel32.dll!CompareStringW=forward:wxegdi.dll!CompareStringW
kernel32.dll!CompareStringOrdinal=forward:wxegdi.dll!CompareStringOrdinal
kernelbase.dll!CompareStringEx=forward:wxegdi.dll!CompareStringEx
kernelbase.dll!CompareStringW=forward:wxegdi.dll!CompareStringW
kernelbase.dll!CompareStringOrdinal=forward:wxegdi.dll!CompareStringOrdinal
msvcrt.dll!wcsrchr=forward:wxegdi.dll!wcsrchr
msvcrt.dll!wcsncpy_s=forward:wxegdi.dll!wcsncpy_s
msvcrt.dll!_wcsupr_s=forward:wxegdi.dll!_wcsupr_s
msvcrt.dll!_wcslwr_s=forward:wxegdi.dll!_wcslwr_s
msvcrt.dll!wcscpy_s=forward:wxegdi.dll!wcscpy_s
msvcrt.dll!wcscat_s=forward:wxegdi.dll!wcscat_s
msvcrt.dll!_wcsicmp=forward:wxegdi.dll!_wcsicmp
kernel32.dll!ExitProcess=forward:kernelbase.dll!ExitProcess
kernel32.dll!GetCommandLineA=forward:kernelbase.dll!GetCommandLineA
kernel32.dll!GetCommandLineW=forward:kernelbase.dll!GetCommandLineW
kernel32.dll!GetEnvironmentStringsA=forward:kernelbase.dll!GetEnvironmentStringsA
kernel32.dll!GetEnvironmentStringsW=forward:kernelbase.dll!GetEnvironmentStringsW
kernel32.dll!ExpandEnvironmentStringsW=forward:kernelbase.dll!ExpandEnvironmentStringsW
kernel32.dll!FreeEnvironmentStringsA=forward:kernelbase.dll!FreeEnvironmentStringsA
kernel32.dll!FreeEnvironmentStringsW=forward:kernelbase.dll!FreeEnvironmentStringsW
kernel32.dll!GetCurrentProcess=forward:kernelbase.dll!GetCurrentProcess
kernel32.dll!OutputDebugStringA=forward:kernelbase.dll!OutputDebugStringA
kernel32.dll!OutputDebugStringW=forward:kernelbase.dll!OutputDebugStringW
kernelbase.dll!OutputDebugStringA=win32:debug:output-a
kernelbase.dll!OutputDebugStringW=win32:debug:output-w
kernel32.dll!GetCurrentThread=forward:kernelbase.dll!GetCurrentThread
kernel32.dll!DisableThreadLibraryCalls=forward:kernelbase.dll!DisableThreadLibraryCalls
kernel32.dll!OpenThread=forward:kernelbase.dll!OpenThread
kernel32.dll!CreateThread=forward:kernelbase.dll!CreateThread
kernel32.dll!FreeLibrary=forward:kernelbase.dll!FreeLibrary
kernel32.dll!FreeLibraryAndExitThread=forward:kernelbase.dll!FreeLibraryAndExitThread
kernel32.dll!ExitThread=forward:kernelbase.dll!ExitThread
kernel32.dll!ResumeThread=forward:kernelbase.dll!ResumeThread
kernel32.dll!InitializeSRWLock=forward:kernelbase.dll!InitializeSRWLock
kernel32.dll!AcquireSRWLockExclusive=forward:kernelbase.dll!AcquireSRWLockExclusive
kernel32.dll!AcquireSRWLockShared=forward:kernelbase.dll!AcquireSRWLockShared
kernel32.dll!TryAcquireSRWLockExclusive=forward:kernelbase.dll!TryAcquireSRWLockExclusive
kernel32.dll!TryAcquireSRWLockShared=forward:kernelbase.dll!TryAcquireSRWLockShared
kernel32.dll!ReleaseSRWLockExclusive=forward:kernelbase.dll!ReleaseSRWLockExclusive
kernel32.dll!ReleaseSRWLockShared=forward:kernelbase.dll!ReleaseSRWLockShared
kernel32.dll!InitializeCriticalSection=forward:kernelbase.dll!InitializeCriticalSection
kernel32.dll!InitializeCriticalSectionAndSpinCount=forward:kernelbase.dll!InitializeCriticalSectionAndSpinCount
kernel32.dll!EnterCriticalSection=forward:kernelbase.dll!EnterCriticalSection
kernel32.dll!TryEnterCriticalSection=forward:kernelbase.dll!TryEnterCriticalSection
kernel32.dll!LeaveCriticalSection=forward:kernelbase.dll!LeaveCriticalSection
kernel32.dll!SleepConditionVariableSRW=forward:kernelbase.dll!SleepConditionVariableSRW
kernel32.dll!SleepConditionVariableCS=forward:kernelbase.dll!SleepConditionVariableCS
kernel32.dll!InitializeCriticalSectionEx=forward:kernelbase.dll!InitializeCriticalSectionEx
kernel32.dll!DeleteCriticalSection=forward:kernelbase.dll!DeleteCriticalSection
kernel32.dll!InitializeConditionVariable=forward:kernelbase.dll!InitializeConditionVariable
kernel32.dll!WakeConditionVariable=forward:kernelbase.dll!WakeConditionVariable
kernel32.dll!WakeAllConditionVariable=forward:kernelbase.dll!WakeAllConditionVariable
kernel32.dll!GetThreadPriority=forward:kernelbase.dll!GetThreadPriority
kernel32.dll!SetThreadPriority=forward:kernelbase.dll!SetThreadPriority
kernel32.dll!GetExitCodeThread=forward:kernelbase.dll!GetExitCodeThread
kernel32.dll!OpenProcess=forward:kernelbase.dll!OpenProcess
kernel32.dll!GetProcessId=forward:kernelbase.dll!GetProcessId
kernel32.dll!GetCurrentProcessId=forward:kernelbase.dll!GetCurrentProcessId
kernel32.dll!ProcessIdToSessionId=forward:wxegdi.dll!ProcessIdToSessionId
kernel32.dll!GetCurrentThreadId=forward:kernelbase.dll!GetCurrentThreadId
kernel32.dll!GetCurrentDirectoryW=forward:kernelbase.dll!GetCurrentDirectoryW
kernel32.dll!SetCurrentDirectoryW=forward:kernelbase.dll!SetCurrentDirectoryW
kernel32.dll!GetModuleHandleExA=forward:kernelbase.dll!GetModuleHandleExA
kernel32.dll!GetModuleHandleExW=forward:kernelbase.dll!GetModuleHandleExW
kernel32.dll!GetModuleHandleA=forward:kernelbase.dll!GetModuleHandleA
kernel32.dll!GetModuleHandleW=forward:kernelbase.dll!GetModuleHandleW
kernel32.dll!GetProcAddress=forward:kernelbase.dll!GetProcAddress
kernel32.dll!LoadLibraryA=forward:kernelbase.dll!LoadLibraryA
kernel32.dll!LoadLibraryExA=forward:kernelbase.dll!LoadLibraryExA
kernel32.dll!LoadLibraryW=forward:kernelbase.dll!LoadLibraryW
kernel32.dll!LoadLibraryExW=forward:kernelbase.dll!LoadLibraryExW
kernel32.dll!GetStdHandle=forward:kernelbase.dll!GetStdHandle
kernel32.dll!SetStdHandle=forward:kernelbase.dll!SetStdHandle
kernel32.dll!CreateFileA=forward:kernelbase.dll!CreateFileA
kernel32.dll!CreateFileW=forward:kernelbase.dll!CreateFileW
kernel32.dll!ReadFile=forward:kernelbase.dll!ReadFile
kernel32.dll!WriteFile=forward:kernelbase.dll!WriteFile
kernel32.dll!GetOverlappedResult=forward:kernelbase.dll!GetOverlappedResult
kernel32.dll!CloseHandle=forward:kernelbase.dll!CloseHandle
kernel32.dll!GetFileInformationByHandleEx=forward:kernelbase.dll!GetFileInformationByHandleEx
kernel32.dll!GetFileTime=forward:kernelbase.dll!GetFileTime
kernel32.dll!CompareFileTime=forward:kernelbase.dll!CompareFileTime
kernel32.dll!GetFileInformationByHandle=forward:kernelbase.dll!GetFileInformationByHandle
kernel32.dll!GetFileAttributesExW=forward:kernelbase.dll!GetFileAttributesExW
kernel32.dll!GetDriveTypeA=forward:kernelbase.dll!GetDriveTypeA
kernel32.dll!GetDriveTypeW=forward:kernelbase.dll!GetDriveTypeW
kernel32.dll!GetDiskFreeSpaceA=forward:kernelbase.dll!GetDiskFreeSpaceA
kernel32.dll!GetDiskFreeSpaceW=forward:kernelbase.dll!GetDiskFreeSpaceW
kernel32.dll!SetFileTime=forward:kernelbase.dll!SetFileTime
kernel32.dll!GetVolumeInformationW=forward:kernelbase.dll!GetVolumeInformationW
kernel32.dll!GetDiskFreeSpaceExW=forward:kernelbase.dll!GetDiskFreeSpaceExW
kernel32.dll!FormatMessageA=forward:kernelbase.dll!FormatMessageA
kernel32.dll!FormatMessageW=forward:kernelbase.dll!FormatMessageW
kernel32.dll!SearchPathW=forward:wxegdi.dll!SearchPathW
kernel32.dll!GetFullPathNameW=forward:kernelbase.dll!GetFullPathNameW
kernel32.dll!GetLongPathNameW=forward:kernelbase.dll!GetLongPathNameW
kernel32.dll!DeviceIoControl=forward:kernelbase.dll!DeviceIoControl
kernel32.dll!GetFileType=forward:kernelbase.dll!GetFileType
kernel32.dll!GetShortPathNameA=forward:wxegdi.dll!GetShortPathNameA
kernel32.dll!GetShortPathNameW=forward:wxegdi.dll!GetShortPathNameW
kernel32.dll!GetFileAttributesA=forward:kernelbase.dll!GetFileAttributesA
kernel32.dll!SetFileAttributesA=forward:kernelbase.dll!SetFileAttributesA
kernel32.dll!SetFileAttributesW=forward:kernelbase.dll!SetFileAttributesW
kernel32.dll!GetFileAttributesW=forward:kernelbase.dll!GetFileAttributesW
kernel32.dll!GetFileSize=forward:kernelbase.dll!GetFileSize
kernel32.dll!CreateFileMappingA=forward:kernelbase.dll!CreateFileMappingA
kernel32.dll!CreateFileMappingW=forward:kernelbase.dll!CreateFileMappingW
kernel32.dll!FlushViewOfFile=forward:kernelbase.dll!FlushViewOfFile
kernel32.dll!MapViewOfFile=forward:kernelbase.dll!MapViewOfFile
kernel32.dll!UnmapViewOfFile=forward:kernelbase.dll!UnmapViewOfFile
kernel32.dll!SetEndOfFile=forward:kernelbase.dll!SetEndOfFile
kernel32.dll!FindNextFileW=forward:kernelbase.dll!FindNextFileW
kernel32.dll!FindFirstFileW=forward:kernelbase.dll!FindFirstFileW
kernel32.dll!FindFirstFileExW=forward:kernelbase.dll!FindFirstFileExW
kernel32.dll!CopyFileExW=forward:kernelbase.dll!CopyFileExW
kernel32.dll!CreateSymbolicLinkW=forward:kernelbase.dll!CreateSymbolicLinkW
kernel32.dll!CreateHardLinkW=forward:kernelbase.dll!CreateHardLinkW
kernel32.dll!CopyFileW=forward:kernelbase.dll!CopyFileW
kernel32.dll!FindClose=forward:kernelbase.dll!FindClose
kernel32.dll!MultiByteToWideChar=forward:kernelbase.dll!MultiByteToWideChar
kernel32.dll!WideCharToMultiByte=forward:kernelbase.dll!WideCharToMultiByte
kernel32.dll!lstrcmpW=forward:kernelbase.dll!lstrcmpW
kernel32.dll!GetFileSizeEx=forward:kernelbase.dll!GetFileSizeEx
kernel32.dll!SetFilePointer=forward:kernelbase.dll!SetFilePointer
kernel32.dll!SetFilePointerEx=forward:kernelbase.dll!SetFilePointerEx
kernel32.dll!Sleep=forward:kernelbase.dll!Sleep
kernel32.dll!InitOnceBeginInitialize=forward:wxegdi.dll!InitOnceBeginInitialize
kernel32.dll!InitOnceComplete=forward:wxegdi.dll!InitOnceComplete
kernel32.dll!InitOnceExecuteOnce=forward:wxegdi.dll!InitOnceExecuteOnce
kernel32.dll!QueryPerformanceCounter=forward:kernelbase.dll!QueryPerformanceCounter
kernel32.dll!GetTickCount=forward:wxegdi.dll!GetTickCount
kernel32.dll!GetTickCount64=forward:wxegdi.dll!GetTickCount64
kernel32.dll!QueryPerformanceFrequency=forward:kernelbase.dll!QueryPerformanceFrequency
kernel32.dll!GetProcessTimes=forward:kernelbase.dll!GetProcessTimes
kernel32.dll!GetThreadTimes=forward:kernelbase.dll!GetThreadTimes
kernel32.dll!GetSystemTimeAsFileTime=forward:kernelbase.dll!GetSystemTimeAsFileTime
kernel32.dll!SystemTimeToFileTime=forward:wxegdi.dll!SystemTimeToFileTime
kernel32.dll!FileTimeToSystemTime=forward:wxegdi.dll!FileTimeToSystemTime
kernel32.dll!GetSystemTime=forward:wxegdi.dll!GetSystemTime
kernel32.dll!GetLocalTime=forward:wxegdi.dll!GetLocalTime
kernel32.dll!GetTimeZoneInformation=forward:wxegdi.dll!GetTimeZoneInformation
kernel32.dll!TzSpecificLocalTimeToSystemTime=forward:wxegdi.dll!TzSpecificLocalTimeToSystemTime
kernel32.dll!SystemTimeToTzSpecificLocalTime=forward:wxegdi.dll!SystemTimeToTzSpecificLocalTime
kernel32.dll!FileTimeToLocalFileTime=forward:wxegdi.dll!FileTimeToLocalFileTime
kernel32.dll!LocalFileTimeToFileTime=forward:wxegdi.dll!LocalFileTimeToFileTime
kernel32.dll!QueryUnbiasedInterruptTime=forward:wxegdi.dll!QueryUnbiasedInterruptTime
kernel32.dll!VirtualAlloc=forward:kernelbase.dll!VirtualAlloc
kernel32.dll!VirtualFree=forward:kernelbase.dll!VirtualFree
kernel32.dll!VirtualQuery=win32:memory:query
kernel32.dll!VirtualProtect=forward:kernelbase.dll!VirtualProtect
kernel32.dll!HeapCreate=forward:kernelbase.dll!HeapCreate
kernel32.dll!HeapDestroy=forward:kernelbase.dll!HeapDestroy
kernel32.dll!HeapAlloc=forward:kernelbase.dll!HeapAlloc
kernel32.dll!HeapFree=forward:kernelbase.dll!HeapFree
kernel32.dll!HeapReAlloc=forward:kernelbase.dll!HeapReAlloc
kernel32.dll!HeapSize=forward:kernelbase.dll!HeapSize
kernel32.dll!WxeHeapSize=win32:heap:block-size
kernel32.dll!WxeRpc=win32:rpc
kernel32.dll!WxeService=win32:service
kernel32.dll!WxeGlobalAtom=win32:global-atom
kernel32.dll!AddAtomW=forward:wxegdi.dll!AddAtomW
kernel32.dll!AddAtomA=forward:wxegdi.dll!AddAtomA
kernel32.dll!FindAtomW=forward:wxegdi.dll!FindAtomW
kernel32.dll!FindAtomA=forward:wxegdi.dll!FindAtomA
kernel32.dll!DeleteAtom=forward:wxegdi.dll!DeleteAtom
kernel32.dll!GetAtomNameW=forward:wxegdi.dll!GetAtomNameW
kernel32.dll!GetAtomNameA=forward:wxegdi.dll!GetAtomNameA
kernel32.dll!GlobalAddAtomW=forward:wxegdi.dll!GlobalAddAtomW
kernel32.dll!GlobalAddAtomA=forward:wxegdi.dll!GlobalAddAtomA
kernel32.dll!GlobalFindAtomW=forward:wxegdi.dll!GlobalFindAtomW
kernel32.dll!GlobalFindAtomA=forward:wxegdi.dll!GlobalFindAtomA
kernel32.dll!GlobalDeleteAtom=forward:wxegdi.dll!GlobalDeleteAtom
kernel32.dll!GlobalGetAtomNameW=forward:wxegdi.dll!GlobalGetAtomNameW
kernel32.dll!GlobalGetAtomNameA=forward:wxegdi.dll!GlobalGetAtomNameA
kernel32.dll!GetProcessHeap=forward:kernelbase.dll!GetProcessHeap
kernel32.dll!GetLastError=forward:kernelbase.dll!GetLastError
kernel32.dll!WxeLookupAddress=win32:net:lookup
kernel32.dll!WxeFindResource=win32:resource:find
kernel32.dll!QueryActCtxW=forward:wxegdi.dll!QueryActCtxW
kernel32.dll!CreateActCtxW=forward:wxegdi.dll!CreateActCtxW
kernel32.dll!AddRefActCtx=forward:wxegdi.dll!AddRefActCtx
kernel32.dll!ReleaseActCtx=forward:wxegdi.dll!ReleaseActCtx
kernel32.dll!GetCurrentActCtx=forward:wxegdi.dll!GetCurrentActCtx
kernel32.dll!ActivateActCtx=forward:wxegdi.dll!ActivateActCtx
kernel32.dll!DeactivateActCtx=forward:wxegdi.dll!DeactivateActCtx
kernel32.dll!FindActCtxSectionStringW=forward:wxegdi.dll!FindActCtxSectionStringW
kernelbase.dll!QueryActCtxW=forward:wxegdi.dll!QueryActCtxW
kernelbase.dll!CreateActCtxW=forward:wxegdi.dll!CreateActCtxW
kernelbase.dll!AddRefActCtx=forward:wxegdi.dll!AddRefActCtx
kernelbase.dll!ReleaseActCtx=forward:wxegdi.dll!ReleaseActCtx
kernelbase.dll!GetCurrentActCtx=forward:wxegdi.dll!GetCurrentActCtx
kernelbase.dll!ActivateActCtx=forward:wxegdi.dll!ActivateActCtx
kernelbase.dll!DeactivateActCtx=forward:wxegdi.dll!DeactivateActCtx
kernelbase.dll!FindActCtxSectionStringW=forward:wxegdi.dll!FindActCtxSectionStringW
kernel32.dll!FindResourceW=forward:wxegdi.dll!FindResourceW
kernel32.dll!FindResourceA=forward:wxegdi.dll!FindResourceA
kernel32.dll!LoadResource=forward:wxegdi.dll!LoadResource
kernel32.dll!SizeofResource=forward:wxegdi.dll!SizeofResource
kernel32.dll!LockResource=forward:wxegdi.dll!LockResource
kernelbase.dll!FindResourceW=forward:wxegdi.dll!FindResourceW
kernelbase.dll!FindResourceA=forward:wxegdi.dll!FindResourceA
kernelbase.dll!LoadResource=forward:wxegdi.dll!LoadResource
kernelbase.dll!SizeofResource=forward:wxegdi.dll!SizeofResource
kernelbase.dll!LockResource=forward:wxegdi.dll!LockResource
kernel32.dll!WxeKeyboardLayout=win32:keyboard:layout
kernel32.dll!WxeExpandProfileEnvironment=win32:env:profile-w
kernel32.dll!WxeCurrentPrincipal=win32:security:principal
kernel32.dll!WxeRestartList=win32:restart-list
kernel32.dll!WxeRandomStrong=win32:security:random
kernel32.dll!WxeMemoryStats=win32:system:memory
kernel32.dll!WxePlayback=win32:audio:playback
kernel32.dll!GlobalMemoryStatusEx=forward:kernelbase.dll!GlobalMemoryStatusEx
kernel32.dll!GetPhysicallyInstalledSystemMemory=forward:kernelbase.dll!GetPhysicallyInstalledSystemMemory
kernel32.dll!GetSystemPowerStatus=forward:kernelbase.dll!GetSystemPowerStatus
advapi32.dll!CryptAcquireContextW=forward:wxegdi.dll!CryptAcquireContextW
advapi32.dll!CryptReleaseContext=forward:wxegdi.dll!CryptReleaseContext
advapi32.dll!CryptCreateHash=forward:wxegdi.dll!CryptCreateHash
advapi32.dll!CryptHashData=forward:wxegdi.dll!CryptHashData
advapi32.dll!CryptGetHashParam=forward:wxegdi.dll!CryptGetHashParam
advapi32.dll!CryptDestroyHash=forward:wxegdi.dll!CryptDestroyHash
advapi32.dll!SystemFunction036=forward:wxegdi.dll!SystemFunction036
kernel32.dll!WxeLocalUserName=win32:security:local-user
kernel32.dll!WxeLocalHostName=win32:security:local-host
kernel32.dll!GetComputerNameW=forward:secur32.dll!GetComputerNameW
bcrypt.dll!BCryptOpenAlgorithmProvider=forward:wxegdi.dll!BCryptOpenAlgorithmProvider
bcrypt.dll!BCryptCloseAlgorithmProvider=forward:wxegdi.dll!BCryptCloseAlgorithmProvider
bcrypt.dll!BCryptCreateHash=forward:wxegdi.dll!BCryptCreateHash
bcrypt.dll!BCryptHashData=forward:wxegdi.dll!BCryptHashData
bcrypt.dll!BCryptFinishHash=forward:wxegdi.dll!BCryptFinishHash
bcrypt.dll!BCryptDestroyHash=forward:wxegdi.dll!BCryptDestroyHash
bcrypt.dll!BCryptGetProperty=forward:wxegdi.dll!BCryptGetProperty
bcrypt.dll!BCryptGenRandom=forward:wxegdi.dll!BCryptGenRandom
msdelta.dll!ApplyDeltaB=forward:wxegdi.dll!ApplyDeltaB
msdelta.dll!CreateDeltaB=forward:wxegdi.dll!CreateDeltaB
msdelta.dll!DeltaFree=forward:wxegdi.dll!DeltaFree
wtsapi32.dll!WTSRegisterSessionNotification=anyui:session:register
wtsapi32.dll!WTSUnRegisterSessionNotification=anyui:session:unregister
wtsapi32.dll!WTSRegisterSessionNotificationEx=anyui:session:register-ex
wtsapi32.dll!WTSUnRegisterSessionNotificationEx=anyui:session:unregister-ex
rstrtmgr.dll!RmStartSession=forward:wxegdi.dll!RmStartSession
rstrtmgr.dll!RmRegisterResources=forward:wxegdi.dll!RmRegisterResources
rstrtmgr.dll!RmGetList=forward:wxegdi.dll!RmGetList
rstrtmgr.dll!RmEndSession=forward:wxegdi.dll!RmEndSession
crypt32.dll!CryptSIPAddProvider=forward:wxegdi.dll!CryptSIPAddProvider
crypt32.dll!CryptSIPRemoveProvider=forward:wxegdi.dll!CryptSIPRemoveProvider
crypt32.dll!CryptQueryObject=forward:wxegdi.dll!CryptQueryObject
crypt32.dll!CertCloseStore=forward:wxegdi.dll!CertCloseStore
crypt32.dll!CryptMsgClose=forward:wxegdi.dll!CryptMsgClose
crypt32.dll!CryptMsgGetParam=forward:wxegdi.dll!CryptMsgGetParam
crypt32.dll!CryptMsgOpenToDecode=forward:wxegdi.dll!CryptMsgOpenToDecode
crypt32.dll!CryptMsgUpdate=forward:wxegdi.dll!CryptMsgUpdate
crypt32.dll!CryptDecodeObject=forward:wxegdi.dll!CryptDecodeObject
crypt32.dll!CertNameToStrW=forward:wxegdi.dll!CertNameToStrW
crypt32.dll!CertVerifyCertificateChainPolicy=forward:wxegdi.dll!CertVerifyCertificateChainPolicy
wintrust.dll!WinVerifyTrust=forward:wxegdi.dll!WinVerifyTrust
wintrust.dll!CryptCATOpen=forward:wxegdi.dll!CryptCATOpen
wintrust.dll!CryptCATClose=forward:wxegdi.dll!CryptCATClose
wintrust.dll!CryptCATEnumerateCatAttr=forward:wxegdi.dll!CryptCATEnumerateCatAttr
wintrust.dll!CryptCATAdminAcquireContext=forward:wxegdi.dll!CryptCATAdminAcquireContext
wintrust.dll!CryptCATAdminReleaseContext=forward:wxegdi.dll!CryptCATAdminReleaseContext
wintrust.dll!CryptCATAdminAddCatalog=forward:wxegdi.dll!CryptCATAdminAddCatalog
wintrust.dll!CryptCATAdminRemoveCatalog=forward:wxegdi.dll!CryptCATAdminRemoveCatalog
wintrust.dll!CryptCATAdminReleaseCatalogContext=forward:wxegdi.dll!CryptCATAdminReleaseCatalogContext
wintrust.dll!CryptCATCatalogInfoFromContext=forward:wxegdi.dll!CryptCATCatalogInfoFromContext
wintrust.dll!CryptCATAdminEnumCatalogFromHash=forward:wxegdi.dll!CryptCATAdminEnumCatalogFromHash
wintrust.dll!WTHelperProvDataFromStateData=forward:wxegdi.dll!WTHelperProvDataFromStateData
wintrust.dll!WTHelperGetProvSignerFromChain=forward:wxegdi.dll!WTHelperGetProvSignerFromChain
netapi32.dll!NetGetJoinInformation=forward:wxegdi.dll!NetGetJoinInformation
netapi32.dll!NetApiBufferFree=forward:wxegdi.dll!NetApiBufferFree
advapi32.dll!GetUserNameW=forward:secur32.dll!GetUserNameW
advapi32.dll!OpenProcessToken=forward:wxegdi.dll!OpenProcessToken
advapi32.dll!DuplicateToken=forward:wxegdi.dll!DuplicateToken
advapi32.dll!GetTokenInformation=forward:wxegdi.dll!GetTokenInformation
advapi32.dll!CreatePrivateObjectSecurityWithMultipleInheritance=forward:wxegdi.dll!CreatePrivateObjectSecurityWithMultipleInheritance
advapi32.dll!DestroyPrivateObjectSecurity=forward:wxegdi.dll!DestroyPrivateObjectSecurity
advapi32.dll!GetSecurityDescriptorOwner=forward:wxegdi.dll!GetSecurityDescriptorOwner
advapi32.dll!GetSecurityDescriptorGroup=forward:wxegdi.dll!GetSecurityDescriptorGroup
advapi32.dll!GetSecurityDescriptorDacl=forward:wxegdi.dll!GetSecurityDescriptorDacl
advapi32.dll!GetSecurityDescriptorSacl=forward:wxegdi.dll!GetSecurityDescriptorSacl
advapi32.dll!GetSecurityDescriptorLength=forward:wxegdi.dll!GetSecurityDescriptorLength
advapi32.dll!IsValidSecurityDescriptor=forward:wxegdi.dll!IsValidSecurityDescriptor
advapi32.dll!GetSidLengthRequired=forward:wxegdi.dll!GetSidLengthRequired
advapi32.dll!InitializeSid=forward:wxegdi.dll!InitializeSid
advapi32.dll!GetAclInformation=forward:wxegdi.dll!GetAclInformation
advapi32.dll!AddAce=forward:wxegdi.dll!AddAce
advapi32.dll!SetEntriesInAclW=forward:wxegdi.dll!SetEntriesInAclW
advapi32.dll!InitializeAcl=forward:wxegdi.dll!InitializeAcl
advapi32.dll!AddAccessAllowedAce=forward:wxegdi.dll!AddAccessAllowedAce
advapi32.dll!GetAce=forward:wxegdi.dll!GetAce
advapi32.dll!InitializeSecurityDescriptor=forward:wxegdi.dll!InitializeSecurityDescriptor
advapi32.dll!SetSecurityDescriptorDacl=forward:wxegdi.dll!SetSecurityDescriptorDacl
advapi32.dll!SetSecurityDescriptorOwner=forward:wxegdi.dll!SetSecurityDescriptorOwner
advapi32.dll!SetSecurityDescriptorGroup=forward:wxegdi.dll!SetSecurityDescriptorGroup
advapi32.dll!GetSecurityDescriptorControl=forward:wxegdi.dll!GetSecurityDescriptorControl
advapi32.dll!MakeSelfRelativeSD=forward:wxegdi.dll!MakeSelfRelativeSD
advapi32.dll!AllocateAndInitializeSid=forward:wxegdi.dll!AllocateAndInitializeSid
advapi32.dll!EqualSid=forward:wxegdi.dll!EqualSid
advapi32.dll!ConvertStringSidToSidW=forward:wxegdi.dll!ConvertStringSidToSidW
advapi32.dll!CredEnumerateW=forward:wxegdi.dll!CredEnumerateW
advapi32.dll!CredEnumerateA=forward:wxegdi.dll!CredEnumerateA
advapi32.dll!ConvertSidToStringSidA=forward:wxegdi.dll!ConvertSidToStringSidA
advapi32.dll!ConvertSidToStringSidW=forward:wxegdi.dll!ConvertSidToStringSidW
advapi32.dll!FreeSid=forward:wxegdi.dll!FreeSid
advapi32.dll!OpenThreadToken=forward:wxegdi.dll!OpenThreadToken
advapi32.dll!RevertToSelf=forward:wxegdi.dll!RevertToSelf
advapi32.dll!IsValidSid=forward:wxegdi.dll!IsValidSid
advapi32.dll!ConvertStringSecurityDescriptorToSecurityDescriptorW=forward:wxegdi.dll!ConvertStringSecurityDescriptorToSecurityDescriptorW
advapi32.dll!GetLengthSid=forward:wxegdi.dll!GetLengthSid
advapi32.dll!GetSidSubAuthorityCount=forward:wxegdi.dll!GetSidSubAuthorityCount
advapi32.dll!GetSidSubAuthority=forward:wxegdi.dll!GetSidSubAuthority
advapi32.dll!CopySid=forward:wxegdi.dll!CopySid
advapi32.dll!CreateWellKnownSid=forward:wxegdi.dll!CreateWellKnownSid
advapi32.dll!CheckTokenMembership=forward:wxegdi.dll!CheckTokenMembership
kernel32.dll!SetLastError=forward:kernelbase.dll!SetLastError
kernel32.dll!GetSystemInfo=forward:kernelbase.dll!GetSystemInfo
kernel32.dll!GetNativeSystemInfo=forward:kernelbase.dll!GetNativeSystemInfo
kernel32.dll!CreateMutexA=forward:kernelbase.dll!CreateMutexA
kernel32.dll!CreateMutexW=forward:kernelbase.dll!CreateMutexW
kernel32.dll!CreateMutexExA=forward:kernelbase.dll!CreateMutexExA
kernel32.dll!CreateMutexExW=forward:kernelbase.dll!CreateMutexExW
kernel32.dll!OpenMutexA=forward:kernelbase.dll!OpenMutexA
kernel32.dll!OpenMutexW=forward:kernelbase.dll!OpenMutexW
kernel32.dll!ReleaseMutex=forward:kernelbase.dll!ReleaseMutex
kernel32.dll!CreateSemaphoreA=forward:kernelbase.dll!CreateSemaphoreA
kernel32.dll!CreateSemaphoreW=forward:kernelbase.dll!CreateSemaphoreW
kernel32.dll!CreateSemaphoreExA=forward:kernelbase.dll!CreateSemaphoreExA
kernel32.dll!CreateSemaphoreExW=forward:kernelbase.dll!CreateSemaphoreExW
kernel32.dll!OpenSemaphoreA=forward:kernelbase.dll!OpenSemaphoreA
kernel32.dll!OpenSemaphoreW=forward:kernelbase.dll!OpenSemaphoreW
kernel32.dll!ReleaseSemaphore=forward:kernelbase.dll!ReleaseSemaphore
kernel32.dll!CreateEventA=forward:kernelbase.dll!CreateEventA
kernel32.dll!CreateEventW=forward:kernelbase.dll!CreateEventW
kernel32.dll!CreateEventExA=forward:kernelbase.dll!CreateEventExA
kernel32.dll!CreateEventExW=forward:kernelbase.dll!CreateEventExW
kernel32.dll!OpenEventA=forward:kernelbase.dll!OpenEventA
kernel32.dll!OpenEventW=forward:kernelbase.dll!OpenEventW
kernel32.dll!SetEvent=forward:kernelbase.dll!SetEvent
kernel32.dll!ResetEvent=forward:kernelbase.dll!ResetEvent
kernel32.dll!DuplicateHandle=forward:kernelbase.dll!DuplicateHandle
kernel32.dll!WaitForSingleObject=forward:kernelbase.dll!WaitForSingleObject
kernel32.dll!WaitForSingleObjectEx=forward:kernelbase.dll!WaitForSingleObjectEx
kernel32.dll!WaitForMultipleObjects=forward:wxegdi.dll!WaitForMultipleObjects
kernel32.dll!WaitForMultipleObjectsEx=forward:wxegdi.dll!WaitForMultipleObjectsEx
kernel32.dll!CreateIoCompletionPort=forward:kernelbase.dll!CreateIoCompletionPort
kernel32.dll!PostQueuedCompletionStatus=forward:kernelbase.dll!PostQueuedCompletionStatus
kernel32.dll!GetQueuedCompletionStatus=forward:kernelbase.dll!GetQueuedCompletionStatus
kernel32.dll!CreateWaitableTimerA=forward:kernelbase.dll!CreateWaitableTimerA
kernel32.dll!CreateWaitableTimerW=forward:kernelbase.dll!CreateWaitableTimerW
kernel32.dll!SetWaitableTimer=forward:kernelbase.dll!SetWaitableTimer
kernel32.dll!SetWaitableTimerEx=forward:kernelbase.dll!SetWaitableTimerEx
kernel32.dll!CancelWaitableTimer=forward:kernelbase.dll!CancelWaitableTimer
kernel32.dll!CreateThreadpool=forward:kernelbase.dll!CreateThreadpool
kernel32.dll!SetThreadpoolThreadMinimum=forward:kernelbase.dll!SetThreadpoolThreadMinimum
kernel32.dll!SetThreadpoolThreadMaximum=forward:kernelbase.dll!SetThreadpoolThreadMaximum
kernel32.dll!CloseThreadpool=forward:kernelbase.dll!CloseThreadpool
kernel32.dll!CreateThreadpoolCleanupGroup=forward:kernelbase.dll!CreateThreadpoolCleanupGroup
kernel32.dll!CreateThreadpoolWork=forward:kernelbase.dll!CreateThreadpoolWork
kernel32.dll!SubmitThreadpoolWork=forward:kernelbase.dll!SubmitThreadpoolWork
kernel32.dll!WaitForThreadpoolWorkCallbacks=forward:kernelbase.dll!WaitForThreadpoolWorkCallbacks
kernel32.dll!CloseThreadpoolWork=forward:kernelbase.dll!CloseThreadpoolWork
kernel32.dll!CloseThreadpoolCleanupGroupMembers=forward:kernelbase.dll!CloseThreadpoolCleanupGroupMembers
kernel32.dll!CloseThreadpoolCleanupGroup=forward:kernelbase.dll!CloseThreadpoolCleanupGroup
kernel32.dll!CreateTimerQueueTimer=forward:kernelbase.dll!CreateTimerQueueTimer
kernel32.dll!DeleteTimerQueueTimer=forward:kernelbase.dll!DeleteTimerQueueTimer
kernel32.dll!InitializeSListHead=forward:kernelbase.dll!InitializeSListHead
kernel32.dll!QueryDepthSList=forward:kernelbase.dll!QueryDepthSList
kernel32.dll!InterlockedPushEntrySList=forward:kernelbase.dll!InterlockedPushEntrySList
kernel32.dll!InterlockedPopEntrySList=forward:kernelbase.dll!InterlockedPopEntrySList
kernel32.dll!InterlockedFlushSList=forward:kernelbase.dll!InterlockedFlushSList
kernel32.dll!FlsAlloc=forward:kernelbase.dll!FlsAlloc
kernel32.dll!FlsFree=forward:kernelbase.dll!FlsFree
kernel32.dll!FlsGetValue=forward:kernelbase.dll!FlsGetValue
kernel32.dll!FlsSetValue=forward:kernelbase.dll!FlsSetValue
kernel32.dll!TlsAlloc=forward:kernelbase.dll!TlsAlloc
kernel32.dll!TlsFree=forward:kernelbase.dll!TlsFree
kernel32.dll!TlsGetValue=forward:kernelbase.dll!TlsGetValue
kernel32.dll!TlsSetValue=forward:kernelbase.dll!TlsSetValue
kernel32.dll!GetConsoleCP=forward:kernelbase.dll!GetConsoleCP
kernel32.dll!GetConsoleOutputCP=forward:kernelbase.dll!GetConsoleOutputCP
kernel32.dll!GetACP=forward:kernelbase.dll!GetACP
kernel32.dll!GetOEMCP=forward:kernelbase.dll!GetOEMCP
kernel32.dll!GetConsoleMode=forward:kernelbase.dll!GetConsoleMode
kernel32.dll!SetConsoleMode=forward:kernelbase.dll!SetConsoleMode
kernel32.dll!SetConsoleCtrlHandler=forward:kernelbase.dll!SetConsoleCtrlHandler
kernel32.dll!ReadConsoleA=forward:kernelbase.dll!ReadConsoleA
kernel32.dll!ReadConsoleW=forward:kernelbase.dll!ReadConsoleW
kernel32.dll!WriteConsoleA=forward:kernelbase.dll!WriteConsoleA
kernel32.dll!WriteConsoleW=forward:kernelbase.dll!WriteConsoleW
api-ms-win-core-file-l1-1-0.dll!ReadFile=forward:kernelbase.dll!ReadFile
api-ms-win-core-file-l1-1-0.dll!WriteFile=forward:kernelbase.dll!WriteFile
api-ms-win-core-file-l1-1-0.dll!CloseHandle=forward:kernelbase.dll!CloseHandle
api-ms-win-core-file-l1-1-0.dll!GetFileType=forward:kernelbase.dll!GetFileType
api-ms-win-core-file-l1-1-0.dll!CreateFileA=forward:kernelbase.dll!CreateFileA
api-ms-win-core-file-l1-1-0.dll!CreateFileW=forward:kernelbase.dll!CreateFileW
api-ms-win-core-file-l1-1-0.dll!GetFileAttributesA=forward:kernelbase.dll!GetFileAttributesA
api-ms-win-core-file-l1-1-0.dll!SetFileAttributesA=forward:kernelbase.dll!SetFileAttributesA
api-ms-win-core-file-l1-1-0.dll!SetFileAttributesW=forward:kernelbase.dll!SetFileAttributesW
api-ms-win-core-file-l1-1-0.dll!GetFileAttributesW=forward:kernelbase.dll!GetFileAttributesW
api-ms-win-core-file-l1-1-0.dll!GetFileSizeEx=forward:kernelbase.dll!GetFileSizeEx
api-ms-win-core-file-l1-1-0.dll!SetFilePointerEx=forward:kernelbase.dll!SetFilePointerEx
api-ms-win-core-processthreads-l1-1-0.dll!ExitProcess=forward:kernelbase.dll!ExitProcess
api-ms-win-core-memory-l1-1-0.dll!VirtualAlloc=forward:kernelbase.dll!VirtualAlloc
api-ms-win-core-memory-l1-1-0.dll!VirtualFree=forward:kernelbase.dll!VirtualFree
api-ms-win-core-memory-l1-1-0.dll!VirtualProtect=forward:kernelbase.dll!VirtualProtect
api-ms-win-core-synch-l1-2-0.dll!InitializeCriticalSectionEx=forward:kernelbase.dll!InitializeCriticalSectionEx
api-ms-win-core-synch-l1-1-0.dll!Sleep=forward:kernelbase.dll!Sleep
api-ms-win-core-synch-l1-1-0.dll!CreateMutexA=forward:kernelbase.dll!CreateMutexA
api-ms-win-core-synch-l1-1-0.dll!CreateMutexW=forward:kernelbase.dll!CreateMutexW
api-ms-win-core-synch-l1-1-0.dll!CreateMutexExA=forward:kernelbase.dll!CreateMutexExA
api-ms-win-core-synch-l1-1-0.dll!CreateMutexExW=forward:kernelbase.dll!CreateMutexExW
api-ms-win-core-synch-l1-1-0.dll!CreateSemaphoreExA=forward:kernelbase.dll!CreateSemaphoreExA
api-ms-win-core-synch-l1-1-0.dll!CreateSemaphoreExW=forward:kernelbase.dll!CreateSemaphoreExW
api-ms-win-core-synch-l1-1-0.dll!OpenSemaphoreA=forward:kernelbase.dll!OpenSemaphoreA
api-ms-win-core-synch-l1-1-0.dll!OpenSemaphoreW=forward:kernelbase.dll!OpenSemaphoreW
api-ms-win-core-synch-l1-1-0.dll!ReleaseSemaphore=forward:kernelbase.dll!ReleaseSemaphore
api-ms-win-core-synch-l1-1-0.dll!OpenMutexA=forward:kernelbase.dll!OpenMutexA
api-ms-win-core-synch-l1-1-0.dll!OpenMutexW=forward:kernelbase.dll!OpenMutexW
api-ms-win-core-synch-l1-1-0.dll!ReleaseMutex=forward:kernelbase.dll!ReleaseMutex
api-ms-win-core-synch-l1-1-0.dll!WaitForSingleObject=forward:kernelbase.dll!WaitForSingleObject
api-ms-win-core-synch-l1-1-0.dll!WaitForSingleObjectEx=forward:kernelbase.dll!WaitForSingleObjectEx
api-ms-win-core-synch-l1-1-0.dll!CreateWaitableTimerA=forward:kernelbase.dll!CreateWaitableTimerA
api-ms-win-core-synch-l1-1-0.dll!CreateWaitableTimerW=forward:kernelbase.dll!CreateWaitableTimerW
api-ms-win-core-synch-l1-1-0.dll!SetWaitableTimer=forward:kernelbase.dll!SetWaitableTimer
api-ms-win-core-synch-l1-1-0.dll!SetWaitableTimerEx=forward:kernelbase.dll!SetWaitableTimerEx
api-ms-win-core-synch-l1-1-0.dll!CancelWaitableTimer=forward:kernelbase.dll!CancelWaitableTimer
api-ms-win-core-synch-l1-1-0.dll!CreateTimerQueueTimer=forward:kernelbase.dll!CreateTimerQueueTimer
api-ms-win-core-synch-l1-1-0.dll!DeleteTimerQueueTimer=forward:kernelbase.dll!DeleteTimerQueueTimer
api-ms-win-core-console-l1-1-0.dll!GetStdHandle=forward:kernelbase.dll!GetStdHandle
api-ms-win-core-console-l1-1-0.dll!ReadConsoleW=forward:kernelbase.dll!ReadConsoleW
api-ms-win-core-console-l1-1-0.dll!WriteConsoleW=forward:kernelbase.dll!WriteConsoleW
api-ms-win-core-errorhandling-l1-1-0.dll!GetLastError=forward:kernelbase.dll!GetLastError
api-ms-win-core-errorhandling-l1-1-0.dll!SetLastError=forward:kernelbase.dll!SetLastError
api-ms-win-core-libraryloader-l1-2-0.dll!GetModuleHandleW=forward:kernelbase.dll!GetModuleHandleW
api-ms-win-core-libraryloader-l1-2-0.dll!GetProcAddress=forward:kernelbase.dll!GetProcAddress
api-ms-win-core-libraryloader-l1-2-0.dll!LoadLibraryW=forward:kernelbase.dll!LoadLibraryW
api-ms-win-core-libraryloader-l1-2-0.dll!LoadLibraryExW=forward:kernelbase.dll!LoadLibraryExW
api-ms-win-core-libraryloader-l1-2-0.dll!LoadLibraryExA=forward:kernelbase.dll!LoadLibraryExA
api-ms-win-core-heap-l1-1-0.dll!GetProcessHeap=forward:kernelbase.dll!GetProcessHeap
api-ms-win-core-heap-l1-1-0.dll!HeapAlloc=forward:kernelbase.dll!HeapAlloc
api-ms-win-core-heap-l1-1-0.dll!HeapSize=forward:kernelbase.dll!HeapSize
api-ms-win-core-heap-l1-1-0.dll!HeapFree=forward:kernelbase.dll!HeapFree
api-ms-win-core-profile-l1-1-0.dll!QueryPerformanceCounter=forward:kernelbase.dll!QueryPerformanceCounter
api-ms-win-core-profile-l1-1-0.dll!QueryPerformanceFrequency=forward:kernelbase.dll!QueryPerformanceFrequency
";

const UI_ROUTES: &str = "\
# WXE UI route manifest v1
# format: dll!export=route
user32.dll!MessageBoxA=anyui:dialog:message-box-a
user32.dll!RegisterWindowMessageW=wxe-ui:clipboard:register-w
user32.dll!RegisterWindowMessageA=forward:wxegdi.dll!RegisterWindowMessageA
user32.dll!RegisterClipboardFormatW=wxe-ui:clipboard:register-w
user32.dll!RegisterClipboardFormatA=forward:wxegdi.dll!RegisterWindowMessageA
user32.dll!GetClipboardFormatNameW=wxe-ui:clipboard:name-w
user32.dll!MessageBoxW=anyui:dialog:message-box-w
user32.dll!MessageBoxIndirectW=anyui:dialog:message-box-indirect-w
user32.dll!GetDesktopWindow=wxe-ui:pseudo:desktop-window
user32.dll!EnumDisplayMonitors=forward:wxegdi.dll!EnumDisplayMonitors
user32.dll!GetMonitorInfoA=forward:wxegdi.dll!GetMonitorInfoA
user32.dll!GetMonitorInfoW=forward:wxegdi.dll!GetMonitorInfoW
user32.dll!MonitorFromPoint=forward:wxegdi.dll!MonitorFromPoint
user32.dll!MonitorFromWindow=forward:wxegdi.dll!MonitorFromWindow
user32.dll!InvalidateRect=anyui:window:invalidate
user32.dll!WxeUpdateRegion=anyui:window:update-region
user32.dll!GetUpdateRgn=forward:wxegdi.dll!GetUpdateRgn
user32.dll!GetUpdateRect=forward:wxegdi.dll!GetUpdateRect
user32.dll!WxeValidateRect=anyui:window:validate
user32.dll!ValidateRect=forward:wxegdi.dll!ValidateRect
user32.dll!GetAsyncKeyState=anyui:window:async-key-state
user32.dll!GetKeyState=anyui:window:key-state
user32.dll!GetCursorPos=anyui:window:cursor-pos
user32.dll!WxeSetCursorVisible=wxe-ui:window:cursor-visible
user32.dll!LoadCursorA=forward:wxegdi.dll!LoadCursorA
user32.dll!LoadCursorW=forward:wxegdi.dll!LoadCursorW
user32.dll!GetCursor=forward:wxegdi.dll!GetCursor
user32.dll!SetCursor=forward:wxegdi.dll!SetCursor
user32.dll!LoadIconA=forward:wxegdi.dll!LoadIconA
user32.dll!LoadIconW=forward:wxegdi.dll!LoadIconW
user32.dll!LoadBitmapA=forward:wxegdi.dll!LoadBitmapA
user32.dll!LoadBitmapW=forward:wxegdi.dll!LoadBitmapW
user32.dll!LoadImageA=forward:wxegdi.dll!LoadImageA
user32.dll!LoadImageW=forward:wxegdi.dll!LoadImageW
user32.dll!CopyIcon=forward:wxegdi.dll!CopyIcon
user32.dll!DestroyIcon=forward:wxegdi.dll!DestroyIcon
user32.dll!ClientToScreen=anyui:window:client-to-screen
user32.dll!CharUpperW=forward:wxegdi.dll!CharUpperW
user32.dll!CharLowerW=forward:wxegdi.dll!CharLowerW
user32.dll!ScreenToClient=anyui:window:screen-to-client
user32.dll!GetDC=anyui:dc:get
user32.dll!GetKeyboardLayout=forward:wxegdi.dll!GetKeyboardLayout
user32.dll!GetKeyboardLayoutList=forward:wxegdi.dll!GetKeyboardLayoutList
user32.dll!ReleaseDC=forward:wxegdi.dll!ReleaseDC
user32.dll!GetClientRect=anyui:window:client-rect
user32.dll!GetWindowRect=anyui:window:rect
user32.dll!LoadStringW=wxe-ui:string:load-w
user32.dll!SetUserObjectInformationW=forward:wxegdi.dll!SetUserObjectInformationW
user32.dll!SetUserObjectInformationA=forward:wxegdi.dll!SetUserObjectInformationA
user32.dll!SetWindowTextW=anyui:window:text-set-w
user32.dll!SetWindowTextA=anyui:window:text-set-a
comdlg32.dll!GetFileTitleW=crt:leaf
comdlg32.dll!GetOpenFileNameW=anyui:dialog:open-file-w
comdlg32.dll!GetSaveFileNameW=anyui:dialog:save-file-w
comdlg32.dll!CommDlgExtendedError=anyui:dialog:error
shlwapi.dll!SHCreateStreamOnFileEx=forward:wxegdi.dll!SHCreateStreamOnFileEx
shlwapi.dll!PathBuildRootW=forward:wxegdi.dll!PathBuildRootW
shlwapi.dll!PathGetDriveNumberW=forward:wxegdi.dll!PathGetDriveNumberW
shlwapi.dll!PathIsRelativeW=forward:wxegdi.dll!PathIsRelativeW
shlwapi.dll!PathIsUNCW=forward:wxegdi.dll!PathIsUNCW
shlwapi.dll!PathIsNetworkPathW=forward:wxegdi.dll!PathIsNetworkPathW
shlwapi.dll!PathGetArgsW=forward:wxegdi.dll!PathGetArgsW
shlwapi.dll!PathGetCharTypeW=forward:wxegdi.dll!PathGetCharTypeW
shlwapi.dll!PathFindFileNameW=forward:wxegdi.dll!PathFindFileNameW
shlwapi.dll!PathStripPathW=forward:wxegdi.dll!PathStripPathW
shlwapi.dll!PathRemoveArgsW=forward:wxegdi.dll!PathRemoveArgsW
shlwapi.dll!PathQuoteSpacesW=forward:wxegdi.dll!PathQuoteSpacesW
shlwapi.dll!PathIsRootW=forward:wxegdi.dll!PathIsRootW
shlwapi.dll!PathStripToRootW=forward:wxegdi.dll!PathStripToRootW
shlwapi.dll!PathRemoveFileSpecW=forward:wxegdi.dll!PathRemoveFileSpecW
shlwapi.dll!PathCanonicalizeW=forward:wxegdi.dll!PathCanonicalizeW
shlwapi.dll!PathCombineW=forward:wxegdi.dll!PathCombineW
shlwapi.dll!PathFindExtensionW=forward:wxegdi.dll!PathFindExtensionW
shlwapi.dll!PathRemoveExtensionW=forward:wxegdi.dll!PathRemoveExtensionW
shlwapi.dll!PathAppendW=forward:wxegdi.dll!PathAppendW
shlwapi.dll!wnsprintfW=crt:leaf
advapi32.dll!IsTextUnicode=win32:text:is-unicode
user32.dll!LoadAcceleratorsW=wxe-ui:accel:load-w
user32.dll!WxeTranslateResourceAcceleratorW=wxe-ui:accel:resource-w
user32.dll!CreateAcceleratorTableW=forward:wxegdi.dll!CreateAcceleratorTableW
user32.dll!CopyAcceleratorTableW=forward:wxegdi.dll!CopyAcceleratorTableW
user32.dll!DestroyAcceleratorTable=forward:wxegdi.dll!DestroyAcceleratorTable
user32.dll!TranslateAcceleratorW=forward:wxegdi.dll!TranslateAcceleratorW
user32.dll!GetWindowTextW=anyui:window:text-get-w
user32.dll!GetWindowTextA=anyui:window:text-get-a
user32.dll!GetWindowTextLengthW=anyui:window:text-len-w
user32.dll!GetWindowTextLengthA=anyui:window:text-len-a
comctl32.dll!InitCommonControls=forward:wxegdi.dll!InitCommonControls
comctl32.dll!InitCommonControlsEx=forward:wxegdi.dll!InitCommonControlsEx
comctl32.dll!ImageList_Create=forward:wxegdi.dll!ImageList_Create
comctl32.dll!LoadIconWithScaleDown=forward:wxegdi.dll!LoadIconWithScaleDown
comctl32.dll!ImageList_GetIconSize=forward:wxegdi.dll!ImageList_GetIconSize
comctl32.dll!ImageList_GetImageCount=forward:wxegdi.dll!ImageList_GetImageCount
comctl32.dll!ImageList_ReplaceIcon=forward:wxegdi.dll!ImageList_ReplaceIcon
comctl32.dll!ImageList_GetIcon=forward:wxegdi.dll!ImageList_GetIcon
comctl32.dll!ImageList_Remove=forward:wxegdi.dll!ImageList_Remove
comctl32.dll!ImageList_SetIconSize=forward:wxegdi.dll!ImageList_SetIconSize
comctl32.dll!ImageList_Destroy=forward:wxegdi.dll!ImageList_Destroy
comctl32.dll!CreateStatusWindowW=anyui:window:status-w
gdi32.dll!EnumFontFamiliesExW=crt:leaf
user32.dll!wsprintfW=crt:leaf
user32.dll!IsWindowVisible=anyui:window:visible
user32.dll!SetFocus=anyui:window:focus
user32.dll!GetFocus=anyui:window:get-focus
user32.dll!AllowSetForegroundWindow=anyui:window:allow-foreground
user32.dll!WxeRaiseWindow=anyui:window:raise
user32.dll!BringWindowToTop=forward:wxegdi.dll!BringWindowToTop
user32.dll!SetForegroundWindow=forward:wxegdi.dll!SetForegroundWindow
user32.dll!GetNextDlgTabItem=anyui:window:next-tab
user32.dll!EnableWindow=anyui:window:enable
user32.dll!IsWindowEnabled=anyui:window:enabled
user32.dll!CreateDialogIndirectParamW=forward:wxegdi.dll!CreateDialogIndirectParamW
user32.dll!CreateDialogParamW=forward:wxegdi.dll!CreateDialogParamW
user32.dll!IsDialogMessageW=forward:wxegdi.dll!IsDialogMessageW
user32.dll!IsDialogMessageA=forward:wxegdi.dll!IsDialogMessageA
user32.dll!GetWindow=anyui:window:related
user32.dll!WaitForInputIdle=forward:wxegdi.dll!WaitForInputIdle
user32.dll!GetForegroundWindow=anyui:window:foreground
user32.dll!FindWindowW=anyui:window:find-w
user32.dll!FindWindowA=anyui:window:find-a
user32.dll!GetTopWindow=anyui:window:top
user32.dll!GetDlgItem=anyui:window:child
user32.dll!WxeWindowRegion=anyui:window:region
user32.dll!SetWindowRgn=forward:wxegdi.dll!SetWindowRgn
user32.dll!GetWindowPlacement=forward:wxegdi.dll!GetWindowPlacement
user32.dll!SetWindowPlacement=forward:wxegdi.dll!SetWindowPlacement
user32.dll!WxeSetWindowPos=anyui:window:position
user32.dll!SetWindowPos=forward:wxegdi.dll!SetWindowPos
user32.dll!BeginDeferWindowPos=forward:wxegdi.dll!BeginDeferWindowPos
user32.dll!DeferWindowPos=forward:wxegdi.dll!DeferWindowPos
user32.dll!EndDeferWindowPos=forward:wxegdi.dll!EndDeferWindowPos
user32.dll!MoveWindow=forward:wxegdi.dll!MoveWindow
user32.dll!SetRect=forward:wxegdi.dll!SetRect
user32.dll!SetRectEmpty=forward:wxegdi.dll!SetRectEmpty
user32.dll!CopyRect=forward:wxegdi.dll!CopyRect
user32.dll!IsRectEmpty=forward:wxegdi.dll!IsRectEmpty
user32.dll!EqualRect=forward:wxegdi.dll!EqualRect
user32.dll!PtInRect=forward:wxegdi.dll!PtInRect
user32.dll!InflateRect=forward:wxegdi.dll!InflateRect
user32.dll!OffsetRect=forward:wxegdi.dll!OffsetRect
user32.dll!IntersectRect=forward:wxegdi.dll!IntersectRect
user32.dll!UnionRect=forward:wxegdi.dll!UnionRect
user32.dll!GetPropA=forward:wxegdi.dll!GetPropA
user32.dll!GetPropW=forward:wxegdi.dll!GetPropW
user32.dll!SetPropA=forward:wxegdi.dll!SetPropA
user32.dll!SetPropW=forward:wxegdi.dll!SetPropW
user32.dll!RemovePropA=forward:wxegdi.dll!RemovePropA
user32.dll!RemovePropW=forward:wxegdi.dll!RemovePropW
user32.dll!SetWinEventHook=forward:wxegdi.dll!SetWinEventHook
user32.dll!UnhookWinEvent=forward:wxegdi.dll!UnhookWinEvent
user32.dll!NotifyWinEvent=forward:wxegdi.dll!NotifyWinEvent
user32.dll!IsWinEventHookInstalled=forward:wxegdi.dll!IsWinEventHookInstalled
user32.dll!RegisterTouchHitTestingWindow=forward:wxegdi.dll!RegisterTouchHitTestingWindow
user32.dll!GetAncestor=forward:wxegdi.dll!GetAncestor
user32.dll!IsChild=forward:wxegdi.dll!IsChild
user32.dll!GetParent=anyui:window:parent
user32.dll!SystemParametersInfoW=forward:wxegdi.dll!SystemParametersInfoW
user32.dll!SystemParametersInfoA=forward:wxegdi.dll!SystemParametersInfoA
user32.dll!AdjustWindowRect=forward:wxegdi.dll!AdjustWindowRect
user32.dll!AdjustWindowRectEx=forward:wxegdi.dll!AdjustWindowRectEx
shell32.dll!SHAppBarMessage=forward:wxegdi.dll!SHAppBarMessage
user32.dll!WxePrimaryInsets=wxe-ui:display:insets
user32.dll!GetSysColor=wxe-ui:display:color
user32.dll!GetMenuCheckMarkDimensions=forward:wxegdi.dll!GetMenuCheckMarkDimensions
user32.dll!GetDoubleClickTime=anyui:profile:double-click-time
user32.dll!GetSystemMetrics=anyui:profile:system-metrics
user32.dll!GetSystemMetricsForDpi=anyui:profile:dpi-metrics
user32.dll!GetDpiForSystem=anyui:profile:system-dpi
user32.dll!GetDpiForWindow=anyui:profile:window-dpi
user32.dll!SetProcessDPIAware=anyui:profile:set-dpi-aware
user32.dll!SetProcessDpiAwarenessContext=anyui:profile:set-dpi-context
shcore.dll!GetProcessDpiAwareness=forward:wxegdi.dll!GetProcessDpiAwareness
api-ms-win-shcore-scaling-l1-1-1.dll!GetProcessDpiAwareness=forward:wxegdi.dll!GetProcessDpiAwareness
user32.dll!GetThreadDpiAwarenessContext=anyui:profile:thread-context
user32.dll!SetThreadDpiAwarenessContext=anyui:profile:set-thread-context
user32.dll!SetThreadDpiHostingBehavior=forward:wxegdi.dll!SetThreadDpiHostingBehavior
user32.dll!GetThreadDpiHostingBehavior=forward:wxegdi.dll!GetThreadDpiHostingBehavior
user32.dll!GetWindowDpiAwarenessContext=anyui:profile:window-context
user32.dll!GetAwarenessFromDpiAwarenessContext=forward:wxegdi.dll!GetAwarenessFromDpiAwarenessContext
user32.dll!AreDpiAwarenessContextsEqual=forward:wxegdi.dll!AreDpiAwarenessContextsEqual
user32.dll!IsProcessDPIAware=anyui:profile:is-dpi-aware
gdi32.dll!IntersectClipRect=forward:wxegdi.dll!IntersectClipRect
gdi32.dll!SelectClipRgn=forward:wxegdi.dll!SelectClipRgn
gdi32.dll!GetClipRgn=forward:wxegdi.dll!GetClipRgn
gdi32.dll!GetClipBox=forward:wxegdi.dll!GetClipBox
gdi32.dll!GetDeviceCaps=forward:wxegdi.dll!GetDeviceCaps
gdi32.dll!CreateDCA=forward:wxegdi.dll!CreateDCA
gdi32.dll!CreateDCW=forward:wxegdi.dll!CreateDCW
gdi32.dll!WxeDrawTextMask=anyui:window:text-mask
gdi32.dll!CreateFontW=forward:wxegdi.dll!CreateFontW
gdi32.dll!GetTextMetricsW=forward:wxegdi.dll!GetTextMetricsW
gdi32.dll!WxeGetDisplayCaps=anyui:profile:display-caps
user32.dll!WxeRegisterClassA=wxe-ui:class:register-a
user32.dll!WxeRegisterClassW=wxe-ui:class:register-w
user32.dll!RegisterPointerDeviceNotifications=anyui:pointer:register
user32.dll!WxeLookupClassW=wxe-ui:class:lookup-w
user32.dll!WxeGpuFill=anyui:gpu:fill
user32.dll!GetClassLongW=forward:wxegdi.dll!GetClassLongW
user32.dll!GetClassLongPtrW=forward:wxegdi.dll!GetClassLongPtrW
user32.dll!GetClassInfoExW=forward:wxegdi.dll!GetClassInfoExW
user32.dll!WxeWindowClassAtom=wxe-ui:class:atom
user32.dll!WxeWindowIcon=wxe-ui:window:icon
user32.dll!WxeWindowProgress=wxe-ui:window:progress
user32.dll!WxeControlPixels=wxe-ui:control:pixels
user32.dll!WxeNotifyIcon=wxe-ui:tray:notify
user32.dll!RegisterClassA=forward:wxegdi.dll!RegisterClassA
user32.dll!RegisterClassW=forward:wxegdi.dll!RegisterClassW
user32.dll!RegisterClassExA=forward:wxegdi.dll!RegisterClassExA
user32.dll!RegisterClassExW=forward:wxegdi.dll!RegisterClassExW
user32.dll!UnregisterClassA=wxe-ui:class:unregister-a
user32.dll!UnregisterClassW=wxe-ui:class:unregister-w
user32.dll!WxeCreateWindowExA=anyui:window:create-a
user32.dll!WxeCreateWindowExW=anyui:window:create-w
user32.dll!CreateWindowExA=forward:wxegdi.dll!CreateWindowExA
user32.dll!CreateWindowExW=forward:wxegdi.dll!CreateWindowExW
user32.dll!WxeDestroyWindow=anyui:window:destroy
user32.dll!DestroyWindow=forward:wxegdi.dll!DestroyWindow
user32.dll!DefWindowProcA=forward:wxegdi.dll!DefWindowProcA
user32.dll!DefWindowProcW=forward:wxegdi.dll!DefWindowProcW
user32.dll!RegisterRawInputDevices=forward:wxegdi.dll!RegisterRawInputDevices
user32.dll!GetRegisteredRawInputDevices=forward:wxegdi.dll!GetRegisteredRawInputDevices
user32.dll!GetRawInputData=forward:wxegdi.dll!GetRawInputData
user32.dll!ShowWindow=anyui:window:show
user32.dll!UpdateWindow=anyui:window:update
user32.dll!WxeTryMessage=wxe-ui:message:try
user32.dll!WxeWindowOwner=wxe-ui:window:owner
user32.dll!WxePostQuit=wxe-ui:message:post-quit
user32.dll!GetMessageA=forward:wxegdi.dll!GetMessageW
user32.dll!IsWindow=forward:wxegdi.dll!IsWindow
user32.dll!GetWindowLongW=forward:wxegdi.dll!GetWindowLongW
user32.dll!GetWindowLongA=forward:wxegdi.dll!GetWindowLongA
user32.dll!GetWindowLongPtrW=forward:wxegdi.dll!GetWindowLongPtrW
user32.dll!GetWindowLongPtrA=forward:wxegdi.dll!GetWindowLongPtrA
user32.dll!SetWindowLongW=forward:wxegdi.dll!SetWindowLongW
user32.dll!SetWindowLongA=forward:wxegdi.dll!SetWindowLongA
user32.dll!SetWindowLongPtrW=forward:wxegdi.dll!SetWindowLongPtrW
user32.dll!SetWindowLongPtrA=forward:wxegdi.dll!SetWindowLongPtrA
user32.dll!CallWindowProcW=forward:wxegdi.dll!CallWindowProcW
user32.dll!CallWindowProcA=forward:wxegdi.dll!CallWindowProcA
user32.dll!GetWindowThreadProcessId=forward:wxegdi.dll!GetWindowThreadProcessId
user32.dll!GetMessageTime=forward:wxegdi.dll!GetMessageTime
user32.dll!GetMessageW=forward:wxegdi.dll!GetMessageW
user32.dll!PeekMessageA=forward:wxegdi.dll!PeekMessageA
user32.dll!SetWindowsHookExA=forward:wxegdi.dll!SetWindowsHookExA
user32.dll!SetWindowsHookExW=forward:wxegdi.dll!SetWindowsHookExW
user32.dll!CallNextHookEx=forward:wxegdi.dll!CallNextHookEx
user32.dll!UnhookWindowsHookEx=forward:wxegdi.dll!UnhookWindowsHookEx
user32.dll!PeekMessageW=forward:wxegdi.dll!PeekMessageW
user32.dll!PostMessageA=forward:wxegdi.dll!PostMessageA
user32.dll!PostMessageW=forward:wxegdi.dll!PostMessageW
user32.dll!PostThreadMessageA=forward:wxegdi.dll!PostThreadMessageA
user32.dll!PostThreadMessageW=forward:wxegdi.dll!PostThreadMessageW
user32.dll!PostQuitMessage=forward:wxegdi.dll!PostQuitMessage
user32.dll!MsgWaitForMultipleObjects=forward:wxegdi.dll!MsgWaitForMultipleObjects
user32.dll!MsgWaitForMultipleObjectsEx=forward:wxegdi.dll!MsgWaitForMultipleObjectsEx
user32.dll!TranslateMessage=wxe-ui:message:translate
user32.dll!DispatchMessageA=anyui:message:dispatch-a
user32.dll!DispatchMessageW=anyui:message:dispatch-w
user32.dll!WxeSendMessageA=wxe-ui:message:send-a
user32.dll!SendMessageA=forward:wxegdi.dll!SendMessageA
user32.dll!WxeSendMessageW=wxe-ui:message:send-w
user32.dll!SendMessageW=forward:wxegdi.dll!SendMessageW
user32.dll!WxeControlFont=wxe-ui:control:font
user32.dll!SetTimer=forward:wxegdi.dll!SetTimer
user32.dll!SetCoalescableTimer=forward:wxegdi.dll!SetCoalescableTimer
user32.dll!KillTimer=forward:wxegdi.dll!KillTimer
user32.dll!BeginPaint=forward:wxegdi.dll!BeginPaint
user32.dll!EndPaint=forward:wxegdi.dll!EndPaint
user32.dll!FillRect=forward:wxegdi.dll!FillRect
user32.dll!FrameRect=forward:wxegdi.dll!FrameRect
user32.dll!DrawTextW=forward:wxegdi.dll!DrawTextW
user32.dll!DrawTextExW=forward:wxegdi.dll!DrawTextExW
user32.dll!DrawTextA=forward:wxegdi.dll!DrawTextA
msimg32.dll!AlphaBlend=forward:wxegdi.dll!AlphaBlend
gdi32.dll!StretchBlt=forward:wxegdi.dll!StretchBlt
gdi32.dll!CreateBitmap=forward:wxegdi.dll!CreateBitmap
gdi32.dll!CreatePatternBrush=forward:wxegdi.dll!CreatePatternBrush
gdi32.dll!CreateCompatibleBitmap=forward:wxegdi.dll!CreateCompatibleBitmap
gdi32.dll!SetPixel=forward:wxegdi.dll!SetPixel
gdi32.dll!GetPixel=forward:wxegdi.dll!GetPixel
gdi32.dll!CreateDIBSection=forward:wxegdi.dll!CreateDIBSection
gdi32.dll!GetDIBits=forward:wxegdi.dll!GetDIBits
gdi32.dll!SetDIBits=forward:wxegdi.dll!SetDIBits
gdi32.dll!LineTo=forward:wxegdi.dll!LineTo
gdi32.dll!MoveToEx=forward:wxegdi.dll!MoveToEx
gdi32.dll!SetROP2=forward:wxegdi.dll!SetROP2
gdi32.dll!SetBrushOrgEx=forward:wxegdi.dll!SetBrushOrgEx
gdi32.dll!SetStretchBltMode=forward:wxegdi.dll!SetStretchBltMode
gdi32.dll!GdiFlush=forward:wxegdi.dll!GdiFlush
gdi32.dll!SetDIBitsToDevice=anyui:gdi:dib:set
gdi32.dll!CreateCompatibleDC=forward:wxegdi.dll!CreateCompatibleDC
gdi32.dll!DeleteDC=forward:wxegdi.dll!DeleteDC
gdi32.dll!SaveDC=wxe-ui:gdi:dc:save
gdi32.dll!RestoreDC=wxe-ui:gdi:dc:restore
gdi32.dll!SetDCBrushColor=forward:wxegdi.dll!SetDCBrushColor
gdi32.dll!SetDCPenColor=forward:wxegdi.dll!SetDCPenColor
gdi32.dll!GetObjectA=forward:wxegdi.dll!GetObjectA
gdi32.dll!GetObjectType=forward:wxegdi.dll!GetObjectType
gdi32.dll!GetObjectW=forward:wxegdi.dll!GetObjectW
gdi32.dll!GetStockObject=forward:wxegdi.dll!GetStockObject
gdi32.dll!GetCurrentObject=forward:wxegdi.dll!GetCurrentObject
gdi32.dll!SelectObject=forward:wxegdi.dll!SelectObject
gdi32.dll!DeleteObject=forward:wxegdi.dll!DeleteObject
gdi32.dll!CreateSolidBrush=forward:wxegdi.dll!CreateSolidBrush
gdi32.dll!CreateRectRgn=forward:wxegdi.dll!CreateRectRgn
gdi32.dll!CreateRectRgnIndirect=forward:wxegdi.dll!CreateRectRgnIndirect
gdi32.dll!SetRectRgn=forward:wxegdi.dll!SetRectRgn
gdi32.dll!GetRgnBox=forward:wxegdi.dll!GetRgnBox
gdi32.dll!PtInRegion=forward:wxegdi.dll!PtInRegion
gdi32.dll!RectInRegion=forward:wxegdi.dll!RectInRegion
gdi32.dll!OffsetRgn=forward:wxegdi.dll!OffsetRgn
gdi32.dll!EqualRgn=forward:wxegdi.dll!EqualRgn
gdi32.dll!CreatePen=forward:wxegdi.dll!CreatePen
gdi32.dll!SetTextColor=forward:wxegdi.dll!SetTextColor
gdi32.dll!SetBkColor=forward:wxegdi.dll!SetBkColor
gdi32.dll!SetBkMode=forward:wxegdi.dll!SetBkMode
gdi32.dll!TextOutA=forward:wxegdi.dll!TextOutA
gdi32.dll!TextOutW=forward:wxegdi.dll!TextOutW
gdi32.dll!ExtTextOutA=anyui:gdi:text:ext-out-a
gdi32.dll!ExtTextOutW=anyui:gdi:text:ext-out-w
gdi32.dll!GetTextExtentPoint32A=forward:wxegdi.dll!GetTextExtentPoint32A
gdi32.dll!GetTextExtentPoint32W=forward:wxegdi.dll!GetTextExtentPoint32W
gdi32.dll!CreateFontIndirectA=wxe-ui:gdi:font:create-a
gdi32.dll!CreateFontIndirectW=wxe-ui:gdi:font:create-w
gdi32.dll!Rectangle=forward:wxegdi.dll!Rectangle
gdi32.dll!PatBlt=anyui:gdi:blit:pat
gdi32.dll!BitBlt=forward:wxegdi.dll!BitBlt
win32u.dll!NtUserCreateWindowEx=anyui-kernel:user:create-window
win32u.dll!NtUserDestroyWindow=anyui-kernel:user:destroy-window
win32u.dll!NtUserGetMessage=anyui-kernel:user:get-message
win32u.dll!NtUserPeekMessage=anyui-kernel:user:peek-message
win32u.dll!NtUserDispatchMessage=anyui-kernel:user:dispatch-message
win32u.dll!NtUserMessageCall=anyui-kernel:user:message-call
win32u.dll!NtUserGetDC=anyui-kernel:user:get-dc
win32u.dll!NtUserReleaseDC=anyui-kernel:user:release-dc
win32u.dll!NtGdiCreateCompatibleDC=anyui-kernel:gdi:create-compatible-dc
win32u.dll!NtGdiDeleteObjectApp=anyui-kernel:gdi:delete-object
win32u.dll!NtGdiSelectBrush=anyui-kernel:gdi:select-brush
win32u.dll!NtGdiPatBlt=anyui-kernel:gdi:pat-blt
win32u.dll!NtGdiBitBlt=anyui-kernel:gdi:bit-blt
";

const ANYUI_BINDINGS: &str = "\
# WXE libanyui binding manifest v1
# format: wxe-route=libanyui-export[,notes]
anyui:init=libanyui.so!anyui_init
anyui:window:create=libanyui.so!anyui_create_window
anyui:window:destroy=libanyui.so!anyui_destroy_window
anyui:window:resize=libanyui.so!anyui_resize_window
anyui:window:move=libanyui.so!anyui_move_window
anyui:window:minimize=libanyui.so!anyui_minimize_window
anyui:window:show=libanyui.so!anyui_set_visible
anyui:window:update=libanyui.so!anyui_flush_display
anyui:control:create=libanyui.so!anyui_create_control
anyui:control:add=libanyui.so!anyui_add_control
anyui:control:add-child=libanyui.so!anyui_add_child
anyui:control:remove=libanyui.so!anyui_remove
anyui:control:remove-child=libanyui.so!anyui_remove_child
anyui:control:set-text=libanyui.so!anyui_set_text
anyui:control:set-position=libanyui.so!anyui_set_position
anyui:control:set-size=libanyui.so!anyui_set_size
anyui:control:set-visible=libanyui.so!anyui_set_visible
anyui:control:set-color=libanyui.so!anyui_set_color
anyui:control:set-style=libanyui.so!anyui_set_style
anyui:control:set-state=libanyui.so!anyui_set_state
anyui:message-box=libanyui.so!anyui_message_box
anyui:event:on-event=libanyui.so!anyui_on_event
anyui:event:run-once=libanyui.so!anyui_run_once
anyui:event:run=libanyui.so!anyui_run
anyui:event:quit=libanyui.so!anyui_quit
anyui:canvas:create=libanyui.so!anyui_create_control,KIND_CANVAS
anyui:canvas:clear=libanyui.so!anyui_canvas_clear
anyui:canvas:fill-rect=libanyui.so!anyui_canvas_fill_rect
anyui:canvas:draw-rect=libanyui.so!anyui_canvas_draw_rect
anyui:canvas:draw-line=libanyui.so!anyui_canvas_draw_line
anyui:canvas:draw-text=libanyui.so!anyui_canvas_draw_text
anyui:canvas:copy-from=libanyui.so!anyui_canvas_copy_from
anyui:canvas:copy-to=libanyui.so!anyui_canvas_copy_to
anyui:canvas:buffer=libanyui.so!anyui_canvas_get_buffer
anyui:canvas:stride=libanyui.so!anyui_canvas_get_stride
anyui:text:measure=libanyui.so!anyui_measure_text
";

const NT_SERVICES: &str = "\
# WXE NT service profile v1
# id,name,status
0x0001,NtTerminateProcess,implemented-current-process
0x0002,NtTerminateThread,implemented-current-thread
0x0003,NtClose,implemented-fd-backed
0x0004,NtReadFile,implemented-fd-backed
0x0005,NtWriteFile,implemented-fd-backed
0x0006,NtDelayExecution,implemented-relative-timeout
0x0007,NtQuerySystemTime,implemented
0x0008,NtQueryPerformanceCounter,implemented
0x0009,NtAllocateVirtualMemory,implemented-anonymous
0x000a,NtFreeVirtualMemory,implemented-anonymous
0x000b,NtProtectVirtualMemory,implemented-validate-noop
0x000c,NtQueryInformationProcess,implemented-basic-info
0x000d,NtQueryInformationThread,implemented-basic-info
0x000e,NtCreateFile,implemented-wxe-path-fd-backed
0x000f,NtOpenFile,implemented-wxe-path-fd-backed
0x0010,NtQueryInformationFile,implemented-standard-info
0x0011,NtQuerySystemInformation,implemented-basic-info
0x0100,WxeGetModuleHandleA,private-win32-helper
0x0101,WxeGetModuleHandleW,private-win32-helper
0x0102,WxeGetProcAddress,private-win32-helper
0x0103,WxeLoadLibraryA,private-win32-helper
0x0104,WxeLoadLibraryW,private-win32-helper
0x0105,WxeCreateFileA,private-win32-helper
0x0106,WxeCreateFileW,private-win32-helper
0x0107,WxeGetFileAttributesA,private-win32-helper
0x0108,WxeGetFileAttributesW,private-win32-helper
0x0109,WxeGetFileSizeEx,private-win32-helper
0x010a,WxeSetFilePointerEx,private-win32-helper
";

/// Common Win32/CRT DLLs kept available for non-cmd binaries. The api-set and
/// ntdll DLLs that cmd.exe actually imports are installed separately from
/// `cmdroutes::cmd_dlls()` so their exports carry real implementation code
/// instead of forwarders. These base DLLs are built from the static
/// `DLL_ROUTES`/`UI_ROUTES` manifests.
const BASE_DLLS: &[&str] = &[
    "kernelbase.dll",
    "kernel32.dll",
    "msvcrt.dll",
    "ucrtbase.dll",
    "vcruntime140.dll",
    "advapi32.dll",
    "shell32.dll",
    "setupapi.dll",
    "shlwapi.dll",
    "ole32.dll",
    "oleaut32.dll",
    "combase.dll",
    "api-ms-win-core-winrt-l1-1-0.dll",
    "api-ms-win-core-winrt-string-l1-1-0.dll",
    "api-ms-win-appmodel-runtime-l1-1-0.dll",
    "user32.dll",
    "gdi32.dll",
    "win32u.dll",
    "wxegdi.dll",
    "msimg32.dll",
    "comctl32.dll",
    "riched20.dll",
    "comdlg32.dll",
    "api-ms-win-crt-locale-l1-1-0.dll",
    "api-ms-win-crt-heap-l1-1-0.dll",
    "secur32.dll",
    "d2d1.dll",
    "dxgi.dll",
    "d3d11.dll",
    "d3d10_1.dll",
    "dwrite.dll",
    "dwmapi.dll",
    "gdiplus.dll",
    "uxtheme.dll",
    "imm32.dll",
    "winspool.drv",
    "ws2_32.dll",
    "winmm.dll",
    "msi.dll",
    "normaliz.dll",
    "rpcrt4.dll",
    "version.dll",
    "propsys.dll",
    "cryptui.dll",
    "wevtapi.dll",
    "httpapi.dll",
    "winhttp.dll",
    "iphlpapi.dll",
    "urlmon.dll",
    "wininet.dll",
    "oleacc.dll",
    "netapi32.dll",
    "bcrypt.dll",
    "msdelta.dll",
    "rstrtmgr.dll",
    "wtsapi32.dll",
    "crypt32.dll",
    "wintrust.dll",
    "api-ms-win-core-path-l1-1-0.dll",
    "api-ms-win-core-fibers-l1-1-1.dll",
    "api-ms-win-core-localization-l1-2-1.dll",
    "api-ms-win-core-localization-obsolete-l1-2-0.dll",
    "api-ms-win-appmodel-runtime-l1-1-2.dll",
    "api-ms-win-security-systemfunctions-l1-1-0.dll",
    "userenv.dll",
    "slc.dll",
    "powrprof.dll",
    "sppc.dll",
    "osppc.dll",
    "shcore.dll",
    "api-ms-win-shcore-scaling-l1-1-1.dll",
];

/// Starting a second program must leave installed DLLs alone. Check the
/// complete generated set so an interrupted first installation can resume.
pub fn runtime_ready(config: &WxeConfig) -> bool {
    if !fs::read_to_vec(&join(&config.system32(), "schtasks.exe"))
        .is_ok_and(|bytes| bytes.as_slice() == SCHTASKS) {
        return false;
    }
    if !fs::read_to_vec(&join(&config.drive_c, "Windows/SysWOW64/wxe32.dll"))
        .is_ok_and(|bytes| bytes.as_slice() == WXE32) {
        return false;
    }
    fs::read_to_vec(&dll_routes_path(config)).is_ok_and(|routes| routes == DLL_ROUTES.as_bytes())
        && crate::cmdroutes::cmd_dlls()
            .chain(BASE_DLLS.iter().copied())
            .all(|dll| {
                let mut st = [0; 7];
                fs::stat(&installed_dll_path(config, dll), &mut st) == 0
                    && st[0] == 0
                    && st[1] >= 512
            })
        && path_exists(&join(&config.drive_c, "Windows/Fonts"))
        && path_exists(&join(&config.drive_c, "ProgramData/Microsoft/Windows/Start Menu/Programs"))
        && path_exists(&join(&config.drive_c, "Users/Public/Desktop"))
        && path_exists(&join(&config.drive_c, "Users/Public/Documents"))
        && path_exists(&join(&config.drive_c, "Users/Default/AppData/Roaming/Microsoft/Windows/Start Menu/Programs"))
        && path_exists(&join(&config.drive_c, "Program Files/Common Files"))
        && path_exists(&join(&config.drive_c, "Program Files (x86)/Common Files"))
        && path_exists(&join(&config.drive_c, "Users/Default"))
        && path_exists(&join(&config.drive_c, "Windows/Temp"))
}

pub fn ensure_rootfs_layout(config: &WxeConfig) -> bool {
    let mut ok = true;
    for dir in [
        config.root.as_str(),
        config.drive_c.as_str(),
        config.cache.as_str(),
        config.db.as_str(),
    ] {
        if !ensure_dir(dir) {
            ok = false;
        }
    }
    for dir in [
        join(&config.drive_c, "Windows"),
        join(&config.drive_c, "Windows/Fonts"),
        join(&config.drive_c, "Windows/System32"),
        join(&config.drive_c, "Windows/SysWOW64"),
        join(&config.drive_c, "Windows/Installer"),
        join(&config.drive_c, "Windows/Temp"),
        join(&config.drive_c, "Users"),
        join(&config.drive_c, "Users/Default"),
        join(&config.drive_c, "Users/Default/AppData"),
        join(&config.drive_c, "Users/Default/AppData/Roaming"),
        join(&config.drive_c, "Users/Default/AppData/Roaming/Microsoft"),
        join(&config.drive_c, "Users/Default/AppData/Roaming/Microsoft/Windows"),
        join(&config.drive_c, "Users/Default/AppData/Roaming/Microsoft/Windows/Start Menu"),
        join(&config.drive_c, "Users/Default/AppData/Roaming/Microsoft/Windows/Start Menu/Programs"),
        join(&config.drive_c, "Users/Default/AppData/Local"),
        join(&config.drive_c, "Users/Default/AppData/LocalLow"),
        join(&config.drive_c, "ProgramData"),
        join(&config.drive_c, "ProgramData/Microsoft"),
        join(&config.drive_c, "ProgramData/Microsoft/Windows"),
        join(&config.drive_c, "ProgramData/Microsoft/Windows/Start Menu"),
        join(&config.drive_c, "ProgramData/Microsoft/Windows/Start Menu/Programs"),
        join(&config.drive_c, "Users/Public"),
        join(&config.drive_c, "Users/Public/Desktop"),
        join(&config.drive_c, "Users/Public/Documents"),
        join(&config.drive_c, "Users/Default/Desktop"),
        join(&config.drive_c, "Users/Default/Documents"),
        join(&config.drive_c, "Program Files"),
        join(&config.drive_c, "Program Files/Common Files"),
        join(&config.drive_c, "Program Files (x86)"),
        join(&config.drive_c, "Program Files (x86)/Common Files"),
    ] {
        if !ensure_dir(&dir) {
            ok = false;
        }
    }

    let manifest = join(&config.db, "dll-manifest");
    if fs::write_bytes(&manifest, DLL_MANIFEST.as_bytes()).is_err() {
        ok = false;
    }

    if fs::write_bytes(&ui_routes_path(config), UI_ROUTES.as_bytes()).is_err() {
        ok = false;
    }
    if fs::write_bytes(&anyui_bindings_path(config), ANYUI_BINDINGS.as_bytes()).is_err() {
        ok = false;
    }
    let nt_services = alloc::format!("profile={}\n{}", config.nt_profile, NT_SERVICES);
    if fs::write_bytes(&nt_services_path(config), nt_services.as_bytes()).is_err() {
        ok = false;
    }

    let drive_map = alloc::format!(
        "C={}\nZ={}\n",
        config.drive_c,
        if config.drive_z.is_empty() {
            "<disabled>"
        } else {
            config.drive_z.as_str()
        }
    );
    if fs::write_bytes(&join(&config.db, "drive-map"), drive_map.as_bytes()).is_err() {
        ok = false;
    }

    if !install_wxe_dlls(config) {
        ok = false;
    }

    if !install_contrib_cmd(config) {
        ok = false;
    }

    // Only publish the new runtime version after every generated DLL succeeded.
    ok && fs::write_bytes(&dll_routes_path(config), DLL_ROUTES.as_bytes()).is_ok()
}

pub fn path_exists(path: &str) -> bool {
    fs::stat(path, &mut [0u32; 7]) == 0
}

pub fn installed_dll_path(config: &WxeConfig, name: &str) -> String {
    join(&config.system32(), name)
}

pub fn expected_dlls() -> &'static [&'static str] {
    BASE_DLLS
}

const SCHTASKS: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/schtasks.exe"));
const WXE32: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/wxe32.dll"));

/// The VC redistributable can replace the unversioned compatibility image.
/// Compare with the exact generated bytes before transferring ownership.
pub(crate) fn redistributable_fallback(name: &str, data: &[u8]) -> Option<alloc::vec::Vec<u8>> {
    if !name.eq_ignore_ascii_case("Windows/System32/vcruntime140.dll") {
        return None;
    }
    let pe = crate::pe::inspect(data).ok()?;
    if !pe.is_dll || pe.machine != 0x8664 || pe.optional_magic != 0x20b || pe.import_rva == 0 {
        return None;
    }
    let dll = "vcruntime140.dll";
    let index = BASE_DLLS.iter().position(|s| *s == dll)?;
    let seed = 1 + (crate::cmdroutes::cmd_dlls().count() + index) as u32;
    Some(crate::wxedll::build_profile_dll(dll, &[DLL_ROUTES, UI_ROUTES], seed))
}

pub fn install_wxe_dlls(config: &WxeConfig) -> bool {
    let mut ok = fs::write_bytes(&join(&config.drive_c, "Windows/SysWOW64/wxe32.dll"), WXE32).is_ok();
    ok &= fs::write_bytes(&join(&config.system32(), "schtasks.exe"), SCHTASKS).is_ok();
    let mut seed = 1u32;

    // DLLs cmd.exe imports from: each export carries real implementation code
    // (or a `stub:one`) per the cmd route table; unrouted imports fall back to
    // the loader's logged 0-stub.
    let cmd_routes = crate::cmdroutes::build_cmd_routes();
    for dll in crate::cmdroutes::cmd_dlls() {
        // The cmd import list is only a subset of the native services.
        // Prefer the canonical NT and API-set routes over cmd-specific entries.
        let image = if dll.eq_ignore_ascii_case("ntdll.dll") || dll.starts_with("api-ms-win-") {
            crate::wxedll::build_profile_dll(dll, &[DLL_ROUTES, &cmd_routes], seed)
        } else {
            crate::wxedll::build_profile_dll(dll, &[&cmd_routes], seed)
        };
        seed += 1;
        if fs::write_bytes(&installed_dll_path(config, dll), &image).is_err() {
            ok = false;
        }
    }

    // Common Win32/CRT DLLs for non-cmd binaries.
    for dll in BASE_DLLS {
        // Refreshing WXE must not undo a VC redistributable transaction.
        // Generated forwarders have no import table. Preserve a replacement
        // image with actual imports when rebuilding the route manifest.
        if *dll == "vcruntime140.dll" {
            let path = installed_dll_path(config, dll);
            if let Some(data) = crate::msi::transaction::read(&path, 4 * 1024 * 1024) {
                if redistributable_fallback("Windows/System32/vcruntime140.dll", &data).is_some() {
                    seed += 1;
                    continue;
                }
            }
        }
        let image = if *dll == "wxegdi.dll" {
            include_bytes!(concat!(env!("OUT_DIR"), "/wxegdi.dll")).to_vec()
        } else if *dll == "api-ms-win-crt-locale-l1-1-0.dll" {
            include_bytes!(concat!(env!("OUT_DIR"), "/locale.dll")).to_vec()
        } else if *dll == "secur32.dll" {
            include_bytes!(concat!(env!("OUT_DIR"), "/secur32.dll")).to_vec()
        } else if *dll == "oleaut32.dll" {
            include_bytes!(concat!(env!("OUT_DIR"), "/oleaut32.dll")).to_vec()
        } else if *dll == "winmm.dll" {
            include_bytes!(concat!(env!("OUT_DIR"), "/winmm.dll")).to_vec()
        } else if *dll == "ws2_32.dll" {
            include_bytes!(concat!(env!("OUT_DIR"), "/ws2_32.dll")).to_vec()
        } else if *dll == "msi.dll" {
            include_bytes!(concat!(env!("OUT_DIR"), "/msi.dll")).to_vec()
        } else {
            crate::wxedll::build_profile_dll(dll, &[DLL_ROUTES, UI_ROUTES], seed)
        };
        seed += 1;
        if fs::write_bytes(&installed_dll_path(config, dll), &image).is_err() {
            ok = false;
        }
    }
    ok
}

/// Copy `contrib/cmd.exe` into System32 so `wxe shell` (COMSPEC) can launch it.
/// Absent contrib is not an error — the rootfs is still valid without cmd.exe.
fn install_contrib_cmd(config: &WxeConfig) -> bool {
    let src = join(&config.root, "contrib/cmd.exe");
    if !path_exists(&src) {
        return true;
    }
    let dst = join(&config.system32(), "cmd.exe");
    match fs::read_to_vec(&src) {
        Ok(data) => fs::write_bytes(&dst, &data).is_ok(),
        Err(_) => false,
    }
}

pub fn dll_routes_path(config: &WxeConfig) -> String {
    join(&config.db, "dll-routes")
}

pub fn ui_routes_path(config: &WxeConfig) -> String {
    join(&config.db, "ui-routes")
}

pub fn anyui_bindings_path(config: &WxeConfig) -> String {
    join(&config.db, "anyui-bindings")
}

pub fn nt_services_path(config: &WxeConfig) -> String {
    join(&config.db, "nt-services")
}

pub fn dll_route_count() -> usize {
    route_count(DLL_ROUTES)
}

pub fn ui_route_count() -> usize {
    route_count(UI_ROUTES)
}

pub fn anyui_binding_count() -> usize {
    route_count(ANYUI_BINDINGS)
}

pub fn nt_service_count() -> usize {
    route_count(NT_SERVICES)
}

pub(crate) fn ensure_dir(path: &str) -> bool {
    path_exists(path) || fs::mkdir(path) == 0 || path_exists(path)
}

fn route_count(manifest: &str) -> usize {
    manifest
        .lines()
        .filter(|line| {
            let trimmed = line.trim();
            !trimmed.is_empty() && !trimmed.starts_with('#')
        })
        .count()
}

fn join(base: &str, rel: &str) -> String {
    if base.ends_with('/') {
        alloc::format!("{}{}", base, rel)
    } else {
        alloc::format!("{}/{}", base, rel)
    }
}
